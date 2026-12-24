//! # What this PC is doing: its name, its memory, and how busy it is
//!
//! A time measured while other programs run says less than one measured on a quiet PC, so every row of the report
//! carries how busy the PC was with OTHER things ([`Watch`]). The memory numbers let a run stop itself before it takes
//! more than its share.
//!
//! The standard library can't read any of this, and the bench brings in no new crates, so on Windows it asks Windows
//! directly (six small calls, the only `unsafe` here); on Linux it reads `/proc`. Anywhere else the answers are
//! "unknown" (None) and the report says so.

use std::time::Instant;

/// Processor time used since the PC (or this program) started, in seconds, added up over all processor threads.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CpuTimes {
    /// Everything on the PC that wasn't idle.
    pub pc_busy: f64,
    /// This program alone.
    pub ours: f64,
}

/// Processor threads this program may use.
pub fn threads() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

/// The PC's memory in bytes, if it can be read.
pub fn memory_total() -> Option<u64> {
    system::memory_total()
}

/// The memory this program uses now, in bytes, if it can be read.
pub fn memory_ours() -> Option<u64> {
    system::memory_ours()
}

/// The processor's name, or "unknown".
pub fn cpu_name() -> String {
    system::cpu_name().unwrap_or_else(|| "unknown".into())
}

/// Is this program running below normal priority (as it should while someone else uses the PC)?
pub fn priority() -> &'static str {
    system::priority()
}

/// How busy the PC was over a stretch of time, as shares of ALL its processor threads (0 to 100).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Busy {
    pub ours_pct: f64,
    pub others_pct: f64,
    /// Processor seconds this program used in the stretch.
    pub ours_s: f64,
}

/// A stopwatch for [`Busy`].
pub struct Watch {
    started: Instant,
    from: Option<CpuTimes>,
}

impl Watch {
    /// Start watching.
    pub fn start() -> Watch {
        Watch {
            started: Instant::now(),
            from: system::cpu_times(),
        }
    }

    /// How busy the PC has been since [`Watch::start`] (None: this system can't say).
    pub fn read(&self) -> Option<Busy> {
        let (from, to) = (self.from?, system::cpu_times()?);
        Some(busy(
            from,
            to,
            self.started.elapsed().as_secs_f64(),
            threads(),
        ))
    }
}

/// Turn two readings `seconds` apart into shares of the whole PC.
fn busy(from: CpuTimes, to: CpuTimes, seconds: f64, threads: usize) -> Busy {
    let all = (seconds * threads as f64).max(1e-9);
    let ours = (to.ours - from.ours).max(0.0);
    let pc = (to.pc_busy - from.pc_busy).max(ours); // the two clocks are read a moment apart
    Busy {
        ours_pct: 100.0 * ours / all,
        others_pct: 100.0 * (pc - ours) / all,
        ours_s: ours,
    }
}

/// Programs worth naming if they run beside a measurement (builds and the game). Others are only counted in
/// [`Busy::others_pct`]: what else someone has open is theirs.
const WORTH_NAMING: [&str; 6] = [
    "cargo",
    "rustc",
    "link",
    "clippy-driver",
    "sa_harness",
    "stars-above-mq",
];

/// Which of the programs in [`WORTH_NAMING`] are running now, e.g. "cargo × 2, rustc × 6", or "none".
pub fn known_programs() -> String {
    let Some(list) = system::program_list() else {
        return "unknown".into();
    };
    name_programs(&list)
}

fn name_programs(running: &[String]) -> String {
    let found: Vec<String> = (WORTH_NAMING.iter())
        .filter_map(|name| {
            let n = running.iter().filter(|r| r.as_str() == *name).count();
            (n > 0).then(|| format!("{name} × {n}"))
        })
        .collect();
    if found.is_empty() {
        "none".into()
    } else {
        found.join(", ")
    }
}

#[cfg(windows)]
mod system {
    use super::CpuTimes;
    use std::ffi::c_void;
    use std::process::Command;

    /// A Windows time: 100-nanosecond steps, in two halves.
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct FileTime {
        low: u32,
        high: u32,
    }

    impl FileTime {
        fn seconds(self) -> f64 {
            ((self.high as u64) << 32 | self.low as u64) as f64 / 1e7
        }
    }

    /// `MEMORYSTATUSEX`: how much memory the PC has. The caller fills in `length`.
    #[repr(C)]
    #[derive(Default)]
    struct MemoryStatus {
        length: u32,
        load: u32,
        total_physical: u64,
        rest: [u64; 6],
    }

    /// `PROCESS_MEMORY_COUNTERS`: what one program uses. The caller fills in `length`.
    #[repr(C)]
    #[derive(Default)]
    struct ProcessMemory {
        length: u32,
        page_faults: u32,
        peak_working_set: usize,
        working_set: usize,
        rest: [usize; 4],
        /// Memory asked for, whether or not it is in RAM right now.
        committed: usize,
        peak_committed: usize,
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> *mut c_void;
        fn GetPriorityClass(process: *mut c_void) -> u32;
        fn GetSystemTimes(idle: *mut FileTime, kernel: *mut FileTime, user: *mut FileTime) -> i32;
        fn GetProcessTimes(
            process: *mut c_void,
            created: *mut FileTime,
            exited: *mut FileTime,
            kernel: *mut FileTime,
            user: *mut FileTime,
        ) -> i32;
        fn GlobalMemoryStatusEx(status: *mut MemoryStatus) -> i32;
        fn K32GetProcessMemoryInfo(
            process: *mut c_void,
            counters: *mut ProcessMemory,
            length: u32,
        ) -> i32;
    }

    pub fn cpu_times() -> Option<CpuTimes> {
        let [mut idle, mut kernel, mut user] = [FileTime::default(); 3];
        let [mut created, mut exited, mut our_kernel, mut our_user] = [FileTime::default(); 4];
        // SAFETY: every pointer is to a live value of the size Windows expects; the calls only write into them.
        let ok = unsafe {
            GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0
                && GetProcessTimes(
                    GetCurrentProcess(),
                    &mut created,
                    &mut exited,
                    &mut our_kernel,
                    &mut our_user,
                ) != 0
        };
        ok.then(|| CpuTimes {
            // Windows counts idle time as kernel time.
            pc_busy: kernel.seconds() + user.seconds() - idle.seconds(),
            ours: our_kernel.seconds() + our_user.seconds(),
        })
    }

    pub fn memory_total() -> Option<u64> {
        let mut status = MemoryStatus {
            length: size_of::<MemoryStatus>() as u32,
            ..Default::default()
        };
        // SAFETY: `status` is live and says its own size, as the call asks.
        (unsafe { GlobalMemoryStatusEx(&mut status) } != 0).then_some(status.total_physical)
    }

    pub fn memory_ours() -> Option<u64> {
        let length = size_of::<ProcessMemory>() as u32;
        let mut counters = ProcessMemory {
            length,
            ..Default::default()
        };
        // SAFETY: `counters` is live and `length` is its real size.
        let ok = unsafe { K32GetProcessMemoryInfo(GetCurrentProcess(), &mut counters, length) };
        (ok != 0).then_some(counters.committed as u64)
    }

    pub fn priority() -> &'static str {
        // SAFETY: the current process's handle is always valid.
        match unsafe { GetPriorityClass(GetCurrentProcess()) } {
            0x20 => "normal",
            0x4000 => "below normal",
            0x40 => "idle",
            0x8000 | 0x80 | 0x100 => "above normal",
            _ => "unknown",
        }
    }

    pub fn cpu_name() -> Option<String> {
        let key = r"HKLM\HARDWARE\DESCRIPTION\System\CentralProcessor\0";
        let out = Command::new("reg")
            .args(["query", key, "/v", "ProcessorNameString"])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        Some(text.split("REG_SZ").nth(1)?.trim().to_string())
    }

    pub fn program_list() -> Option<Vec<String>> {
        let out = Command::new("tasklist")
            .args(["/fo", "csv", "/nh"])
            .output()
            .ok()?;
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        // Each line starts with "name.exe",
        Some(
            (text.lines())
                .filter_map(|l| l.split('"').nth(1))
                .map(|n| n.trim_end_matches(".exe").to_string())
                .collect(),
        )
    }
}

#[cfg(target_os = "linux")]
mod system {
    use super::CpuTimes;
    use std::fs::read_to_string;

    /// Linux counts processor time in steps of 1/100 s on every common build.
    const STEPS_PER_S: f64 = 100.0;

    pub fn cpu_times() -> Option<CpuTimes> {
        let stat = read_to_string("/proc/stat").ok()?;
        // "cpu  user nice system idle iowait irq softirq steal …"
        let n: Vec<f64> = (stat.lines().next()?.split_whitespace().skip(1))
            .filter_map(|v| v.parse().ok())
            .collect();
        let busy: f64 = n.iter().take(8).sum::<f64>() - n.get(3)? - n.get(4)?;
        let own = read_to_string("/proc/self/stat").ok()?;
        // Fields 14 and 15 (user, system); counted after the program's name, which may hold spaces.
        let rest: Vec<&str> = own.rsplit(')').next()?.split_whitespace().collect();
        let ours = rest.get(11)?.parse::<f64>().ok()? + rest.get(12)?.parse::<f64>().ok()?;
        Some(CpuTimes {
            pc_busy: busy / STEPS_PER_S,
            ours: ours / STEPS_PER_S,
        })
    }

    /// A "Name:   123 kB" line of a /proc file, in bytes.
    fn kb_line(file: &str, name: &str) -> Option<u64> {
        let text = read_to_string(file).ok()?;
        let line = text.lines().find(|l| l.starts_with(name))?;
        Some(line.split_whitespace().nth(1)?.parse::<u64>().ok()? * 1024)
    }

    pub fn memory_total() -> Option<u64> {
        kb_line("/proc/meminfo", "MemTotal:")
    }

    pub fn memory_ours() -> Option<u64> {
        kb_line("/proc/self/status", "VmRSS:")
    }

    pub fn priority() -> &'static str {
        "unknown"
    }

    pub fn cpu_name() -> Option<String> {
        let text = read_to_string("/proc/cpuinfo").ok()?;
        let line = text.lines().find(|l| l.starts_with("model name"))?;
        Some(line.split(':').nth(1)?.trim().to_string())
    }

    pub fn program_list() -> Option<Vec<String>> {
        let names = (std::fs::read_dir("/proc").ok()?.flatten())
            .filter_map(|e| read_to_string(e.path().join("comm")).ok())
            .map(|n| n.trim().to_string());
        Some(names.collect())
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod system {
    use super::CpuTimes;

    pub fn cpu_times() -> Option<CpuTimes> {
        None
    }
    pub fn memory_total() -> Option<u64> {
        None
    }
    pub fn memory_ours() -> Option<u64> {
        None
    }
    pub fn priority() -> &'static str {
        "unknown"
    }
    pub fn cpu_name() -> Option<String> {
        None
    }
    pub fn program_list() -> Option<Vec<String>> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shares_are_of_the_whole_pc() {
        let from = CpuTimes {
            pc_busy: 100.0,
            ours: 10.0,
        };
        let to = CpuTimes {
            pc_busy: 112.0,
            ours: 14.0,
        };
        // 2 s on 4 threads = 8 processor seconds: 4 ours, 8 of other programs (more than fits: just arithmetic).
        let b = busy(from, to, 2.0, 4);
        assert_eq!((b.ours_pct, b.others_pct, b.ours_s), (50.0, 100.0, 4.0));
    }

    #[test]
    fn only_known_programs_are_named() {
        let running = ["cargo", "secret-diary", "rustc", "rustc"].map(String::from);
        assert_eq!(name_programs(&running), "cargo × 1, rustc × 2");
        assert_eq!(name_programs(&[]), "none");
    }

    /// The real readings make sense on the systems that have them (this catches a wrong struct layout).
    #[test]
    #[cfg(any(windows, target_os = "linux"))]
    fn the_readings_are_believable() {
        let watch = Watch::start();
        let block = vec![1u8; 64 << 20]; // 64 MB, written, so it counts
        assert!(block.iter().map(|&b| b as u64).sum::<u64>() > 0);
        let total = memory_total().expect("the PC's memory");
        let ours = memory_ours().expect("our memory");
        assert!((1 << 30..1 << 44).contains(&total), "{total}");
        assert!((64 << 20..total).contains(&ours), "{ours}");
        let busy = watch.read().expect("processor times");
        assert!((0.0..=101.0).contains(&busy.ours_pct), "{busy:?}");
    }
}
