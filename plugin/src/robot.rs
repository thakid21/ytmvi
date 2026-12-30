//! A test game played by a script: with a file `robot.on` in the plugin's folder the game and the plugin see
//! one pad, whose buttons are the steps written into `robot.txt`, and no real pad or keyboard at all. So a test
//! runs beside someone who plays on the same PC. Only in builds with the feature `robot`.

use std::sync::atomic::{AtomicBool, AtomicI16, AtomicU16, AtomicU32, Ordering};
use std::time::Duration;

static ON: AtomicBool = AtomicBool::new(false);
static BUTTONS: AtomicU16 = AtomicU16::new(0);
/// Left and right trigger, 0 or 255.
static TRIGGERS: [AtomicU16; 2] = [AtomicU16::new(0), AtomicU16::new(0)];
/// The right stick, up being more in the second.
static STICK: [AtomicI16; 2] = [AtomicI16::new(0), AtomicI16::new(0)];
static PACKET: AtomicU32 = AtomicU32::new(1);
const NAMES: [(&str, u16); 14] = [("up", 1), ("down", 2), ("left", 4), ("right", 8), ("start", 0x10), ("view", 0x20), ("ls", 0x40), ("rs", 0x80), ("lb", 0x100), ("rb", 0x200), ("a", 0x1000), ("b", 0x2000), ("x", 0x4000), ("y", 0x8000)];

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// The packet's number, the buttons and the triggers.
pub fn state() -> (u32, u16, [u8; 2]) {
    (PACKET.load(Ordering::Relaxed), BUTTONS.load(Ordering::Relaxed), [0, 1].map(|side| TRIGGERS[side].load(Ordering::Relaxed) as u8))
}

pub fn stick() -> [i16; 2] {
    [0, 1].map(|axis| STICK[axis].load(Ordering::Relaxed))
}

fn set(name: &str, down: bool) {
    if let Some((_, bit)) = NAMES.iter().find(|(known, _)| *known == name) {
        if down { BUTTONS.fetch_or(*bit, Ordering::Relaxed) } else { BUTTONS.fetch_and(!bit, Ordering::Relaxed) };
    } else if let Some(side) = ["lt", "rt"].iter().position(|known| *known == name) {
        TRIGGERS[side].store(if down { 255 } else { 0 }, Ordering::Relaxed);
    }
    const PUSHED: [(&str, usize, i16); 4] = [("rup", 1, 32000), ("rdown", 1, -32000), ("rleft", 0, -32000), ("rright", 0, 32000)];
    if let Some((_, axis, value)) = PUSHED.iter().find(|(known, ..)| *known == name) {
        STICK[*axis].store(if down { *value } else { 0 }, Ordering::Relaxed);
    }
    PACKET.fetch_add(1, Ordering::Relaxed);
}

/// Steps: `a:120` pressed so many milliseconds, `+left` held from now on, `-left` let go, `wait:500`.
fn play(steps: &str) {
    for step in steps.split_whitespace() {
        if let Some(name) = step.strip_prefix('+') {
            set(name, true);
        } else if let Some(name) = step.strip_prefix('-') {
            set(name, false);
        } else {
            let (name, ms) = step.split_once(':').unwrap_or((step, "120"));
            let time = Duration::from_millis(ms.parse().unwrap_or(120));
            if name != "wait" {
                set(name, true);
            }
            std::thread::sleep(time);
            if name != "wait" {
                set(name, false);
                std::thread::sleep(Duration::from_millis(120));
            }
        }
    }
}

pub fn start() {
    // The helpers load this library too, before the game does anything: only the game has a robot.
    let game = std::env::current_exe().is_ok_and(|exe| exe.file_name().is_some_and(|name| ["vodka.exe", "vodka-continued.exe", "larp.exe", "victory-amd.exe", "tequila.exe", "clancy.exe", "darner.exe"].iter().any(|game| name.eq_ignore_ascii_case(game))));
    let folder = crate::folder::data();
    if !game || !folder.join("robot.on").is_file() {
        return;
    }
    ON.store(true, Ordering::SeqCst);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(6));
        crate::vicehook::log(&format!("robot: the buttons are a script's: {:?}", crate::hold::install()));
        while !crate::plugin::SHUTDOWN.load(Ordering::SeqCst) {
            if let Ok(steps) = std::fs::read_to_string(folder.join("robot.txt")) {
                let _ = std::fs::remove_file(folder.join("robot.txt"));
                play(&steps);
                let _ = std::fs::write(folder.join("robot.done"), steps);
            }
            std::thread::sleep(Duration::from_millis(40));
        }
    });
}
