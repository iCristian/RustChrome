//! CPU and memory of the browser and the WebKit processes that work for it.

use std::collections::HashMap;
use std::io;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Sample {
    pub cpu_time: Duration,
    /// What Activity Monitor shows as "Memory".
    pub bytes: u64,
}

fn ticks_to_duration(ticks: u64) -> Duration {
    #[repr(C)]
    struct Timebase {
        numerator: u32,
        denominator: u32,
    }
    extern "C" {
        fn mach_timebase_info(info: *mut Timebase) -> libc::c_int;
    }
    let mut base = Timebase {
        numerator: 1,
        denominator: 1,
    };
    unsafe { mach_timebase_info(&mut base) };
    let nanos = u128::from(ticks) * u128::from(base.numerator) / u128::from(base.denominator);
    Duration::from_nanos(nanos as u64)
}

pub fn sample(pid: i32) -> io::Result<Sample> {
    unsafe {
        let mut info: libc::rusage_info_v2 = std::mem::zeroed();
        let result = libc::proc_pid_rusage(
            pid,
            libc::RUSAGE_INFO_V2,
            (&mut info as *mut libc::rusage_info_v2).cast(),
        );
        if result != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Sample {
            cpu_time: ticks_to_duration(info.ri_user_time + info.ri_system_time),
            bytes: info.ri_phys_footprint,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Usage {
    /// Percent of one core; `None` until there are two samples to compare.
    pub cpu: Option<f64>,
    pub browser: u64,
    pub helpers: u64,
    pub helper_count: usize,
}

#[derive(Default)]
pub struct Monitor {
    previous: Option<(Instant, HashMap<i32, Duration>)>,
}

impl Monitor {
    /// Measure this process and `helpers`. A helper that has just quit is skipped.
    pub fn update(&mut self, helpers: &[i32]) -> io::Result<Usage> {
        let own = std::process::id() as i32;
        let mut samples = HashMap::from([(own, sample(own)?)]);
        for pid in helpers.iter().filter(|pid| **pid > 0) {
            if let Ok(sample) = sample(*pid) {
                samples.insert(*pid, sample);
            }
        }
        let now = Instant::now();
        let cpu = self.previous.as_ref().and_then(|(time, old)| {
            let elapsed = now.duration_since(*time).as_secs_f64();
            // A process seen for the first time has nothing to compare with yet.
            let used: Duration = samples
                .iter()
                .filter_map(|(pid, sample)| sample.cpu_time.checked_sub(*old.get(pid)?))
                .sum();
            (elapsed > 0.0).then(|| used.as_secs_f64() / elapsed * 100.0)
        });
        let total: u64 = samples.values().map(|sample| sample.bytes).sum();
        let browser = samples[&own].bytes;
        let helper_count = samples.len() - 1;
        let times = samples.into_iter().map(|(pid, s)| (pid, s.cpu_time));
        self.previous = Some((now, times.collect()));
        Ok(Usage {
            cpu,
            browser,
            helpers: total - browser,
            helper_count,
        })
    }
}

pub fn label(usage: &Usage, complete: bool) -> String {
    use crate::language::{say, tr};
    let megabytes = |bytes: u64| format!("{:.0}", bytes as f64 / 1_048_576.0);
    let cpu = usage
        .cpu
        .map_or_else(|| tr("measuring…").into(), |value| format!("{value:.1}%"));
    if !complete {
        return say!(
            "CPU {}    Memory {} MB (browser only)",
            cpu,
            megabytes(usage.browser)
        );
    }
    say!(
        "CPU {}    Memory {} MB (browser {}, pages {})    {} processes",
        cpu,
        megabytes(usage.browser + usage.helpers),
        megabytes(usage.browser),
        megabytes(usage.helpers),
        usage.helper_count + 1
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn measures_cpu_after_work_and_agrees_with_getrusage() {
        let mut monitor = Monitor::default();
        assert!(monitor.update(&[]).unwrap().cpu.is_none());
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(150) {
            std::hint::black_box(123_456_u64.wrapping_mul(123_456));
        }
        let usage = monitor.update(&[]).unwrap();
        assert!(usage.cpu.unwrap() > 10.0);
        assert!(usage.browser > 0 && usage.helpers == 0);

        // The clock unit differs between Intel and Apple silicon.
        let mut own: libc::rusage = unsafe { std::mem::zeroed() };
        unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut own) };
        let seconds = |t: libc::timeval| t.tv_sec as f64 + t.tv_usec as f64 / 1_000_000.0;
        let expected = seconds(own.ru_utime) + seconds(own.ru_stime);
        let measured = sample(std::process::id() as i32).unwrap().cpu_time;
        assert!((measured.as_secs_f64() - expected).abs() < 0.1 + expected * 0.1);
    }

    #[test]
    fn counts_helpers_and_survives_one_that_quit() {
        let mut child = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(50));
        let pid = child.id() as i32;
        let mut monitor = Monitor::default();
        let with = monitor.update(&[pid, 0]).unwrap();
        child.kill().unwrap();
        child.wait().unwrap();
        assert!(with.helper_count == 1 && with.helpers > 0);
        let without = monitor.update(&[pid]).unwrap();
        assert_eq!((without.helper_count, without.helpers), (0, 0));
    }

    #[test]
    fn label_says_when_only_the_browser_was_measured() {
        let usage = Usage {
            cpu: Some(3.12),
            browser: 100 * 1_048_576,
            helpers: 200 * 1_048_576,
            helper_count: 3,
        };
        assert_eq!(
            label(&usage, true),
            "CPU 3.1%    Memory 300 MB (browser 100, pages 200)    4 processes"
        );
        assert!(label(&usage, false).ends_with("100 MB (browser only)"));
    }
}
