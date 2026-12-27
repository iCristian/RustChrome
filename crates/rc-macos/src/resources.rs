use std::io;
use std::time::{Duration, Instant};

#[repr(C)]
#[derive(Default)]
struct ProcTaskInfo {
    virtual_size: u64,
    resident_size: u64,
    total_user: u64,
    total_system: u64,
    threads_user: u64,
    threads_system: u64,
    rest: [i32; 12],
}

extern "C" {
    fn proc_pidinfo(
        pid: libc::c_int,
        flavor: libc::c_int,
        arg: u64,
        buffer: *mut libc::c_void,
        size: libc::c_int,
    ) -> libc::c_int;
}

#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub cpu_time: Duration,
    pub resident_bytes: u64,
}

pub fn sample() -> io::Result<Sample> {
    unsafe {
        let mut usage: libc::rusage = std::mem::zeroed();
        if libc::getrusage(libc::RUSAGE_SELF, &mut usage) != 0 {
            return Err(io::Error::last_os_error());
        }
        let convert = |tv: libc::timeval| {
            Duration::from_secs(tv.tv_sec as u64) + Duration::from_micros(tv.tv_usec as u64)
        };
        let mut info = ProcTaskInfo::default();
        let size = std::mem::size_of::<ProcTaskInfo>();
        let result = proc_pidinfo(
            libc::getpid(),
            4,
            0,
            (&mut info as *mut ProcTaskInfo).cast(),
            size as libc::c_int,
        );
        if result != size as libc::c_int {
            return Err(io::Error::other(format!(
                "proc_pidinfo failed (returned {result})"
            )));
        }
        Ok(Sample {
            cpu_time: convert(usage.ru_utime) + convert(usage.ru_stime),
            resident_bytes: info.resident_size,
        })
    }
}

pub fn cpu_percent(previous: Sample, current: Sample, elapsed: Duration) -> Option<f64> {
    let cpu = current.cpu_time.checked_sub(previous.cpu_time)?;
    if elapsed.is_zero() {
        None
    } else {
        Some(cpu.as_secs_f64() / elapsed.as_secs_f64() * 100.0)
    }
}

#[derive(Default)]
pub struct Monitor {
    previous: Option<(Instant, Sample)>,
}

impl Monitor {
    pub fn update(&mut self) -> io::Result<(Option<f64>, u64)> {
        let current = sample()?;
        let now = Instant::now();
        let cpu = self
            .previous
            .and_then(|(time, old)| cpu_percent(old, current, now.duration_since(time)));
        self.previous = Some((now, current));
        Ok((cpu, current.resident_bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_rate_uses_interval_and_rejects_bad_samples() {
        let sample = |millis| Sample {
            cpu_time: Duration::from_millis(millis),
            resident_bytes: 0,
        };
        assert_eq!(
            cpu_percent(sample(200), sample(700), Duration::from_secs(1)),
            Some(50.0)
        );
        assert_eq!(
            cpu_percent(sample(700), sample(200), Duration::from_secs(1)),
            None
        );
        assert_eq!(cpu_percent(sample(0), sample(1), Duration::ZERO), None);
        assert_eq!(
            cpu_percent(sample(0), sample(2000), Duration::from_secs(1)),
            Some(200.0)
        );
    }

    #[test]
    fn measures_current_process() {
        let sample = sample().unwrap();
        assert!(sample.resident_bytes > 0);
        let output = std::process::Command::new("/bin/ps")
            .args(["-o", "rss=", "-p", &std::process::id().to_string()])
            .output()
            .unwrap();
        assert!(output.status.success());
        let rss_kib: u64 = String::from_utf8(output.stdout)
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let difference = sample.resident_bytes.abs_diff(rss_kib * 1024);
        assert!(difference < sample.resident_bytes / 3 + 4 * 1024 * 1024);
    }

    #[test]
    fn monitor_reports_cpu_after_work() {
        let mut monitor = Monitor::default();
        assert!(monitor.update().unwrap().0.is_none());
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(100) {
            std::hint::black_box(123456_u64.wrapping_mul(123456));
        }
        let (cpu, memory) = monitor.update().unwrap();
        assert!(cpu.unwrap() > 10.0);
        assert!(memory > 0);
    }
}
