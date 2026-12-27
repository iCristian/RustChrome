#!/usr/bin/env python3
"""Run the native macOS self-test against a local server and a temporary profile.

    python3 scripts/macos_ui_test.py [--snapshots DIR]

Needs an active desktop: browser windows open and close by themselves. Bookmarks,
history and settings go to a temporary folder, and cookies to a WebKit store of
their own that is deleted at the end. The password checks save a few made-up
logins to the login Keychain, marked "RustChrome self-test", and delete them.
"""
import argparse
import http.server
import json
import os
import platform
import plistlib
import shutil
import struct
import subprocess
import sys
import tempfile
import threading
import time
import uuid
import zlib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
TARGET = ROOT / "target" / "ui"
BINARY = TARGET / "debug" / "rustchrome-macos"
TIMEOUT = 90

APPEARANCE = """<script>
const dark = matchMedia('(prefers-color-scheme: dark)');
const show = () => document.title = dark.matches ? 'DARK' : 'LIGHT';
dark.addEventListener('change', show); show();
</script>"""

# Both parts are written in the HTML, so a script in the page could not stop them.
TRACKER_PAGE = """<title>waiting</title><script>
const seen = {};
const note = (kind, result) => {
  seen[kind] = result;
  if (seen.IMAGE && seen.SCRIPT)
    document.title = `IMAGE ${seen.IMAGE}, SCRIPT ${seen.SCRIPT}`;
};
</script>
<img src="//127.0.0.1:PORT/favicon.ico?tracker" onload="note('IMAGE', 'LOADED')"
     onerror="note('IMAGE', 'BLOCKED')">
<script src="//127.0.0.1:PORT/tracker.js" onload="note('SCRIPT', 'LOADED')"
        onerror="note('SCRIPT', 'BLOCKED')"></script>"""

COOKIE_PAGE = """<script>
fetch('//127.0.0.1:PORT/cookie-echo', {credentials: 'include'})
  .then(answer => answer.text()).then(text => document.title = text);
</script>"""

LOGIN_PAGE = """<title>Sign in</title>
<form id="form" onsubmit="return false">
<input id="user" autocomplete="username">
<input id="pass" type="password" autocomplete="current-password">
<button>Sign in</button></form><script>
pass.addEventListener('input', () => document.title = user.value + ' / ' + pass.value);
</script>"""


# Buttons that a page styles only in part, beside untouched ones.
FORMS_PAGE = """<title>Forms</title><meta name="color-scheme" content="light dark">
<style>body { font: 16px system-ui; padding: 20px } p { margin: 24px 0 }
.designed { background: #b3261e; color: white; border: none; padding: 8px }</style>
<p><button>Untouched</button> <input type="submit"> <select><option>Choice</select>
<input type="checkbox" checked> <input type="radio" checked> <input value="Text">
<p><button style="background: #ddd; color: black">Background</button>
<button style="border: 1px solid gray">Border</button>
<input type="submit" style="background: #1a56c4; color: white">
<button class="designed">Designed square</button>"""

# Reports the size that the page can lay itself out in.
UNDER_BARS_PAGE = """<!doctype html><meta name="viewport" content="width=device-width">
<style>body { height: 5000px; margin: 0 } #bar { position: fixed; top: 0; height: 9px }</style>
<div id="bar">.</div><script>
const report = () => document.title =
  `${root.clientWidth}x${root.clientHeight} top ${bar.getBoundingClientRect().top}`;
const root = document.documentElement;
onresize = report; onload = report;
</script>"""

# Colours to scroll under the bars.
GALLERY_PAGE = """<title>Gallery</title><meta name="color-scheme" content="light dark">
<style>body { margin: 0; font: 20px system-ui }
main { display: grid; grid-template-columns: repeat(3, 1fr); gap: 12px; padding: 12px }
div { height: 190px; border-radius: 12px; padding: 16px; color: white }</style>
<main></main><script>
for (let i = 0; i < 60; i++) {
  const card = document.createElement('div');
  card.style.background = `linear-gradient(45deg, hsl(${i * 47} 80% 45%), hsl(${i * 47 + 60} 85% 60%))`;
  card.textContent = `Picture ${i + 1}`;
  document.querySelector('main').append(card);
}
onload = () => scrollTo(0, 330);
</script>"""


def icon():
    """A 16x16 PNG with a blue square."""

    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    rows = (b"\0" + bytes((66, 133, 244, 255)) * 16) * 16
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", struct.pack(">IIBBBBB", 16, 16, 8, 6, 0, 0, 0))
        + chunk(b"IDAT", zlib.compress(rows))
        + chunk(b"IEND", b"")
    )


ICON = icon()


class Handler(http.server.BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def page(self, body, headers=(), kind="text/html; charset=utf-8"):
        data = body if isinstance(body, bytes) else body.encode()
        self.send_response(200)
        self.send_header("Content-Type", kind)
        self.send_header("Content-Length", str(len(data)))
        for name, value in headers:
            self.send_header(name, value)
        self.end_headers()
        self.wfile.write(data)

    def attachment(self, name, data, length=None):
        self.send_response(200)
        self.send_header("Content-Type", "application/octet-stream")
        self.send_header("Content-Disposition", f'attachment; filename="{name}"')
        self.send_header("Content-Length", str(length or len(data)))
        self.end_headers()
        self.wfile.write(data)

    def updates(self, case, file):
        """What GitHub would answer. `releases` holds files by case and name."""
        files = self.server.releases[case]
        if file == "releases":
            base = f"http://127.0.0.1:{self.server.server_port}/updates/{case}/"
            assets = [
                {"name": name, "size": len(data), "browser_download_url": base + name}
                for name, data in files.items()
            ]
            tag = "v0.0.1" if case == "none" else "v9.9.9"
            listed = [{"tag_name": tag, "assets": assets}]
            self.page(json.dumps(listed), kind="application/json")
        elif files[file]:
            self.page(files[file], kind="application/octet-stream")
        else:
            self.send_error(404)

    def do_GET(self):
        path = self.path.split("?")[0]
        text = b"download test data\n"
        cookie = "rc_test={}; Path=/; Max-Age={}"
        if path == "/rc-set-normal":
            self.page("set", [("Set-Cookie", cookie.format("NORMAL", 3600))])
        elif path == "/rc-set-private":
            self.page("set", [("Set-Cookie", cookie.format("PRIVATE", 3600))])
        elif path == "/rc-clear-cookie":
            self.page("cleared", [("Set-Cookie", cookie.format("", 0))])
        elif path == "/rc-check-cookie":
            sent = self.headers.get("Cookie", "")
            found = [v for v in ("NORMAL", "PRIVATE") if f"rc_test={v}" in sent]
            self.page(f"<title>COOKIE_{found[0] if found else 'NONE'}</title>")
        elif path == "/favicon.ico":
            self.page(ICON, kind="image/png")
        elif path == "/tracker.js":
            self.page("0", kind="text/javascript")
        elif path in ("/tracker-page", "/cookie-page"):
            body = TRACKER_PAGE if path == "/tracker-page" else COOKIE_PAGE
            self.page(body.replace("PORT", str(self.server.server_port)))
        elif path == "/cookie-echo":
            sent = "NORMAL" if "rc_test=NORMAL" in self.headers.get("Cookie", "") else "NONE"
            origin = self.headers.get("Origin", "null")
            self.page(
                f"SENT {sent}",
                [
                    ("Access-Control-Allow-Origin", origin),
                    ("Access-Control-Allow-Credentials", "true"),
                ],
                "text/plain",
            )
        elif path == "/cached":
            self.page(os.urandom(300_000).hex(), [("Cache-Control", "max-age=3600")])
        elif path == "/stall":
            time.sleep(15)  # a site that never answers
        elif path == "/gallery":
            self.page(GALLERY_PAGE)
        elif path == "/forms":
            self.page(FORMS_PAGE)
        elif path.startswith("/updates/"):
            self.updates(*path.split("/")[2:])
        elif path == "/under-bars":
            self.page(UNDER_BARS_PAGE)
        elif path == "/login":
            self.page(LOGIN_PAGE)
        elif path == "/appearance":
            self.page('<meta name="color-scheme" content="light dark">' + APPEARANCE)
        elif path in (
            "/download-normal",
            "/download-cancel",
            "/download-private",
            "/download-background",
        ):
            self.attachment(path.removeprefix("/download-") + ".txt", text)
        elif path == "/download-error":
            self.attachment("error.txt", text, length=4096)  # cut short on purpose
        elif path == "/download-slow":
            self.attachment("slow.bin", b"", length=60 * 65536)
            try:
                for _ in range(60):
                    self.wfile.write(bytes(65536))
                    time.sleep(0.2)
            except OSError:
                pass  # the test cancels this download
        else:
            self.page("<title>Local test</title><h1>Local test page</h1>")


def make_app(folder, version, marker):
    """A tiny signed app with our identity, to be replaced or installed."""
    app = folder / "RustChrome.app"
    (app / "Contents/MacOS").mkdir(parents=True)
    (app / "Contents/Resources").mkdir()
    (app / "Contents/Resources/marker").write_text(marker)
    shutil.copyfile("/usr/bin/true", app / "Contents/MacOS/app")
    (app / "Contents/MacOS/app").chmod(0o755)
    information = {
        "CFBundleIdentifier": "org.rustchrome.browser",
        "CFBundleShortVersionString": version,
        "CFBundleExecutable": "app",
        "CFBundlePackageType": "APPL",
    }
    with open(app / "Contents/Info.plist", "wb") as file:
        plistlib.dump(information, file)
    sign = ["codesign", "--force", "--sign", "-", app]
    subprocess.run(sign, check=True, stderr=subprocess.DEVNULL)
    return app


def make_releases(folder):
    """Packages for the update check: one good, the rest to be refused.
    Returns them, and the public key that the browser must trust."""

    def openssl(*arguments):
        command = ["/usr/bin/openssl", *arguments]
        return subprocess.run(command, check=True, capture_output=True).stdout

    def package(version, name):
        place = folder / name
        place.mkdir()
        file = folder / f"{name}.zip"
        app = make_app(place, version, "new")
        subprocess.run(["ditto", "-c", "-k", "--keepParent", app, file], check=True)
        return file

    keys = []
    for name in ("ours", "stranger"):
        keys.append(folder / f"{name}.pem")
        curve = ["-name", "prime256v1", "-genkey", "-noout"]
        openssl("ecparam", *curve, "-out", str(keys[-1]))
    ours, stranger = keys
    good, old = package("9.9.9", "good"), package("0.0.1", "replayed")
    sign = lambda file, key: openssl("dgst", "-sha256", "-sign", str(key), str(file))
    changed = bytearray(good.read_bytes())
    changed[len(changed) // 2] ^= 1
    machine = "arm64" if platform.machine() == "arm64" else "x86_64"

    def release(data, signature, version="9.9.9"):
        name = f"RustChrome-{version}-macos-{machine}.zip"
        return {name: data, f"{name}.sig": signature}

    releases = {
        "none": release(good.read_bytes(), sign(good, ours), "0.0.1"),
        "good": release(good.read_bytes(), sign(good, ours)),
        "changed": release(bytes(changed), sign(good, ours)),
        "stranger": release(good.read_bytes(), sign(good, stranger)),
        "replayed": release(old.read_bytes(), sign(old, ours)),
        "missing": release(b"", sign(good, ours)),
    }
    public = openssl("ec", "-in", str(ours), "-pubout", "-outform", "DER")[-65:]
    return releases, public.hex()


def run(name, environment, *arguments, expect=""):
    """Run the browser once. Returns whether its self-test passed."""
    try:
        result = subprocess.run(
            [BINARY, *arguments],
            env=environment,
            timeout=TIMEOUT,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            text=True,
        )
        output = result.stdout
        passed = result.returncode == 0 and expect in output
    except subprocess.TimeoutExpired as error:
        output = error.stdout or ""
        if isinstance(output, bytes):
            output = output.decode(errors="replace")
        passed, output = False, output + f"timed out after {TIMEOUT} s\n"
    print(f"== {'ok' if passed else 'FAILED'}: {name}\n{output}", end="", flush=True)
    return passed


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--snapshots", type=Path, help="save window images here")
    parser.add_argument(
        "--only",
        choices=["main", "protection", "profiles", "updates", "bars", "snapshots"],
        help="run one part; without it, all of them run side by side",
    )
    options = parser.parse_args()
    if options.only == "snapshots" and not options.snapshots:
        parser.error("--only snapshots needs --snapshots DIR")
    subprocess.run(
        ["cargo", "build", "-p", "rustchrome-macos", "--features", "ui-test"],
        cwd=ROOT,
        env={**os.environ, "CARGO_TARGET_DIR": str(TARGET)},
        check=True,
    )
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Handler)
    server.daemon_threads = True
    threading.Thread(target=server.serve_forever, daemon=True).start()

    stores = []
    clean = {k: v for k, v in os.environ.items() if not k.startswith("RUSTCHROME_")}
    with tempfile.TemporaryDirectory(prefix="rustchrome-ui.") as temporary:
        temporary = Path(temporary)

        def environment(profile, **extra):
            folder = temporary / profile
            identity = folder / "store-id"
            if not identity.exists():
                folder.mkdir()
                identity.write_text(str(uuid.uuid4()).upper())
                stores.append(identity.read_text())
            return {
                **clean,
                "XDG_DATA_HOME": str(folder),
                "RUSTCHROME_START_URL": f"http://127.0.0.1:{server.server_port}/",
                "RUSTCHROME_UI_SELFTEST": "1",
                "RUSTCHROME_TEST_STORE": identity.read_text(),
                "RUSTCHROME_TEST_LANGUAGE": "en",
                **extra,
            }

        def main_flow():
            downloads = temporary / "downloads"
            downloads.mkdir()
            # Each run checks what the one before left, so order matters.
            return (
                run(
                    "first run: interface, isolation, appearance, downloads",
                    environment(
                        "main",
                        RUSTCHROME_COOKIE_TEST="1",
                        RUSTCHROME_APPEARANCE_TEST="1",
                        RUSTCHROME_PROGRESS_TEST="1",
                        RUSTCHROME_DOWNLOAD_TEST_DIR=str(downloads),
                    ),
                )
                and run(
                    "second run: saved data survives, last tab quits",
                    environment(
                        "main",
                        RUSTCHROME_COOKIE_TEST="1",
                        RUSTCHROME_VERIFY_EXISTING="1",
                        RUSTCHROME_TEST_CLOSE_LAST="1",
                        RUSTCHROME_TEST_CLEAR_ON_QUIT="1",
                    ),
                )
                and run(
                    "third run: site data was cleared on quit",
                    environment("main", RUSTCHROME_EXPECT_NO_COOKIE="1"),
                )
            )

        def protection():
            """Two separate launches, so that their reports can be compared."""
            reports = [temporary / f"probe-{number}.json" for number in (1, 2)]
            for number, report in enumerate(reports, 1):
                settings = environment(
                    f"protection-{number}",
                    RUSTCHROME_PROTECTION_TEST="1",
                    RUSTCHROME_PROBE_REPORT=str(report),
                )
                data = Path(settings["XDG_DATA_HOME"]) / "rustchrome"
                data.mkdir()
                (data / "filters.txt").write_text("||127.0.0.1^\n")
                if not run(f"protection, launch {number}", settings):
                    return False
            check = ROOT / "scripts" / "privacy_check.py"
            return subprocess.run([sys.executable, check, *reports]).returncode == 0

        def register(settings, *names):
            """Write a list of profiles. Returns the ids after the first one."""
            data = Path(settings["XDG_DATA_HOME"]) / "rustchrome"
            data.mkdir()
            ids = ["default"] + [str(uuid.uuid4()).upper() for _ in names[1:]]
            entries = [
                {"id": identity, "name": name, "colour": colour}
                for colour, (identity, name) in enumerate(zip(ids, names))
            ]
            (data / "macos-profiles.json").write_text(json.dumps({"profiles": entries}))
            stores.extend(ids[1:])
            return ids[1:]

        def profiles():
            """One process per step, as the browser runs them."""
            [second] = register(environment("profiles"), "First", "Second")

            def step(name, *arguments, **extra):
                settings = environment(
                    "profiles",
                    RUSTCHROME_PROFILE_TEST=name,
                    RUSTCHROME_TEST_PROFILE=second,
                    **extra,
                )
                done = f"Profiles: {name} passed"
                return run(f"profiles: {name}", settings, *arguments, expect=done)

            return (
                step("first", "--profile", "default")
                # Chosen in the window, which starts the profile's own process.
                and step("second", RUSTCHROME_TEST_PICK=second)
                and step("guest", "--guest")
                and step("delete", "--profile", "default")
            )

        def bars():
            """WebKit follows the pointer only in the window in front, so nothing
            else may run beside this."""
            settings = environment("bars", RUSTCHROME_BARS_TEST="1")
            data = Path(settings["XDG_DATA_HOME"]) / "rustchrome"
            data.mkdir()
            (data / "macos-settings.json").write_text('{"language": "es"}')
            return run("language of pages, page behind the bars", settings)

        def updates():
            folder = temporary / "releases"
            folder.mkdir()
            server.releases, key = make_releases(folder)
            place = temporary / "applications"
            place.mkdir()
            return run(
                "updates: refused, skipped and installed",
                environment(
                    "updates",
                    RUSTCHROME_UPDATE_TEST="1",
                    RUSTCHROME_TEST_UPDATE_KEY=key,
                    RUSTCHROME_TEST_APP=str(make_app(place, "0.0.2", "old")),
                ),
                expect="Updates passed",
            )

        def snapshot(name, appearance, **extra):
            image = options.snapshots.resolve() / f"macos-{name}.png"
            return run(
                f"snapshot: {name}",
                environment(
                    name,
                    RUSTCHROME_TEST_APPEARANCE=appearance,
                    RUSTCHROME_UI_TEST_SNAPSHOT=str(image),
                    **extra,
                ),
            )

        # Separate profiles, so these can run side by side.
        try:
            with ThreadPoolExecutor() as pool:
                parts = {"main": main_flow, "protection": protection, "profiles": profiles, "updates": updates}
                jobs = [
                    pool.submit(part)
                    for name, part in parts.items()
                    if options.only in (None, name)
                ]
                passed = [job.result() for job in jobs]
                if options.only in (None, "bars"):
                    passed.append(bars())
                # Not beside the main part, whose clicks need the window in front.
                if options.snapshots and options.only in (None, "snapshots"):
                    options.snapshots.mkdir(parents=True, exist_ok=True)
                    settings = {"RUSTCHROME_UI_TEST_SNAPSHOT_SETTINGS": "0"}
                    private = {"RUSTCHROME_UI_TEST_SNAPSHOT_PRIVATE": "1"}
                    register(environment("profiles-window"), "Personal", "Work", "Studies")
                    choice = {"RUSTCHROME_UI_TEST_SNAPSHOT_PROFILES": "1"}
                    register(environment("storage"), "Personal", "Work", "Studies")
                    storage = {"RUSTCHROME_UI_TEST_SNAPSHOT_SETTINGS": "9999"}
                    spanish = {
                        "RUSTCHROME_TEST_LANGUAGE": "es-CL",
                        "RUSTCHROME_UI_TEST_SNAPSHOT_SETTINGS": "640",
                    }
                    hover = {"RUSTCHROME_UI_TEST_SNAPSHOT_HOVER": "1"}
                    scrolled = {"RUSTCHROME_UI_TEST_SNAPSHOT_SCROLLED": "1"}
                    # One at a time: windows that open together end up half drawn.
                    passed += [
                        snapshot("light", "light"),
                        snapshot("dark", "dark"),
                        snapshot("scrolled-light", "light", **scrolled),
                        snapshot("scrolled-dark", "dark", **scrolled),
                        snapshot("hover-light", "light", **hover),
                        snapshot("hover-dark", "dark", **hover),
                        snapshot("forms", "light", RUSTCHROME_UI_TEST_SNAPSHOT_FORMS="1"),
                        snapshot("private", "dark", **private),
                        snapshot("settings", "light", **settings),
                        snapshot("spanish", "light", **spanish),
                        snapshot("profiles-window", "light", **choice),
                        snapshot("storage", "dark", **storage),
                    ]
        finally:
            for store in stores:
                folder = Path.home() / "Library/WebKit/rustchrome-macos/WebsiteDataStore"
                shutil.rmtree(folder / store.lower(), ignore_errors=True)
                shutil.rmtree(folder / store, ignore_errors=True)
    if not all(passed):
        # A check that stopped half way may have left its made-up logins behind.
        for store in stores:
            command = ["security", "delete-internet-password", "-d"]
            subprocess.run(
                [*command, f"RustChrome self-test {store}"],
                stdout=subprocess.DEVNULL,
                stderr=subprocess.DEVNULL,
                timeout=20,
            )
        sys.exit("Native macOS checks FAILED")
    print("All native macOS checks passed")


if __name__ == "__main__":
    main()
