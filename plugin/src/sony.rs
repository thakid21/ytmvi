//! A PlayStation pad (DualShock 4, DualSense) the runner reads by itself, as a HID device: neither Windows' XInput
//! nor the loader shows it.
//! Its reports are looked at where the runner takes them (`ReadFile`, then `GetOverlappedResultEx`): the plugin
//! gets the buttons from there, and what `hold` keeps from the game is taken out of the report before the
//! runner sees it. Only pointers in the runner's import table are changed.

use std::cell::Cell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};

use crate::hold::{self, A, B, DOWN, LB, LEFT, RB, RIGHT, RS, Stick, UP, X, Y};

/// Without a report for this long there is no pad.
const STALE: u64 = 500;
/// The longest report of these pads is 547 bytes: a longer read is of something else.
const LONGEST: u32 = 1024;
/// A DualSense's report over USB; over Bluetooth it is 78.
const USB: usize = 64;
const LT: u16 = 0x04;
const RT: u16 = 0x08;
/// The first button byte's face buttons, and the second one's, as XInput's bits.
const FACE: [(u8, u16); 4] = [(0x10, X), (0x20, A), (0x40, B), (0x80, Y)];
const REST: [(u8, u16); 6] = [(0x01, LB), (0x02, RB), (0x10, 0x0020), (0x20, 0x0010), (0x40, 0x0040), (0x80, RS)];
/// The D-pad's eight ways, clockwise from up; 8 is let go.
const HAT: [u16; 8] = [UP, UP | RIGHT, RIGHT, RIGHT | DOWN, DOWN, DOWN | LEFT, LEFT, LEFT | UP];

/// Buttons, triggers and the right stick (up is more), as XInput has them.
pub type Seen = (u16, u8, u8, [i16; 4]);

static SEEN: AtomicU64 = AtomicU64::new(0);
static SEEN_AT: AtomicU64 = AtomicU64::new(0);
static TRIED: AtomicBool = AtomicBool::new(false);
static READ_REAL: AtomicUsize = AtomicUsize::new(0);
static READ_AT: AtomicUsize = AtomicUsize::new(0);
static DONE_REAL: AtomicUsize = AtomicUsize::new(0);
static DONE_AT: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    /// The read this thread waits for: its OVERLAPPED, the buffer and its length.
    static READING: Cell<(usize, usize, usize)> = const { Cell::new((0, 0, 0)) };
    /// The handle asked about last, and which pad it is.
    static KNOWN: Cell<(usize, Option<Kind>)> = const { Cell::new((0, None)) };
}

/// The two lay their reports out differently.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    DualShock4,
    DualSense,
}

/// The pad the listener uses is this one: the panel shows its signs, not an Xbox pad's.
pub static SHOWN: AtomicBool = AtomicBool::new(false);

/// What a button named as on an Xbox pad is called here.
pub fn name(button: &str) -> &str {
    if !SHOWN.load(Ordering::Relaxed) {
        return button;
    }
    match button {
        "A" => "Cross",
        "B" => "Circle",
        "X" => "Square",
        "Y" => "Triangle",
        "LT" => "L2",
        "RT" => "R2",
        "LB" => "L1",
        "RB" => "R1",
        "RS" => "R3",
        other => other,
    }
}

type Read = unsafe extern "system" fn(*mut c_void, *mut u8, u32, *mut u32, *mut c_void) -> i32;
type Done = unsafe extern "system" fn(*mut c_void, *const c_void, *mut u32, u32, i32) -> i32;

/// Where the sticks, the triggers and the buttons are in a report. A DualSense over Bluetooth sends the short 0x01
/// until it is asked for the whole 0x31.
fn places(kind: Kind, report: &[u8]) -> Option<(usize, usize, usize)> {
    let places = match (kind, report.first()?) {
        (Kind::DualSense, 0x01) if report.len() == USB => (1, 5, 8),
        (Kind::DualSense, 0x31) => (2, 6, 9),
        (_, 0x01) => (1, 8, 5),
        (Kind::DualShock4, 0x11) => (3, 10, 7),
        _ => return None,
    };
    (report.len() >= places.1.max(places.2) + 2).then_some(places)
}

fn parse(kind: Kind, report: &[u8]) -> Option<Seen> {
    let (sticks, triggers, buttons) = places(kind, report)?;
    let axis = |at: usize, sign: i32| ((i32::from(report[at]) - 128) * 256 * sign).clamp(-32768, 32767) as i16;
    let (first, second) = (report[buttons], report[buttons + 1]);
    let mut all = HAT.get(usize::from(first & 0xF)).copied().unwrap_or(0);
    all |= FACE.iter().filter(|(bit, _)| first & bit != 0).fold(0, |all, (_, button)| all | button);
    all |= REST.iter().filter(|(bit, _)| second & bit != 0).fold(0, |all, (_, button)| all | button);
    Some((all, report[triggers], report[triggers + 1], [axis(sticks, 1), axis(sticks + 1, -1), axis(sticks + 2, 1), axis(sticks + 3, -1)]))
}

/// The report as the game is to see it.
fn edit(kind: Kind, report: &mut [u8], hidden: u16, menu: bool, kept: u8, no_triggers: bool) {
    let (Some((sticks, triggers, buttons)), Some((pressed, ..))) = (places(kind, report), parse(kind, report)) else {
        return;
    };
    let mut told = hold::edited(pressed, hidden, menu);
    if menu {
        told &= !RIGHT;
    }
    let way = told & (UP | DOWN | LEFT | RIGHT);
    let hat = HAT.iter().position(|one| *one == way).unwrap_or(8) as u8;
    report[buttons] = FACE.iter().filter(|(_, button)| told & button != 0).fold(hat, |all, (bit, _)| all | bit);
    for (bit, _) in REST.iter().filter(|(_, button)| hidden & button != 0) {
        report[buttons + 1] &= !bit;
    }
    // Down is more here.
    if kept == Stick::Hidden as u8 {
        report[sticks + 2] = 128;
        report[sticks + 3] = 128;
    } else if kept == Stick::NoDown as u8 {
        report[sticks + 3] = report[sticks + 3].min(128);
    }
    if no_triggers {
        report[triggers..triggers + 2].fill(0);
        report[buttons + 1] &= !((LT | RT) as u8);
    }
}

unsafe extern "system" fn read_file(file: *mut c_void, buffer: *mut u8, length: u32, got: *mut u32, overlapped: *mut c_void) -> i32 {
    if !overlapped.is_null() && length <= LONGEST {
        READING.set((overlapped as usize, buffer as usize, length as usize));
    }
    let real: Read = unsafe { std::mem::transmute(READ_REAL.load(Ordering::Acquire)) };
    // Nothing after this: the caller asks for the last error.
    unsafe { real(file, buffer, length, got, overlapped) }
}

unsafe extern "system" fn read_done(file: *mut c_void, overlapped: *const c_void, got: *mut u32, wait: u32, alertable: i32) -> i32 {
    let real: Done = unsafe { std::mem::transmute(DONE_REAL.load(Ordering::Acquire)) };
    let done = unsafe { real(file, overlapped, got, wait, alertable) };
    if done == 0 {
        // Silent or gone: another pad can come back under the same handle.
        KNOWN.set((0, None));
    }
    let (reading, buffer, length) = READING.get();
    if done == 0 || reading != overlapped as usize || buffer == 0 || got.is_null() {
        return done;
    }
    READING.set((0, 0, 0));
    let Some(kind) = kind_of(file) else {
        return done;
    };
    let report = unsafe { std::slice::from_raw_parts_mut(buffer as *mut u8, length.min(*got as usize)) };
    if let Some((buttons, lt, rt, [_, _, x, y])) = parse(kind, report) {
        let packed = u64::from(buttons) | u64::from(lt) << 16 | u64::from(rt) << 24 | u64::from(x as u16) << 32 | u64::from(y as u16) << 48;
        SEEN.store(packed, Ordering::Relaxed);
        SEEN_AT.store(hold::now(), Ordering::Release);
        if let Some((hidden, menu, kept, no_triggers)) = hold::for_pad() {
            edit(kind, report, hidden, menu, kept, no_triggers);
        }
    }
    done
}

fn kind_of(file: *mut c_void) -> Option<Kind> {
    let (known, answer) = KNOWN.get();
    if known == file as usize {
        return answer;
    }
    #[cfg(test)]
    if let Some(kind) = tests::PRETENDED.get() {
        return Some(kind);
    }
    let mut about = Attributes { size: size_of::<Attributes>() as u32, vendor: 0, product: 0, version: 0 };
    let there = unsafe { HidD_GetAttributes(file, &mut about) } != 0;
    let answer = match (about.vendor, about.product) {
        (0x054C, 0x05C4 | 0x09CC | 0x0BA0) if there => Some(Kind::DualShock4),
        // The second is the DualSense Edge.
        (0x054C, 0x0CE6 | 0x0DF2) if there => Some(Kind::DualSense),
        _ => None,
    };
    KNOWN.set((file as usize, answer));
    answer
}

/// The pad as it is pressed, past what the game is told.
pub fn read() -> Option<Seen> {
    let at = SEEN_AT.load(Ordering::Acquire);
    if at == 0 || hold::now().saturating_sub(at) > STALE {
        return None;
    }
    let seen = SEEN.load(Ordering::Relaxed);
    Some((seen as u16, (seen >> 16) as u8, (seen >> 24) as u8, [0, 0, (seen >> 32) as u16 as i16, (seen >> 48) as u16 as i16]))
}

/// Puts both in, once. True when both stand.
pub fn install() -> bool {
    if !TRIED.swap(true, Ordering::SeqCst) {
        unsafe {
            if let (Some(read), Some(done)) = (hold::import(c"ReadFile"), hold::import(c"GetOverlappedResultEx")) {
                hold::put(read, read_file as Read as usize, &READ_REAL, &READ_AT);
                hold::put(done, read_done as Done as usize, &DONE_REAL, &DONE_AT);
            }
        }
    }
    READ_AT.load(Ordering::Acquire) != 0 && DONE_AT.load(Ordering::Acquire) != 0
}

/// Takes them out, and waits for a read that is still in ours (the runner waits half a second at most).
pub fn uninstall() {
    let out = unsafe { [hold::take_out(&READ_AT, read_file as Read as usize, &READ_REAL), hold::take_out(&DONE_AT, read_done as Done as usize, &DONE_REAL)] };
    if out.contains(&true) {
        std::thread::sleep(std::time::Duration::from_millis(600));
    }
}

#[repr(C)]
struct Attributes {
    size: u32,
    vendor: u16,
    product: u16,
    version: u16,
}

#[link(name = "hid")]
unsafe extern "system" {
    fn HidD_GetAttributes(file: *mut c_void, about: *mut Attributes) -> u8;
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        /// The pipe of a test is this pad.
        pub static PRETENDED: Cell<Option<Kind>> = const { Cell::new(None) };
    }

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn CreateNamedPipeW(name: *const u16, open: u32, mode: u32, most: u32, out: u32, inward: u32, wait: u32, security: *const c_void) -> *mut c_void;
        fn CreateEventW(security: *const c_void, manual: i32, set: i32, name: *const u16) -> *mut c_void;
        fn CloseHandle(handle: *mut c_void) -> i32;
        fn ReadFile(file: *mut c_void, buffer: *mut u8, length: u32, got: *mut u32, overlapped: *mut c_void) -> i32;
        fn GetOverlappedResultEx(file: *mut c_void, overlapped: *const c_void, got: *mut u32, wait: u32, alertable: i32) -> i32;
        fn GetLastError() -> u32;
    }

    /// As the runners read a pad: a read is begun, waited for until it is there (nothing comes at first), and the
    /// report is looked at. The plugin has to see what is pressed, the runner what `hold` leaves of it.
    #[test]
    fn a_runners_read_gives_the_plugin_the_pad_and_the_runner_what_is_left() {
        use std::io::Write;
        const IO_PENDING: u32 = 997;
        const TIMED_OUT: u32 = 258;
        READ_REAL.store(ReadFile as Read as usize, Ordering::SeqCst);
        DONE_REAL.store(GetOverlappedResultEx as Done as usize, Ordering::SeqCst);
        for (at, (kind, id, long)) in ALL.into_iter().enumerate() {
            PRETENDED.set(Some(kind));
            KNOWN.set((0, None));
            let name = format!(r"\\.\pipe\auxvi-pad-{}-{at}", std::process::id());
            let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
            // Read only and overlapped, message by message.
            let file = unsafe { CreateNamedPipeW(wide.as_ptr(), 0x4000_0001, 0x6, 1, 0, 4096, 0, std::ptr::null()) };
            assert!(file as isize != -1);
            let mut far = std::fs::OpenOptions::new().write(true).open(&name).unwrap();
            let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, std::ptr::null()) };
            let mut read = |sent: &[u8]| {
                let (mut buffer, mut got) = (vec![0u8; 547], 0u32);
                let mut overlapped = [0usize, 0, 0, event as usize];
                let (into, over) = (buffer.as_mut_ptr(), overlapped.as_mut_ptr().cast::<c_void>());
                assert_eq!((unsafe { read_file(file, into, 547, std::ptr::null_mut(), over) }, unsafe { GetLastError() }), (0, IO_PENDING));
                assert_eq!((unsafe { read_done(file, over, &mut got, 20, 0) }, unsafe { GetLastError() }), (0, TIMED_OUT));
                far.write_all(sent).unwrap();
                assert_ne!(unsafe { read_done(file, over, &mut got, 2000, 0) }, 0);
                buffer.truncate(got as usize);
                buffer
            };
            let pressed = report(kind, id, long, 6, 0x80, [200, 128], [7, 9]);
            hold::ask(hold::Told::default(), true);
            assert_eq!(read(&pressed), pressed, "nothing is asked for: the runner sees all of it");
            assert_eq!(super::read(), Some((LEFT | RS, 7, 9, [0, 0, 18432, 0])));
            hold::ask(hold::Told { hidden: RS | UP, menu: true, stick: Stick::Hidden, triggers: false }, true);
            assert_eq!(read(&pressed), report(kind, id, long, 6, 0, [128, 128], [7, 9]), "R3 is the panel's");
            assert_eq!(super::read(), Some((LEFT | RS, 7, 9, [0, 0, 18432, 0])), "the plugin still sees it");
            hold::ask(hold::Told::default(), true);
            unsafe { (CloseHandle(event), CloseHandle(file)) };
        }
        PRETENDED.set(None);
    }

    /// Each pad, the report's id and how long it is.
    const ALL: [(Kind, u8, usize); 6] = [(Kind::DualShock4, 0x01, 64), (Kind::DualShock4, 0x11, 78), (Kind::DualShock4, 0x11, 547), (Kind::DualSense, 0x01, 64), (Kind::DualSense, 0x01, 78), (Kind::DualSense, 0x31, 78)];

    fn report(kind: Kind, id: u8, long: usize, first: u8, second: u8, right: [u8; 2], triggers: [u8; 2]) -> Vec<u8> {
        let mut all = vec![0u8; long];
        all[0] = id;
        let (sticks, at, buttons) = places(kind, &all).unwrap();
        all[sticks..sticks + 4].copy_from_slice(&[128, 128, right[0], right[1]]);
        all[at..at + 2].copy_from_slice(&triggers);
        (all[buttons], all[buttons + 1]) = (first, second);
        all
    }

    #[test]
    fn a_report_is_read_as_xinput_has_it() {
        for (kind, id, long) in ALL {
            let seen = |first, second, right, triggers| parse(kind, &report(kind, id, long, first, second, right, triggers));
            assert_eq!(seen(8, 0, [128, 128], [0, 0]), Some((0, 0, 0, [0; 4])));
            assert_eq!(seen(6 | 0x20, 0x01, [255, 0], [9, 200]), Some((LEFT | A | LB, 9, 200, [0, 0, 32512, 32767])));
            assert_eq!(seen(3 | 0xD0, 0xF2, [0, 255], [0, 0]).unwrap().0, RIGHT | DOWN | X | B | Y | 0x02F0);
        }
        assert_eq!((parse(Kind::DualShock4, &[]), parse(Kind::DualShock4, &[1; 9]), parse(Kind::DualShock4, &[0x31; 78])), (None, None, None));
        assert_eq!((parse(Kind::DualSense, &[0x31; 10]), parse(Kind::DualSense, &[0x11; 78])), (None, None));
    }

    /// Where the runners' own reader (`playstation.rs`) finds them: L2, R2, the D-pad with the face buttons, L1 to R3.
    #[test]
    fn a_dualsense_is_read_where_the_runners_read_it() {
        for (id, long, l2, buttons) in [(0x01, 64, 5, 8), (0x01, 78, 8, 5), (0x31, 78, 6, 9)] {
            let mut all = vec![0u8; long];
            (all[0], all[l2], all[l2 + 1], all[buttons], all[buttons + 1]) = (id, 11, 22, 6, 0x80);
            let (pressed, lt, rt, _) = parse(Kind::DualSense, &all).unwrap();
            assert_eq!((pressed, lt, rt), (LEFT | RS, 11, 22));
        }
    }

    #[test]
    fn the_game_sees_the_menu_held_and_not_what_is_the_panels() {
        for (kind, id, long) in ALL {
            let report = |first, second, right, triggers| report(kind, id, long, first, second, right, triggers);
            let mut all = report(2 | 0x20 | 0x10, 0x0D, [200, 220], [90, 91]);
            edit(kind, &mut all, UP | DOWN | RIGHT | A | B, true, Stick::Hidden as u8, true);
            assert_eq!(all, report(6 | 0x10, 0x01, [128, 128], [0, 0]));
            let mut looked = report(6, 0, [10, 220], [5, 6]);
            edit(kind, &mut looked, DOWN, false, Stick::NoDown as u8, false);
            assert_eq!(looked, report(6, 0, [10, 128], [5, 6]));
            let mut same = report(1 | 0xF0, 0xFF, [1, 2], [3, 4]);
            edit(kind, &mut same, 0, false, Stick::Seen as u8, false);
            assert_eq!(same, report(1 | 0xF0, 0xFF, [1, 2], [3, 4]));
            // The stick pressed in opens the panel, and L1 and R1 turn its pages: none of them is the game's then.
            let mut pages = report(8, 0xFF, [128, 128], [0, 0]);
            edit(kind, &mut pages, RS | LB | RB, true, Stick::Seen as u8, false);
            assert_eq!(pages, report(6, 0x7C, [128, 128], [0, 0]));
        }
    }
}
