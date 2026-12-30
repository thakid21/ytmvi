//! What the unseen browser may take of the PC, as the listener set it: how often the memory it does not touch is taken
//! back and how soon it is closed. And what it does take, read from Windows.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{CloseHandle, FILETIME};
use windows::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2};
use windows::Win32::System::Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};

/// What the listener can choose. No ceiling on its processor time and no efficiency mode are among it: measured, even a
/// ceiling of one whole core now and then tears holes into the music, and the second takes more processor time, not less.
pub struct Level {
    pub name: &'static str,
    /// The memory not touched is taken back this often. Every ten seconds was heard: the song has holes then.
    pub trim: Duration,
    /// Paused or unheard for so long, the browser is closed and takes nothing.
    pub close: Duration,
}

pub const LEVELS: [Level; 3] = [
    Level { name: "Lowest", trim: Duration::from_secs(20), close: Duration::from_secs(15) },
    Level { name: "Low", trim: Duration::from_secs(30), close: Duration::from_secs(90) },
    Level { name: "Quick to resume", trim: Duration::from_secs(60), close: Duration::from_secs(600) },
];

/// Which of `LEVELS` the listener set.
static CHOSEN: AtomicUsize = AtomicUsize::new(1);
/// What it took last: hundredths of one core times ten, and megabytes. 0 and 0 while nothing runs.
static TAKES: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

pub fn choose(level: usize) {
    CHOSEN.store(level.min(LEVELS.len() - 1), Ordering::Relaxed);
}

pub fn level() -> &'static Level {
    &LEVELS[CHOSEN.load(Ordering::Relaxed)]
}

/// Reads what the browser takes, from one time to the next.
#[derive(Default)]
pub struct Meter {
    before: Option<(Instant, u64)>,
}

impl Meter {
    pub fn read(&mut self, pids: &[u32]) {
        let (mut time, mut memory) = (0u64, 0usize);
        for pid in pids {
            unsafe {
                let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, *pid) else {
                    continue;
                };
                let [mut made, mut ended, mut kernel, mut user] = [FILETIME::default(); 4];
                if GetProcessTimes(process, &raw mut made, &raw mut ended, &raw mut kernel, &raw mut user).is_ok() {
                    time += [kernel, user].iter().map(|time| u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)).sum::<u64>();
                }
                let mut counters = PROCESS_MEMORY_COUNTERS_EX2 { cb: size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32, ..Default::default() };
                if K32GetProcessMemoryInfo(process, (&raw mut counters).cast::<PROCESS_MEMORY_COUNTERS>(), counters.cb).as_bool() {
                    memory += counters.PrivateWorkingSetSize;
                }
                let _ = CloseHandle(process);
            }
        }
        if let Some((at, had)) = self.before.replace((Instant::now(), time)) {
            // Time is counted in tenths of a microsecond; kept in thousandths of a core.
            let share = time.saturating_sub(had) as f64 / 1e7 / at.elapsed().as_secs_f64().max(0.1);
            TAKES[0].store((share * 1000.0).round() as u32, Ordering::Relaxed);
        }
        TAKES[1].store((memory >> 20) as u32, Ordering::Relaxed);
    }

    pub fn over(&mut self) {
        self.before = None;
        TAKES.iter().for_each(|takes| takes.store(0, Ordering::Relaxed));
    }
}

/// When it was last asked for, in seconds since the first time: it is only measured for somebody who looks.
static ASKED: AtomicU32 = AtomicU32::new(0);

fn seconds() -> u32 {
    static FIRST: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
    FIRST.get_or_init(Instant::now).elapsed().as_secs() as u32 + 1
}

pub fn watched() -> bool {
    let asked = ASKED.load(Ordering::Relaxed);
    asked > 0 && seconds() < asked + 5
}

/// Thousandths of one core, and megabytes; None while no browser runs.
pub fn takes() -> Option<(u32, u32)> {
    ASKED.store(seconds(), Ordering::Relaxed);
    let [core, memory] = [0, 1].map(|at| TAKES[at].load(Ordering::Relaxed));
    (memory > 0).then_some((core, memory))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lower_level_lets_go_sooner() {
        assert!(LEVELS.windows(2).all(|two| two[0].trim < two[1].trim && two[0].close < two[1].close));
    }

    #[test]
    fn this_very_program_is_measured() {
        let mut meter = Meter::default();
        meter.read(&[std::process::id()]);
        assert!(takes().is_some_and(|(_, memory)| memory > 0));
        meter.over();
        assert_eq!(takes(), None);
    }
}
