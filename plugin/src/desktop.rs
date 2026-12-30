//! The Spotify app on this PC as the station's sound, for a listener who has set nothing up. Whatever the
//! app plays is what the station plays.
//!
//! - The sound is taken as `tap` takes it: the app's audio session is turned down so that the speakers
//!   stay silent, and a process loopback capture brings what it plays to the game's radio.
//! - What plays and the controls go over Windows' own media controls, the ones the keyboard's media keys
//!   use. No Spotify login is needed and nothing is asked of the network.
//! - The app's volume is the listener's: what it was is written to a small file before it is turned down
//!   and given back as soon as nobody listens. A game that ended badly is mended from that file: at once
//!   by a small guard that outlives the game (`guard`), or else when the game is next started.
//! - The YouTube Music window (`ytmusic`) is taken in just the same way: `Program` says which of the two a
//!   `Desktop` looks after, and how its processes and its part of the media controls are told.
//! - That window is never turned up while it gives sound. Its close button pressed during a song brings up a
//!   question of the page's own, and until that is answered the page takes no pause although the browser
//!   says it is paused: what counts is the sound itself, which Windows measures before the volume. Such a
//!   window stays silent until it has stopped or is gone, however long that takes; with the game gone too,
//!   the guard waits for it.

use std::cell::RefCell;
use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use windows::Media::Control::{GlobalSystemMediaTransportControlsSession as Session, GlobalSystemMediaTransportControlsSessionManager as Manager, GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status};
use windows::Storage::Streams::{Buffer, DataReader, InputStreamOptions};
use windows::Win32::Foundation::{CloseHandle, WAIT_TIMEOUT};
use windows::Win32::System::Com::{CLSCTX_LOCAL_SERVER, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize, IDispatch, IServiceProvider};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{CSIDL_DESKTOP, IShellBrowser, IShellDispatch2, IShellFolderViewDual, IShellWindows, SID_STopLevelBrowser, SVGIO_BACKGROUND, SWC_DESKTOP, SWFO_NEEDDISPATCH, ShellWindows};
use windows::core::{BSTR, Interface};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS};
use windows::Win32::System::JobObjects::{IsProcessInJob, JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, QueryInformationJobObject};
use windows::Win32::System::Threading::{GetCurrentProcess, INFINITE, OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};

use crate::audio::{CHANNELS, RATE};
use crate::even::Evener;
use crate::model::{App, Now};
use crate::tap::{self, DOWN, Flow, Held, Level, QUIET};
use crate::{kept, ytmusic};

const TICK: Duration = Duration::from_millis(40);
/// The app's processes are looked for this often, and what it plays is read this often.
const LOOK_EVERY: Duration = Duration::from_secs(1);
/// The PC's processes are listed again after this at the latest: the list takes 15 ms of processor time where
/// many programs run. In between the app's first process is asked whether it is still there, and a sound
/// session of a process that is not in the list has it read again at once.
const LIST_EVERY: Duration = Duration::from_secs(10);
/// And this often while the app is closed and nobody is tuned in to it.
const LIST_CLOSED_EVERY: Duration = Duration::from_secs(3);
/// So many processes that had a sound session and are gone are remembered at most.
const GONE_MOST: usize = 64;
const READ_EVERY: Duration = Duration::from_millis(200);
/// And this often while the station plays through the own player: the app is only kept an eye on.
const READ_IDLE_EVERY: Duration = Duration::from_secs(2);
const QUIET_EVERY: Duration = Duration::from_millis(250);
/// The unseen browser is steered by us, so nothing happens in it that was not asked for: this long after the last
/// such thing it is looked at only so often. Asking Windows five times a second was most of what the plugin took.
const CALM_AFTER: Duration = Duration::from_secs(8);
const CALM_EVERY: Duration = Duration::from_secs(2);
const CALM_TICK: Duration = Duration::from_millis(150);
const CALM_LOOK: Duration = Duration::from_secs(5);
/// Windows' media controls are asked for again this long after they could not be had.
const CONTROLS_EVERY: Duration = Duration::from_secs(5);
/// The same thing is not asked of the app twice within this.
const ASK_EVERY: Duration = Duration::from_secs(3);
/// Nobody listening for this long pauses the app; it carries on when someone listens again.
const LEFT_AFTER: Duration = Duration::from_millis(1500);
/// An app that plays on although it was asked to pause gets its volume back after this all the same.
const GIVE_UP: Duration = Duration::from_secs(4);
/// The app's last sound has gone this long after it stopped: its volume is the listener's again.
const SETTLE: Duration = Duration::from_millis(400);
/// Whether a window that was to be paused still gives sound is looked at this often.
const HEAR_EVERY: Duration = Duration::from_millis(100);
/// What the capture holds from before the app was turned down is over after this.
const SAFE_AFTER: Duration = Duration::from_millis(150);
/// The name Windows' rundll32 asks the plugin's file for the guard by.
const GUARD_ENTRY: &str = "ytm_volume_guard";
/// How often the guard tries to give the volume back before it leaves that to the next start.
const GUARD_TRIES: u32 = 5;
const NO_WINDOW: u32 = 0x0800_0000;
/// Asks Windows to start a program outside the job this one is in (`CREATE_BREAKAWAY_FROM_JOB`).
const OUT_OF_JOB: u32 = 0x0100_0000;

/// A window closed while it was turned down is not waited for: after this many tries, in which what Windows
/// keeps for its browser was put right, nothing is owed any more.
const CLOSED_TRIES: u32 = 10;
/// The listener's own browser is looked after for this long after the window was last turned down.
const SPARE_FOR: Duration = Duration::from_secs(5);
/// A volume owed to the app is tried to be given back this often.
const OWED_EVERY: Duration = Duration::from_secs(1);
/// The cover is read again this long after a song began: the app hands it over a little late.
const COVER_AGAIN: Duration = Duration::from_secs(2);
const COVER_MOST: u32 = 4 * 1024 * 1024;
const VOLUME_STEP: i64 = 8;
const FLOW_EVERY: Duration = Duration::from_secs(60);
const FLOW_CALM: u32 = 5;
/// What the app reports is this far ahead of what the capture has delivered.
const CAPTURE_BEHIND_MS: f64 = 60.0;
/// Milliseconds from the year 1601, where Windows counts from, to 1970.
const TO_UNIX_MS: f64 = 11_644_473_600_000.0;
/// A volume given back when nothing says what it was.
const FULL: Level = Level { volume: 1.0, muted: false };
/// The names of covers handed to `covers` begin with this.
pub const COVER: &str = "appcover:";

/// The isolated YouTube Music browser profile whose sound is captured.
#[derive(Debug, Clone, PartialEq)]
pub enum Program {
    Window(PathBuf),
}

impl Program {
    pub fn of_note(note: &Path) -> Program {
        Program::Window(note.with_file_name(ytmusic::FOLDER))
    }

    fn find(&self, all: &[(u32, u32, String)]) -> Option<(u32, Vec<u32>)> {
        let Program::Window(profile) = self;
        let first = ytmusic::first_process(profile).filter(|first| ytmusic::has_window(*first))?;
        Some((first, ytmusic::tree(first, all))).filter(|(_, ours)| !ours.is_empty())
    }

    fn pids(&self, all: &[(u32, u32, String)]) -> Vec<u32> {
        let Program::Window(profile) = self;
        ytmusic::first_process(profile).map(|first| ytmusic::tree(first, all)).unwrap_or_default()
    }

    fn moved(&self, root: u32) -> bool {
        let Program::Window(profile) = self;
        ytmusic::first_process(profile).filter(|first| ytmusic::has_window(*first)).unwrap_or_default() != root
    }

    fn says_it_plays(&self, manager: Option<&Manager>) -> bool {
        manager.and_then(|manager| self.session(manager)).and_then(|session| session.GetPlaybackInfo().ok()).and_then(|info| info.PlaybackStatus().ok()) == Some(Status::Playing)
    }

    fn session(&self, manager: &Manager) -> Option<Session> {
        let sessions = manager.GetSessions().ok()?;
        (0..sessions.Size().ok()?).filter_map(|at| sessions.GetAt(at).ok()).find(|session| session.SourceAppUserModelId().is_ok_and(|id| ytmusic::is_session(&id.to_string())))
    }

    fn stands(&self, open: bool) -> App {
        if open { App::WindowOpen } else { App::WindowClosed }
    }

    fn told(&self, line: &str) -> String {
        line.replace("the Spotify app", ytmusic::CALLED).replace("Spotify:", &format!("{}:", ytmusic::STATION))
    }

    fn guard_said(&self) -> &'static str {
        "ytmusic-volume-guard.txt"
    }
}

/// What the app lets be done with what it plays.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Can {
    play: bool,
    pause: bool,
    next: bool,
    previous: bool,
    seek: bool,
    shuffle: bool,
}

/// What the app plays, as Windows' media controls tell it.
#[derive(Debug, Clone, PartialEq, Default)]
struct Media {
    title: String,
    artist: String,
    album: String,
    playing: bool,
    /// Where it was, and the Unix ms that was true at.
    position_ms: f64,
    stamp_ms: f64,
    length_ms: f64,
    shuffle: bool,
    can: Can,
}

impl Media {
    fn place(&self, now_ms: f64) -> f64 {
        place(self.position_ms, self.stamp_ms, now_ms, self.playing, self.length_ms)
    }

    /// Frozen where it is when it stops, running from there when it starts.
    fn set_playing(&mut self, playing: bool, now_ms: f64) {
        (self.position_ms, self.stamp_ms) = (self.place(now_ms), now_ms);
        self.playing = playing;
    }
}

/// Where something is that was at `position_ms` at `stamp_ms`: it runs on while it plays, to its end at most.
fn place(position_ms: f64, stamp_ms: f64, now_ms: f64, playing: bool, length_ms: f64) -> f64 {
    let moved = if playing && stamp_ms > 0.0 { (now_ms - stamp_ms).max(0.0) } else { 0.0 };
    let most = if length_ms > 0.0 { length_ms } else { f64::MAX };
    (position_ms + moved).clamp(0.0, most)
}

/// Whether the PC's processes are listed again, `since` it was done last, for an app that was `open` then and
/// `moved` since or not, with someone tuned in or not (`awaited`).
fn list_due(since: Option<Duration>, open: bool, moved: bool, awaited: bool) -> bool {
    moved || since.is_none_or(|since| since >= if open { LIST_EVERY } else if awaited { LOOK_EVERY } else { LIST_CLOSED_EVERY })
}

/// Every process of the PC: its id, its parent's id and its program's name.
pub fn processes() -> Vec<(u32, u32, String)> {
    let mut all = Vec::new();
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return all;
        };
        let mut entry = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            let length = entry.szExeFile.iter().position(|letter| *letter == 0).unwrap_or(entry.szExeFile.len());
            all.push((entry.th32ProcessID, entry.th32ParentProcessID, String::from_utf16_lossy(&entry.szExeFile[..length])));
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
    all
}

/// How much another the app's slider has to be, in dB, to be written down; and how far down to be told of: songs
/// differ by a few themselves.
const SLIDER_STEP: f32 = 1.0;
const SLIDER_TOLD: f32 = 6.0;

fn write_slider(quieter: f32) -> String {
    format!("# How much quieter than usual this program plays, in decibels: its own volume slider is down.\r\n# The car radio makes up for it.\r\nquieter = {quieter:.1}\r\n")
}

fn read_slider(text: &str) -> Option<f32> {
    text.lines().filter_map(|line| line.split_once('=')).find(|(name, _)| name.trim() == "quieter").and_then(|(_, value)| value.trim().parse().ok())
}

/// The note of the app's volume as it is written to its file, with the id of the program that owes it (this one).
pub fn write_note(level: Level) -> String {
    format!("# The volume the app had before the car radio turned it down. It is given back from here.\r\nvolume = {}\r\nmuted = {}\r\nby = {}\r\n", level.volume, if level.muted { "yes" } else { "no" }, std::process::id())
}

/// The program that a note says it was written by.
fn owed_by(note: &str) -> Option<u32> {
    note.lines().filter_map(|line| line.split_once('=')).find(|(key, _)| key.trim() == "by").and_then(|(_, pid)| pid.trim().parse().ok())
}

/// Whether the note is another running program's by now, for the guard of program `pid`: the game was started
/// again and holds the window itself. Two that look after one window would undo each other's work.
fn taken_over(note: &str, pid: u32, runs: &dyn Fn(u32) -> bool) -> bool {
    owed_by(note).is_some_and(|by| by != pid && runs(by))
}

fn runs(pid: u32) -> bool {
    unsafe {
        OpenProcess(PROCESS_SYNCHRONIZE, false, pid).is_ok_and(|process| {
            let runs = WaitForSingleObject(process, 0) == WAIT_TIMEOUT;
            let _ = CloseHandle(process);
            runs
        })
    }
}

/// The volume a note names; None when it names none that can be set.
pub fn read_note(text: &str) -> Option<Level> {
    let value = |name: &str| text.lines().filter_map(|line| line.split_once('=')).find(|(key, _)| key.trim() == name).map(|(_, value)| value.trim().to_string());
    let volume = value("volume")?.parse::<f32>().ok().filter(|volume| *volume > DOWN && *volume <= 1.0)?;
    Some(Level { volume, muted: value("muted").as_deref() == Some("yes") })
}

/// What to give back later, with the app's session `found` like this and `noted` in the file. A session
/// found turned down already was left so by a game that ended badly: what it had is in the note, or lost.
pub fn to_give_back(found: Level, noted: Option<Level>) -> Level {
    if found.volume <= DOWN { noted.unwrap_or(FULL) } else { found }
}

/// What a repair has to do, with a note there or not and the app's sessions set like `levels`.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Mend {
    /// Nothing is turned down: a note has no use any more.
    Nothing,
    /// A session is still turned down: it is set back.
    Set,
    /// The app has no session now (it is closed, or silent since it started): the note waits for it.
    Wait,
}

fn mend(noted: bool, levels: &[Level]) -> Mend {
    if levels.iter().any(|level| level.volume <= DOWN) {
        Mend::Set
    } else if levels.is_empty() && noted {
        Mend::Wait
    } else {
        Mend::Nothing
    }
}

/// How a repair went.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Repair {
    /// The app's volume is its own: nothing to do.
    Fine,
    /// This many sessions were set back to this.
    Done(usize, Level),
    /// A volume is owed, and the app is closed or has no sound session yet: the note is kept.
    Later,
    /// The window still gives sound, or says it plays: it stays turned down and the note is kept.
    Plays,
}

/// Gives the app its volume back where a game that ended badly left it turned down. Needs COM on the
/// thread it is called on.
pub fn repair(note: &Path) -> Repair {
    let program = Program::of_note(note);
    let ours = program.pids(&processes());
    repair_window(note, &program, &ours, controls_of_windows().as_ref())
}

/// `repair` for the window, whose processes are `ours`: only once it is silent.
fn repair_window(note: &Path, program: &Program, ours: &[u32], manager: Option<&Manager>) -> Repair {
    let (others, level) = (ytmusic::others(ours, &processes()), std::fs::read_to_string(note).ok().as_deref().and_then(read_note).unwrap_or(FULL));
    spare(&|pid| others.contains(&pid), level);
    kept::mend_all(level.volume);
    let down = tap::levels(&|pid| ours.contains(&pid)).iter().any(|level| level.volume <= DOWN);
    if down && (program.says_it_plays(manager) || !stays_silent(&|| gives_sound(ours), SETTLE)) {
        // With it whatever sound it began meanwhile.
        tap::turn_down(&|pid| ours.contains(&pid));
        return Repair::Plays;
    }
    repair_of(note, ours)
}

/// Whether processes `ours` give sound right now, as Windows measures it: before the volume, so also while
/// they are turned down.
fn gives_sound(ours: &[u32]) -> bool {
    tap::peak(&|pid| ours.contains(&pid)) > QUIET
}

/// Whether nothing `sounds` for as long as `time`. Waits that long at most.
fn stays_silent(sounds: &dyn Fn() -> bool, time: Duration) -> bool {
    let until = Instant::now() + time;
    while !sounds() {
        if Instant::now() >= until {
            return true;
        }
        std::thread::sleep(TICK);
    }
    false
}

fn controls_of_windows() -> Option<Manager> {
    Manager::RequestAsync().and_then(|asked| asked.join()).ok()
}

/// Keeps in `known` the window's processes: those it has `now`, and those it had that still run. Closed in the
/// middle of a song it loses its window and its first process before the one that makes the sound, and what
/// is not known for the window's would be taken for the listener's own browser and turned up (`spare`).
fn remember(known: &mut Vec<u32>, now: &[u32], processes: &[(u32, u32, String)]) {
    known.retain(|pid| !now.contains(pid) && processes.iter().any(|(id, _, name)| id == pid && ytmusic::PROGRAMS.iter().any(|program| name.eq_ignore_ascii_case(program))));
    known.extend_from_slice(now);
}

/// The listener's own browser is the same program as the window (`others`: its processes): what it plays next
/// would come up as quiet as the window was turned down, because Windows keeps one volume for the program
/// (`kept`). That is put back to `level`, and so is what came up quiet already.
fn spare(others: &dyn Fn(u32) -> bool, level: Level) {
    tap::give_back(others, level);
    kept::mend(level.volume);
}

/// The job (Windows' way of tying programs together) this program runs in, as far as the guard's life
/// hangs on it. Some starters put the game in one that ends all its programs when the starter goes.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Job {
    pub inside: bool,
    /// The job's programs are ended when the job is closed.
    pub ends_with_it: bool,
    /// A program may be started outside it when that is asked for; `leaves`: it is, without asking.
    pub may_leave: bool,
    pub leaves: bool,
}

impl Job {
    pub fn told(self) -> String {
        if !self.inside {
            return "in no job".to_string();
        }
        let yes = |is: bool| if is { "yes" } else { "no" };
        format!("in a job (its programs end with it: {}; one may be started outside it: {}; they start outside it by themselves: {})", yes(self.ends_with_it), yes(self.may_leave), yes(self.leaves))
    }
}

/// The job of this program, read from Windows.
pub fn job() -> Job {
    unsafe {
        let mut inside = windows::core::BOOL(0);
        if IsProcessInJob(GetCurrentProcess(), None, &raw mut inside).is_err() || !inside.as_bool() {
            return Job::default();
        }
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        let size = size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32;
        if QueryInformationJobObject(None, JobObjectExtendedLimitInformation, (&raw mut limits).cast::<c_void>(), size, None).is_err() {
            return Job { inside: true, ..Job::default() };
        }
        let flags = limits.BasicLimitInformation.LimitFlags;
        Job { inside: true, ends_with_it: flags.contains(JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE), may_leave: flags.contains(JOB_OBJECT_LIMIT_BREAKAWAY_OK), leaves: flags.contains(JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK) }
    }
}

/// Has Windows' own shell (Explorer, which is in nobody's job) start `program` with `arguments`: the way
/// out for a program whose job lets none of its own out. The shell's desktop window is asked for its
/// scripting object, and that one starts the program, as a click on the desktop would. On a thread of
/// its own: the shell's objects want COM set up their way, and the game's threads are not ours to set.
/// `show`: how its window comes up, as Windows counts that (0 hidden, 1 as usual).
pub fn through_the_shell(program: &str, arguments: &str, show: i32) -> Result<(), String> {
    let (program, arguments) = (program.to_string(), arguments.to_string());
    let asked = std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let done = (|| -> windows::core::Result<()> {
            let all: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_LOCAL_SERVER)?;
            let mut window = 0i32;
            let desktop = all.FindWindowSW(&VARIANT::from(CSIDL_DESKTOP as i32), &VARIANT::default(), SWC_DESKTOP, &raw mut window, SWFO_NEEDDISPATCH)?;
            let browser: IShellBrowser = desktop.cast::<IServiceProvider>()?.QueryService(&SID_STopLevelBrowser)?;
            let background: IDispatch = browser.QueryActiveShellView()?.GetItemObject(SVGIO_BACKGROUND)?;
            let shell: IShellDispatch2 = background.cast::<IShellFolderViewDual>()?.Application()?.cast()?;
            shell.ShellExecute(&BSTR::from(program.as_str()), &VARIANT::from(arguments.as_str()), &VARIANT::default(), &VARIANT::from("open"), &VARIANT::from(show))
        })();
        CoUninitialize();
        done.map_err(|error| error.message())
    });
    asked.join().unwrap_or_else(|_| Err("the thread asking it ended badly".to_string()))
}

/// Starts the guard: Windows' rundll32 running `guard` out of the plugin's own file `library`, as a
/// program of its own that outlives this one. It has to be outside the game's job: a starter that ends
/// with the game takes its job's programs with it, the guard among them, before it has done its work
/// (seen with vicemods6's starter).
fn start_guard(library: &Path, note: &Path) -> std::io::Result<&'static str> {
    let line = format!("\"{}\",{GUARD_ENTRY} {} {}", library.display(), std::process::id(), note.display());
    start_outside("rundll32.exe", &line, NO_WINDOW, 0)
}

/// Starts `program` with the arguments `line` so that it outlives this one: it is asked for outside the
/// job the game is in; where the job lets no program out, Windows' shell is asked to start it (with its
/// window as `show` says); and only failing both is it started inside. Says which.
pub fn start_outside(program: &str, line: &str, flags: u32, show: i32) -> std::io::Result<&'static str> {
    let start = |flags: u32| std::process::Command::new(program).raw_arg(line).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).creation_flags(flags).spawn().map(drop);
    if start(flags | OUT_OF_JOB).is_ok() {
        return Ok("outside the game's job");
    }
    if through_the_shell(program, line, show).is_ok() {
        return Ok("by Windows' shell, since the game's job lets no program out");
    }
    start(flags).map(|()| "inside the game's job, which lets no program out: it ends when that job does")
}

/// What the guard is told: the id of the program to wait for, then the note's file (to the line's end).
pub fn guard_line(line: &str) -> Option<(u32, PathBuf)> {
    let (pid, note) = line.trim().split_once(' ')?;
    let note = note.trim();
    Some((pid.parse().ok()?, PathBuf::from(note))).filter(|_| !note.is_empty())
}

/// The guard: waits for program `pid` to end, however it ends. With the app's volume still noted as
/// owed then, an app that still plays for the radio that is gone is paused, and its volume given back.
pub fn guard(pid: u32, note: &Path) {
    // What it did is written beside the note, anew for each game: there is no other trace of it.
    let program = Program::of_note(note);
    let said = note.with_file_name(program.guard_said());
    let _ = std::fs::write(&said, "");
    let say = |text: &str| {
        use std::io::Write;
        let now = SystemTime::now().duration_since(UNIX_EPOCH).map(|since| since.as_secs() % 86_400).unwrap_or(0);
        if let Ok(mut file) = std::fs::OpenOptions::new().append(true).open(&said) {
            let _ = writeln!(file, "{:02}:{:02}:{:02} {text}", now / 3600, now / 60 % 60, now % 60);
        }
    };
    say(&format!("the guard waits for program {pid} to end; it runs {}", job().told()));
    unsafe {
        if let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) {
            let _ = WaitForSingleObject(process, INFINITE);
            let _ = CloseHandle(process);
        }
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    // No note: the program gave the volume back itself on its way out.
    if !note.is_file() {
        say("the program has ended and owes the app nothing");
        return;
    }
    say("the program has ended with the window's volume still owed");
    guard_window(pid, note, &program, &say);
}

/// The guard's work for the window, once program `pid` has ended: it is paused, and turned up again when it
/// is silent. One that takes no pause (it shows a question of its own) is waited for until it does, or is
/// closed: nothing of it is heard before that.
fn guard_window(pid: u32, note: &Path, program: &Program, say: &dyn Fn(&str)) {
    let manager = controls_of_windows();
    let (mut known, mut tries, mut asked_at, mut asked) = (Vec::new(), 0, None::<Instant>, 0u32);
    loop {
        let Ok(text) = std::fs::read_to_string(note) else {
            return say("the volume was given back by another");
        };
        if taken_over(&text, pid, &runs) {
            return say("the game was started again and looks after the window itself");
        }
        let processes = processes();
        remember(&mut known, &program.pids(&processes), &processes);
        let how = repair_window(note, program, &known, manager.as_ref());
        match how {
            Repair::Plays => {
                if asked_at.is_none_or(|at| at.elapsed() >= ASK_EVERY) {
                    (asked_at, asked) = (Some(Instant::now()), asked.saturating_add(1));
                    let took = manager.as_ref().and_then(|manager| program.session(manager)).is_some_and(|session| carry_out(&session, Command::Pause, Can::default()));
                    match asked {
                        1 => say(&format!("the window plays for the radio that is gone: asked to pause{}", if took { "" } else { " (it did not take that)" })),
                        2 => say("it plays on: it stays silent until it stops or is closed"),
                        _ => {}
                    }
                }
                std::thread::sleep(QUIET_EVERY);
            }
            Repair::Later if tries + 1 < GUARD_TRIES => {
                tries += 1;
                std::thread::sleep(OWED_EVERY);
            }
            Repair::Later => {
                // What Windows keeps for the browser was put right in each of those tries.
                let _ = std::fs::remove_file(note);
                return say("the window is closed: the browser comes up at its own volume");
            }
            Repair::Fine | Repair::Done(..) => return say(&format!("giving the volume back: {how:?}")),
        }
    }
}

/// What Windows' rundll32 calls for `rundll32 <the plugin's file>,ytm_volume_guard <pid> <note>`.
#[unsafe(no_mangle)]
pub extern "system" fn ytm_volume_guardW(_window: *mut c_void, _instance: *mut c_void, line: *const u16, _show: i32) {
    if !line.is_null() {
        let length = (0..).take_while(|at| unsafe { *line.add(*at) } != 0).count();
        let line = String::from_utf16_lossy(unsafe { std::slice::from_raw_parts(line, length) });
        if let Some((pid, note)) = guard_line(&line) {
            guard(pid, &note);
        }
    }
    std::process::exit(0);
}

/// `repair` for a thread that has not started COM: for when nothing else looks after the window.
pub fn repair_alone(note: &Path) -> Repair {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    repair(note)
}

pub fn levels_of(program: &Program) -> Vec<Level> {
    let pids = program.pids(&processes());
    tap::levels(&|pid| pids.contains(&pid))
}

fn repair_of(note: &Path, pids: &[u32]) -> Repair {
    let noted = std::fs::read_to_string(note).ok();
    let ours = |pid: u32| pids.contains(&pid);
    match mend(noted.is_some(), &tap::levels(&ours)) {
        Mend::Wait => Repair::Later,
        Mend::Nothing => {
            let _ = std::fs::remove_file(note);
            Repair::Fine
        }
        Mend::Set => {
            let level = noted.as_deref().and_then(read_note).unwrap_or(FULL);
            let set = tap::give_back(&ours, level);
            let _ = std::fs::remove_file(note);
            Repair::Done(set, level)
        }
    }
}

/// What is known when the next thing to do is chosen.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
struct Seen {
    /// The station takes its sound from the app, and the app runs.
    wanted: bool,
    /// The game asks for the station's sound; `own`: for the listener's own radio.
    listening: bool,
    own: bool,
    playing: bool,
    /// The app is turned down on the speakers, or has no sound session yet.
    down: bool,
    /// The listener paused it themselves.
    held_by_listener: bool,
    /// It is not let go while it plays, however long it takes to stop: the window.
    waited_for: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Act {
    /// Keep the app silent on the speakers and take its sound.
    TurnDown,
    Play,
    Pause,
    /// The app's volume is the listener's again.
    GiveBack,
}

/// Decides when the app is taken hold of, started, paused and let go.
#[derive(Debug, Default)]
struct Mind {
    /// The app is ours for now: turned down, its sound going to the radio.
    holding: bool,
    /// It does not play because of us, or has not played since we took hold: it is started.
    paused_by_us: bool,
    left_at: Option<Instant>,
    stopped_at: Option<Instant>,
    played_at: Option<Instant>,
    paused_at: Option<Instant>,
}

impl Mind {
    fn decide(&mut self, seen: Seen, at: Instant) -> Vec<Act> {
        let due = |asked: Option<Instant>| asked.is_none_or(|asked| at.duration_since(asked) >= ASK_EVERY);
        // Another radio than the listener's own plays what the app plays, but does not take hold of it.
        if seen.wanted && seen.listening && (self.holding || seen.own) {
            if !self.holding {
                (self.holding, self.paused_by_us) = (true, true);
            }
            (self.left_at, self.stopped_at) = (None, None);
            let mut acts = vec![Act::TurnDown];
            if seen.playing {
                self.paused_by_us = false;
            } else if seen.down && seen.own && self.paused_by_us && !seen.held_by_listener && due(self.played_at) {
                // Only once it is silent on the speakers: nothing of it is to be heard there.
                self.played_at = Some(at);
                acts.push(Act::Play);
            }
            return acts;
        }
        if !self.holding {
            return Vec::new();
        }
        let left = *self.left_at.get_or_insert(at);
        let gone = at.duration_since(left);
        // A moment's grace: the game's radio stops asking for an instant now and then.
        if seen.wanted && gone < LEFT_AFTER {
            return vec![Act::TurnDown];
        }
        if seen.playing && (seen.waited_for || gone < LEFT_AFTER + GIVE_UP) {
            self.stopped_at = None;
            let mut acts = vec![Act::TurnDown];
            if due(self.paused_at) {
                (self.paused_at, self.paused_by_us) = (Some(at), true);
                acts.push(Act::Pause);
            }
            return acts;
        }
        let stopped = *self.stopped_at.get_or_insert(at);
        if at.duration_since(stopped) < SETTLE {
            return vec![Act::TurnDown];
        }
        *self = Mind::default();
        vec![Act::GiveBack]
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Command {
    Play,
    Pause,
    Skip(bool),
    SeekTo(f64),
    Shuffle(bool),
}

/// Whether the listener's `command` goes on to the app. While the app is not held (nobody hears the
/// station: the car's radio is switched off on it, say) nothing that starts it does: it would play on
/// the speakers, loud, and not in the car.
fn passed_on(command: Command, holding: bool) -> bool {
    holding || !matches!(command, Command::Play | Command::Skip(_))
}

#[derive(Default)]
struct Inner {
    sound: Held,
    /// The station takes its sound from the app: the own player is not set up.
    wanted: bool,
    /// The app runs on this PC.
    open: bool,
    media: Option<Media>,
    /// The cover of what plays: a name that changes with it, and the picture's file as the app gave it.
    cover: Option<(String, Arc<Vec<u8>>)>,
    cover_taken: bool,
    commands: Vec<Command>,
    /// The listener paused it themselves: it stays paused when they come back.
    held_by_listener: bool,
    held_at: Option<Instant>,
    /// The station's own volume on top of the app's sound, 0 to 100.
    volume: u32,
    /// The app is ours for now, and what the capture brings is its sound at the right level.
    /// When something was last asked of the unseen browser; None for a program that is not steered by us.
    stirred: Option<Instant>,
    holding: bool,
    taking: bool,
}

pub struct Desktop {
    /// What it looks after: the Spotify app or the YouTube Music window.
    program: Program,
    inner: Mutex<Inner>,
    /// The app's first process while its sound is to be taken; 0 otherwise.
    tapped: AtomicU32,
    /// The session volume the app is at, as f32 bits: one over it brings the capture back to full level.
    session: AtomicU32,
    /// The loudest the capture brought since that was last read, as f32 bits.
    brought: AtomicU32,
    /// Where the app's own volume is noted while it is turned down.
    note: PathBuf,
    /// The plugin's own file, which Windows runs as the guard; and whether that was done.
    guard: OnceLock<PathBuf>,
    guard_started: AtomicBool,
    log: fn(&str),
}

/// What the thread that looks after the app keeps between its rounds.
#[derive(Default)]
struct Watch {
    manager: Option<Manager>,
    asked_manager_at: Option<Instant>,
    root: u32,
    pids: Vec<u32>,
    /// The window's processes, those that outlive it for a moment among them: see `remember`.
    known: Vec<u32>,
    /// The listener's own browsers' processes.
    others: Vec<u32>,
    /// Every process of the PC when they were last listed, in order, and when that was.
    listed: Vec<u32>,
    listed_at: Option<Instant>,
    /// Processes that had a sound session and were not in the list: gone, with their session still there.
    gone: Vec<u32>,
    /// Whether the window gave sound, and when that was looked at.
    heard: Option<(Instant, bool)>,
    /// When the window was asked to pause without being held, and the leaving it was last asked for.
    hushed_at: Option<Instant>,
    asked_for: Option<Instant>,
    /// That it plays on all the same was said.
    plays_on_told: bool,
    looked_at: Option<Instant>,
    read_at: Option<Instant>,
    quieted_at: Option<Instant>,
    /// The app's sessions are turned down, and since when.
    down: bool,
    down_since: Option<Instant>,
    /// The volume to give back to the app: what the note says.
    owed: Option<Level>,
    owed_at: Option<Instant>,
    /// Tries to give it back that found the app closed.
    owed_tries: u32,
    /// The window was turned down from this level, and when that was last so: see `spare`.
    spared: Option<(Level, Instant)>,
    /// The app was asked to play: until then a sound session it makes is watched for closely.
    catch_until: Option<Instant>,
    mind: Mind,
    /// What was last seen playing, and when its cover is read once more.
    track: (String, String, String),
    cover_at: Option<Instant>,
    cover_told: bool,
    flow_at: Option<Instant>,
    calm: u32,
    /// What was last said of the game's asking: the app is the source, the game asked, for the own radio.
    asked: Option<(bool, bool, bool)>,
}

impl Watch {
    /// Sound sessions of these processes were met that are not in the list of the PC's processes: it is read
    /// again at once.
    fn meet(&mut self, strange: Vec<u32>) {
        if !strange.is_empty() {
            self.gone.extend(strange);
            (self.looked_at, self.listed_at) = (None, None);
        }
    }

    /// Takes the ids of `processes` for the list. What had a session and is not among them is gone, and not
    /// asked after again.
    fn list(&mut self, processes: &[(u32, u32, String)]) {
        (self.listed, self.listed_at) = (processes.iter().map(|(pid, ..)| *pid).collect(), Some(Instant::now()));
        self.listed.sort_unstable();
        self.gone.retain(|pid| self.listed.binary_search(pid).is_err());
        self.gone.sort_unstable();
        self.gone.dedup();
        self.gone.drain(..self.gone.len().saturating_sub(GONE_MOST));
        self.listed.extend_from_slice(&self.gone);
        self.listed.sort_unstable();
    }
}

/// Says yes to the processes `ours`, and notes in `strange` those it is asked about that are not `listed`.
fn asked_about<'a>(ours: &'a [u32], listed: &'a [u32], strange: &'a RefCell<Vec<u32>>) -> impl Fn(u32) -> bool + 'a {
    move |pid| {
        if listed.binary_search(&pid).is_err() {
            strange.borrow_mut().push(pid);
        }
        ours.contains(&pid)
    }
}

/// The line that says whether the game asks the station for sound at all.
fn asked_told(wanted: bool, calls: (u32, u32)) -> String {
    format!(
        "Spotify: sound: the app is {}; in the last minute the game asked the station for sound {} times, {} of them for the listener's own radio",
        if wanted { "the station's source" } else { "not the station's source" },
        calls.0,
        calls.1
    )
}

impl Desktop {
    /// `note` is the file the app's volume is noted in while it is turned down (its name says which program
    /// it is: `Program::of_note`); `volume` the station's own, 0 to 100.
    pub fn new(note: PathBuf, volume: u32, log: fn(&str)) -> Desktop {
        let inner = Inner { volume: volume.min(100), ..Inner::default() };
        Desktop { program: Program::of_note(&note), inner: Mutex::new(inner), tapped: AtomicU32::new(0), session: AtomicU32::new(1.0f32.to_bits()), brought: AtomicU32::new(0), note, guard: OnceLock::new(), guard_started: AtomicBool::new(false), log }
    }

    fn say(&self, line: &str) {
        (self.log)(&self.program.told(line));
    }

    pub fn program(&self) -> &Program {
        &self.program
    }

    fn is_window(&self) -> bool {
        true
    }

    /// Names the plugin's own file `library`: when the app is first turned down, Windows is asked to run
    /// the guard in it, which gives the app its volume back should this program end without doing so.
    pub fn guarded_by(&self, library: PathBuf) {
        let _ = self.guard.set(library);
    }

    /// The game wants `out.len() / 2` frames now. Never waits: what is not ready is silence.
    pub fn fill(&self, out: &mut [i16], own: bool) {
        self.inner().sound.fill(out, own);
    }

    /// Whether the station takes its sound from the app. While it does not, the app is left alone.
    pub fn want(&self, wanted: bool) {
        self.inner().wanted = wanted;
    }

    pub fn app(&self) -> App {
        self.program.stands(self.inner().open)
    }

    /// The app is turned down just now and its sound goes to the radio.
    pub fn holding(&self) -> bool {
        self.inner().holding
    }

    /// Something was asked of the unseen browser: it is looked at closely again for a while.
    pub fn stir(&self) {
        self.inner().stirred = Some(Instant::now());
    }

    /// The unseen browser plays along, and its sound is ours.
    pub fn calm(&self) -> bool {
        let inner = self.inner();
        inner.holding && inner.taking && inner.sound.listening() && inner.stirred.is_some_and(|at| at.elapsed() >= CALM_AFTER)
    }

    /// Where the sound is lost, for the log: what the program gives to Windows, how it is set there, what the
    /// capture brought lately (before it is made up for), and what is held for the game. With it whether the program
    /// itself is silent: a game muted in Windows' mixer mutes the capture too, and then nothing is wrong with it.
    pub fn told_sound(&self, pid: u32) -> (bool, String) {
        let processes = processes();
        let ours = ytmusic::tree(pid, &processes);
        let given = tap::sounding(&|pid| ours.contains(&pid));
        let levels = tap::levels(&|pid| ours.contains(&pid));
        let brought = f32::from_bits(self.brought.swap(0, Ordering::Relaxed));
        let inner = self.inner();
        (given.peak < 0.0005, format!("the player gives {:.4} (runs: {}), its sessions stand at {levels:?}, the capture of {} brought {brought:.7} to be made {:.0} times louder, taken: {}, held: {} samples", given.peak, given.running, self.tapped.load(Ordering::Relaxed), self.to_full(), inner.taking, inner.sound.len()))
    }

    /// See `Held::hearing`.
    pub fn hearing(&self) -> (bool, bool) {
        self.inner().sound.hearing()
    }

    pub fn now(&self) -> Now {
        let inner = self.inner();
        let app = self.program.stands(inner.open);
        let heard = inner.sound.listening();
        let Some(media) = inner.media.as_ref().filter(|media| inner.open && !media.title.is_empty()) else {
            return Now { paused: true, volume: inner.volume, heard, app, ..Now::default() };
        };
        let behind = if inner.taking { CAPTURE_BEHIND_MS + (inner.sound.len() / CHANNELS) as f64 * 1000.0 / RATE as f64 } else { 0.0 };
        let album = "";
        Now {
            uri: format!("app:{} / {} / {album}", media.title, media.artist),
            title: media.title.clone(),
            by: media.artist.clone(),
            episode: false,
            seconds: (media.place(unix_ms()) - behind).max(0.0) / 1000.0,
            length: media.length_ms / 1000.0,
            paused: !media.playing,
            shuffle: media.shuffle,
            volume: inner.volume,
            cover: inner.cover.as_ref().map(|(name, _)| name.clone()).unwrap_or_default(),
            heard,
            ready: true,
            album: media.album.clone(),
            app,
        }
    }

    /// The cover of what plays, once after it changed: its name (what `now` gives as the cover) and its file.
    pub fn take_cover(&self) -> Option<(String, Arc<Vec<u8>>)> {
        let mut inner = self.inner();
        if std::mem::replace(&mut inner.cover_taken, true) { None } else { inner.cover.clone() }
    }

    /// Pauses or carries on. Gives whether it is paused now.
    pub fn toggle_pause(&self) -> bool {
        let mut inner = self.inner();
        let pause = inner.media.as_ref().is_some_and(|media| media.playing);
        if !passed_on(if pause { Command::Pause } else { Command::Play }, inner.holding) {
            return true;
        }
        (inner.held_by_listener, inner.held_at) = (pause, Some(Instant::now()));
        // Shown at once; the app says where it really stands a moment later.
        if let Some(media) = &mut inner.media {
            media.set_playing(!pause, unix_ms());
        }
        inner.commands.push(if pause { Command::Pause } else { Command::Play });
        pause
    }

    pub fn skip(&self, forward: bool) {
        let mut inner = self.inner();
        if passed_on(Command::Skip(forward), inner.holding) {
            inner.commands.push(Command::Skip(forward));
        }
    }

    /// False when the app does not let what plays be moved in.
    pub fn seek_by(&self, seconds: f64) -> bool {
        let now = self.now();
        let mut inner = self.inner();
        let Some(media) = inner.media.as_mut().filter(|media| media.can.seek) else {
            return false;
        };
        let most = if now.length > 1.0 { now.length - 1.0 } else { f64::MAX };
        let to = ((now.seconds + seconds).clamp(0.0, most) * 1000.0).floor();
        (media.position_ms, media.stamp_ms) = (to, unix_ms());
        inner.sound.clear();
        inner.commands.push(Command::SeekTo(to));
        true
    }

    /// One step louder or quieter. The app's own volume cannot be set from outside it, so this is the
    /// station's own, on top of the app's sound. Gives the volume, 0 to 100.
    pub fn step_volume(&self, up: bool) -> u32 {
        let mut inner = self.inner();
        inner.volume = (i64::from(inner.volume) + if up { VOLUME_STEP } else { -VOLUME_STEP }).clamp(0, 100) as u32;
        inner.volume
    }

    /// Gives whether shuffle is on now; None when the app does not let it be set.
    pub fn toggle_shuffle(&self) -> Option<bool> {
        let mut inner = self.inner();
        let media = inner.media.as_mut().filter(|media| media.can.shuffle)?;
        media.shuffle = !media.shuffle;
        let on = media.shuffle;
        inner.commands.push(Command::Shuffle(on));
        Some(on)
    }

    /// How the sound flowed to the game since this was last asked.
    pub fn take_flow(&self) -> Flow {
        self.inner().sound.take_flow()
    }

    /// Looks after the app until `stop`: finds it, reads what it plays, starts and pauses it as someone
    /// listens or not, and keeps its volume down only while its sound goes to the radio. On a thread of
    /// its own; the app's volume is given back on the way out.
    pub fn run(&self, stop: &AtomicBool) {
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        }
        let mut watch = Watch { owed: std::fs::read_to_string(&self.note).ok().map(|text| read_note(&text).unwrap_or(FULL)), ..Watch::default() };
        if watch.owed.is_some() {
            self.say("Spotify: the Spotify app was left turned down the last time: its volume is given back");
        }
        if let (Some(level), true) = (watch.owed, self.is_window()) {
            // It is ours to give back now: a guard that still waits for the window sees that and goes.
            let _ = std::fs::write(&self.note, write_note(level));
        }
        while !stop.load(Ordering::SeqCst) {
            self.round(&mut watch);
            if watch.mind.holding && watch.down_since.is_none() && watch.catch_until.is_some_and(|until| Instant::now() < until) {
                self.catch(&mut watch);
            } else {
                std::thread::sleep(if self.calm() { CALM_TICK } else { TICK });
            }
        }
        self.leave(&mut watch);
    }

    /// Takes what the app plays and holds it for the game, until `stop`. On a thread of its own.
    pub fn capture(&self, stop: &AtomicBool) {
        if wasapi::initialize_mta().ok().is_err() {
            return self.say("Spotify: no COM on the capture thread, no sound");
        }
        let mut kept = std::fs::read_to_string(self.slider_file()).ok().and_then(|text| read_slider(&text));
        let mut evener = Evener::new(kept);
        let mut out: Vec<i16> = Vec::new();
        while !stop.load(Ordering::SeqCst) {
            let pid = self.tapped.load(Ordering::SeqCst);
            if pid != 0 {
                let keep = || !stop.load(Ordering::SeqCst) && self.tapped.load(Ordering::SeqCst) == pid;
                let taken = tap::capture(pid, &|line| self.say(line), &keep, &|| self.to_full(), &mut |samples| {
                    let most = samples.iter().fold(0.0f32, |most, sample| most.max(sample.abs())) / self.to_full();
                    if most > f32::from_bits(self.brought.load(Ordering::Relaxed)) {
                        self.brought.store(most.to_bits(), Ordering::Relaxed);
                    }
                    // Until it is safe to take it is at a level that is not known: neither heard nor gone by.
                    let taking = self.inner().taking;
                    // The page's own volume is ours: there is no slider of the listener's to make up for.
                    if taking && !self.is_window() {
                        evener.even(samples);
                    }
                    let mut inner = self.inner();
                    if taking && inner.taking {
                        // The station's own volume comes after the evening, which would undo it.
                        tap::whole(samples, inner.volume as f32 / 100.0, &mut out);
                        inner.sound.take(&out);
                    } else {
                        inner.sound.clear();
                    }
                    drop(inner);
                    self.keep_slider(evener.found(), &mut kept);
                });
                if let Err(error) = taken {
                    self.say(&format!("Spotify: the capture stopped: {error}"));
                    std::thread::sleep(Duration::from_millis(500));
                }
            }
            std::thread::sleep(TICK);
        }
    }

    /// What the capture is multiplied with to be at the level the app gave it to Windows.
    fn to_full(&self) -> f32 {
        1.0 / f32::from_bits(self.session.load(Ordering::Relaxed)).max(QUIET / 10.0)
    }

    fn slider_file(&self) -> PathBuf {
        self.note.with_file_name("ytmusic-slider.txt")
    }

    /// Writes down how far the app's own slider is down when that is another than the one `kept`, so that the
    /// next game starts with it.
    fn keep_slider(&self, found: Option<f32>, kept: &mut Option<f32>) {
        let Some(found) = found.filter(|found| kept.is_none_or(|kept| (kept - found).abs() >= SLIDER_STEP)) else {
            return;
        };
        if found >= SLIDER_TOLD || kept.is_some_and(|kept| kept >= SLIDER_TOLD) {
            self.say(&format!("Spotify: the Spotify app plays {found:.0} dB quieter than songs usually are (its own volume slider?): made up for on the radio"));
        }
        *kept = Some(found);
        let _ = std::fs::write(self.slider_file(), write_slider(found));
    }

    /// One round of looking after the app.
    fn round(&self, watch: &mut Watch) {
        if watch.looked_at.is_none_or(|at| at.elapsed() >= if self.calm() { CALM_LOOK } else { LOOK_EVERY }) {
            watch.looked_at = Some(Instant::now());
            self.look(watch);
        }
        let (commands, wanted) = {
            let mut inner = self.inner();
            (std::mem::take(&mut inner.commands), inner.wanted)
        };
        // What the app plays is read often only while the station takes its sound from it.
        let calm = self.calm();
        let read_due = watch.read_at.is_none_or(|at| at.elapsed() >= if calm { CALM_EVERY } else if wanted || watch.mind.holding { READ_EVERY } else { READ_IDLE_EVERY });
        let session = if watch.root != 0 && (!commands.is_empty() || read_due) { self.controls(watch) } else { None };
        if let Some(session) = &session {
            let can = self.inner().media.as_ref().map(|media| media.can).unwrap_or_default();
            for command in commands {
                // Let go of since it was asked for: see `passed_on`.
                if !passed_on(command, watch.mind.holding) {
                    continue;
                }
                if command == Command::Play {
                    watch.catch_until = Some(Instant::now() + ASK_EVERY);
                }
                if !carry_out(session, command, can) {
                    self.say(&format!("Spotify: the Spotify app did not take {command:?}"));
                }
            }
            watch.read_at = Some(Instant::now());
            self.read(watch, session);
        } else if read_due {
            watch.read_at = Some(Instant::now());
            self.inner().media = None;
        }
        let mut seen = {
            let mut inner = self.inner();
            let playing = inner.media.as_ref().is_some_and(|media| media.playing);
            // Started again from the app itself: a pause of theirs in the game is over.
            if playing && inner.held_at.is_some_and(|at| at.elapsed() >= ASK_EVERY) {
                inner.held_by_listener = false;
            }
            Seen { wanted: inner.wanted && watch.root != 0, listening: inner.sound.listening(), own: inner.sound.own(), playing, down: watch.down, held_by_listener: inner.held_by_listener, waited_for: self.is_window() }
        };
        if seen.waited_for && watch.mind.holding && !seen.playing && !(seen.wanted && seen.listening) {
            seen.playing = self.still_heard(watch);
        }
        for act in watch.mind.decide(seen, Instant::now()) {
            match act {
                Act::TurnDown => self.turn_down(watch),
                Act::Play | Act::Pause => {
                    let session = session.clone().or_else(|| watch.manager.as_ref().and_then(|manager| self.program.session(manager)));
                    if session.is_none() {
                        continue;
                    }
                    watch.catch_until = (act == Act::Play).then(|| Instant::now() + ASK_EVERY);
                    let asked = session.as_ref().is_some_and(|session| carry_out(session, if act == Act::Play { Command::Play } else { Command::Pause }, Can::default()));
                    watch.read_at = None;
                    if act == Act::Pause && self.is_window() && std::mem::replace(&mut watch.asked_for, watch.mind.left_at) == watch.mind.left_at {
                        self.say_it_plays_on(watch);
                        continue;
                    }
                    if let (Act::Pause, true, Some(session), Some(left)) = (act, asked, &session, watch.mind.left_at) {
                        self.back_to_where_heard(session, left);
                    }
                    self.say(&format!("Spotify: the Spotify app is {}{}", if act == Act::Play { "started: the station is listened to" } else { "paused: nobody listens to the station" }, if asked { "" } else { " (it did not take that)" }));
                }
                Act::GiveBack => self.give_back(watch),
            }
        }
        self.inner().holding = watch.mind.holding;
        if !watch.mind.holding && watch.owed.is_some() && watch.owed_at.is_none_or(|at| at.elapsed() >= OWED_EVERY) {
            self.settle(watch);
        }
        self.tell_flow(watch);
    }

    /// Whether the window still gives sound, looked at now and then.
    fn still_heard(&self, watch: &mut Watch) -> bool {
        match watch.heard {
            Some((at, heard)) if at.elapsed() < HEAR_EVERY => heard,
            _ => {
                let heard = gives_sound(&watch.known);
                watch.heard = Some((Instant::now(), heard));
                heard
            }
        }
    }

    fn say_it_plays_on(&self, watch: &mut Watch) {
        if !std::mem::replace(&mut watch.plays_on_told, true) {
            self.say("Spotify: the Spotify app plays on although it was asked to pause (it may show a question of its own): it stays silent on the speakers until it stops or is closed");
        }
    }

    /// The app played on for a moment after the listener stopped hearing it, at `left`: it is put back to
    /// there, so that nothing is missed when they come back.
    fn back_to_where_heard(&self, session: &Session, left: Instant) {
        let media = self.inner().media.clone();
        if let Some(media) = media.filter(|media| media.can.seek) {
            let heard_until = (media.place(unix_ms()) - left.elapsed().as_secs_f64() * 1000.0 - CAPTURE_BEHIND_MS).max(0.0);
            carry_out(session, Command::SeekTo(heard_until.floor()), media.can);
        }
    }

    /// Finds the app's processes, or notes that it is closed.
    fn look(&self, watch: &mut Watch) {
        // A closed window is seen to open without the list; what outlives it for a moment is not.
        let open = watch.root != 0 || self.is_window() && watch.known.is_empty();
        if list_due(watch.listed_at.map(|at| at.elapsed()), open, self.program.moved(watch.root), self.inner().wanted) {
            self.list(watch);
        }
        if self.is_window() {
            if let Some(level) = watch.owed {
                watch.spared = Some((level, Instant::now()));
            }
            watch.spared = watch.spared.filter(|(_, at)| at.elapsed() < SPARE_FOR);
            if let Some((level, _)) = watch.spared {
                let strange = RefCell::default();
                spare(&asked_about(&watch.others, &watch.listed, &strange), level);
                watch.meet(strange.into_inner());
            }
        }
    }

    /// Reads which processes run on the PC, and which of them are the app's.
    fn list(&self, watch: &mut Watch) {
        let processes = processes();
        watch.list(&processes);
        let (root, pids) = self.program.find(&processes).unwrap_or_default();
        if root != watch.root {
            self.say(&if root == 0 { "Spotify: the Spotify app is not running on this PC".to_string() } else { format!("Spotify: the Spotify app runs on this PC ({} processes, the first is {root})", pids.len()) });
            if watch.mind.holding {
                // It went while it was ours: what it is owed stays noted until it is back.
                watch.mind = Mind::default();
                self.release(watch);
            }
        }
        (watch.root, watch.pids) = (root, pids);
        if self.is_window() {
            remember(&mut watch.known, &self.program.pids(&processes), &processes);
            watch.others = ytmusic::others(&watch.known, &processes);
        }
        let mut inner = self.inner();
        inner.open = root != 0;
        if root == 0 {
            (inner.media, inner.cover) = (None, None);
        }
    }

    /// The app's part of Windows' media controls, when it has one.
    fn controls(&self, watch: &mut Watch) -> Option<Session> {
        if watch.manager.is_none() && watch.asked_manager_at.is_none_or(|at| at.elapsed() >= CONTROLS_EVERY) {
            watch.asked_manager_at = Some(Instant::now());
            watch.manager = Manager::RequestAsync().and_then(|asked| asked.join()).ok();
            if watch.manager.is_none() {
                self.say("Spotify: Windows' media controls cannot be had: what the Spotify app plays is not known");
            }
        }
        watch.manager.as_ref().and_then(|manager| self.program.session(manager))
    }

    /// Reads what the app plays and, when that changed, its cover.
    fn read(&self, watch: &mut Watch, session: &Session) {
        let media = read(session);
        let track = media.as_ref().map(|media| (media.title.clone(), media.artist.clone(), media.album.clone())).unwrap_or_default();
        if track != watch.track {
            if !track.0.is_empty() {
                self.say(&format!("Spotify: {} - {}", track.1, track.0));
            }
            watch.track = track;
            watch.cover_at = Some(Instant::now() + COVER_AGAIN);
            watch.cover_told = false;
            self.read_cover(session, true);
        } else if watch.cover_at.is_some_and(|at| Instant::now() >= at) {
            let failed = self.read_cover(session, false);
            // Still none: the app is asked again in a while, and why is written to the log once.
            watch.cover_at = self.inner().cover.is_none().then(|| Instant::now() + COVER_AGAIN);
            if let (Some(why), Some(_), false) = (failed, watch.cover_at, watch.cover_told) {
                watch.cover_told = true;
                self.say(&format!("Spotify: the Spotify app gives no cover for this one yet ({why})"));
            }
        }
        let mut inner = self.inner();
        // What the listener just asked for is not overwritten by what the app said before it took that.
        let asked_lately = inner.held_at.is_some_and(|at| at.elapsed() < Duration::from_millis(600));
        match (media, &mut inner.media) {
            (Some(new), Some(old)) if asked_lately => *old = Media { playing: old.playing, position_ms: old.position_ms, stamp_ms: old.stamp_ms, ..new },
            (new, old) => *old = new,
        }
    }

    /// `new_song`: the picture of the song before is let go of even when this one has none yet. Gives
    /// why there is none, when there is none.
    fn read_cover(&self, session: &Session, new_song: bool) -> Option<String> {
        // The covers of what the unseen browser plays are known from its lists.
        if self.inner().stirred.is_some() {
            return None;
        }
        let read = thumbnail(session);
        let failed = read.as_ref().err().cloned();
        let cover = read.ok().map(|bytes| (format!("{COVER}{:016x}", fnv(&bytes)), Arc::new(bytes)));
        let mut inner = self.inner();
        let same = cover.as_ref().map(|(name, _)| name) == inner.cover.as_ref().map(|(name, _)| name);
        if !same && (cover.is_some() || new_song) {
            (inner.cover, inner.cover_taken) = (cover, false);
        }
        failed
    }

    /// Notes the app's volume, then turns it down, and lets the capture run once that has taken.
    fn turn_down(&self, watch: &mut Watch) {
        if watch.down_since.is_some() && watch.quieted_at.is_some_and(|at| at.elapsed() < if self.calm() { CALM_EVERY } else { QUIET_EVERY }) {
            return self.take_when_safe(watch);
        }
        watch.quieted_at = Some(Instant::now());
        let (pids, listed, strange) = (watch.pids.clone(), watch.listed.clone(), RefCell::default());
        let ours = asked_about(&pids, &listed, &strange);
        if watch.owed.is_none() {
            // The loudest of its sessions is what the listener hears it at.
            let Some(found) = tap::levels(&ours).into_iter().max_by(|one, other| one.volume.total_cmp(&other.volume)) else {
                // No sound session: it has not played for a while. It is caught as it starts.
                (watch.down, watch.down_since) = (true, None);
                return watch.meet(strange.take());
            };
            self.owe(watch, found);
        }
        self.start_the_guard();
        let down = tap::turn_down(&ours);
        if let (Some(_), Some(level)) = (down.filter(|down| down.was.volume > DOWN), watch.owed) {
            kept::mend_all(level.volume);
        }
        watch.meet(strange.take());
        self.turned_down(watch, down);
    }

    /// Notes what the app is to be given back, in the file first: a game that ends badly leaves it there.
    fn owe(&self, watch: &mut Watch, found: Level) {
        let level = to_give_back(found, None);
        if std::fs::write(&self.note, write_note(level)).is_err() {
            self.say(&format!("Spotify: the Spotify app's volume could not be noted in {}", self.note.display()));
        }
        watch.owed = Some(level);
        self.say(&format!("Spotify: the Spotify app is turned down on the speakers (it was at {:.0}%): its sound goes to the radio", level.volume * 100.0));
        self.start_the_guard();
    }

    /// Once in the life of this program, when the app is first turned down.
    fn start_the_guard(&self) {
        if let Some(library) = self.guard.get()
            && !self.guard_started.swap(true, Ordering::SeqCst)
        {
            match start_guard(library, &self.note) {
                Ok(how) => self.say(&format!("Spotify: the guard of the Spotify app's volume is started, {how}; the game runs {}", job().told())),
                Err(error) => self.say(&format!("Spotify: the guard of the Spotify app's volume did not start ({error}): a game that ends badly is mended at its next start")),
            }
        }
    }

    fn turned_down(&self, watch: &mut Watch, down: Option<tap::Down>) {
        match down {
            Some(down) => {
                self.session.store(down.now.to_bits(), Ordering::Relaxed);
                watch.down = down.now <= DOWN;
                watch.down_since = if watch.down { watch.down_since.or(Some(Instant::now())) } else { None };
            }
            None => (watch.down, watch.down_since) = (true, None),
        }
        self.take_when_safe(watch);
    }

    /// The app was asked to play and has no sound session: Windows makes one as the sound starts, at the
    /// volume the app last had. For one round it is watched for closely, so that it is turned down within
    /// a millisecond or two of appearing; here the volume is noted just after, not before.
    fn catch(&self, watch: &mut Watch) {
        let (pids, listed, strange) = (watch.pids.clone(), watch.listed.clone(), RefCell::default());
        let ours = asked_about(&pids, &listed, &strange);
        let until = Instant::now() + TICK;
        while Instant::now() < until && strange.borrow().is_empty() {
            if let Some(down) = tap::turn_down(&ours) {
                if watch.owed.is_none() {
                    self.owe(watch, down.was);
                }
                watch.quieted_at = Some(Instant::now());
                return self.turned_down(watch, Some(down));
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        watch.meet(strange.take());
    }

    /// The capture is given the app once it is turned down, and its sound is kept a moment after that.
    fn take_when_safe(&self, watch: &Watch) {
        self.tapped.store(if watch.down_since.is_some() { watch.root } else { 0 }, Ordering::SeqCst);
        self.inner().taking = watch.down_since.is_some_and(|since| since.elapsed() >= SAFE_AFTER);
    }

    /// The capture stops before the app's volume is touched: nothing loud is ever taken for quiet.
    fn release(&self, watch: &mut Watch) {
        self.tapped.store(0, Ordering::SeqCst);
        let mut inner = self.inner();
        (inner.taking, inner.holding) = (false, false);
        inner.sound.clear();
        drop(inner);
        (watch.down, watch.down_since, watch.quieted_at) = (false, None, None);
    }

    fn give_back(&self, watch: &mut Watch) {
        self.release(watch);
        self.settle(watch);
    }

    /// Gives the app the volume it is owed, when it has a session to give it to.
    fn settle(&self, watch: &mut Watch) {
        watch.owed_at = Some(Instant::now());
        let how = if self.is_window() { repair_window(&self.note, &self.program, &watch.known, watch.manager.as_ref()) } else { repair_of(&self.note, &watch.pids) };
        if how != Repair::Plays {
            (watch.hushed_at, watch.plays_on_told) = (None, false);
        }
        match how {
            Repair::Plays => {
                // Let go of before it was silent (its window went, the game ends): asked to pause now and then.
                if watch.hushed_at.is_some() {
                    self.say_it_plays_on(watch);
                }
                if watch.hushed_at.is_none_or(|at| at.elapsed() >= ASK_EVERY) {
                    watch.hushed_at = Some(Instant::now());
                    if let Some(session) = watch.manager.as_ref().and_then(|manager| self.program.session(manager)) {
                        carry_out(&session, Command::Pause, Can::default());
                    }
                }
            }
            Repair::Later if self.is_window() && watch.owed_tries >= CLOSED_TRIES => {
                let _ = std::fs::remove_file(&self.note);
                (watch.owed, watch.owed_tries) = (None, 0);
                self.say("Spotify: the Spotify app is closed: nothing is owed to it any more");
            }
            Repair::Later => watch.owed_tries += 1,
            Repair::Fine => (watch.owed, watch.owed_tries) = (None, 0),
            Repair::Done(_, level) => {
                (watch.owed, watch.owed_tries) = (None, 0);
                self.say(&format!("Spotify: the Spotify app has its volume back ({:.0}%)", level.volume * 100.0));
            }
        }
    }

    fn tell_flow(&self, watch: &mut Watch) {
        if watch.flow_at.get_or_insert_with(Instant::now).elapsed() < FLOW_EVERY {
            return;
        }
        watch.flow_at = Some(Instant::now());
        // Said whenever it changes: a station that is tuned in and silent is told apart here (the game
        // does not ask for its sound, or it asks and the app does not play).
        let (wanted, calls) = {
            let mut inner = self.inner();
            (inner.wanted, inner.sound.take_calls())
        };
        let asked = (wanted, calls.0 > 0, calls.1 > 0);
        if watch.asked != Some(asked) {
            watch.asked = Some(asked);
            self.say(&asked_told(wanted, calls));
        }
        let flow = self.take_flow();
        if flow.asked > 0 {
            watch.calm += 1;
            if flow.dry > 0 || flow.thrown > 0 || watch.calm >= FLOW_CALM {
                watch.calm = 0;
                self.say(&flow.told());
            }
        }
    }

    /// The way out: an app that plays for the radio is paused, and its volume is given back.
    fn leave(&self, watch: &mut Watch) {
        if watch.mind.holding {
            let playing = self.inner().media.as_ref().is_some_and(|media| media.playing);
            if playing && watch.manager.as_ref().and_then(|manager| self.program.session(manager)).is_some_and(|session| carry_out(&session, Command::Pause, Can::default())) {
                std::thread::sleep(SETTLE);
            }
            watch.mind = Mind::default();
        }
        self.give_back(watch);
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

impl Drop for Desktop {
    /// Whatever became of the thread that looks after the app: its volume is not left turned down.
    fn drop(&mut self) {
        if self.note.is_file() {
            repair_alone(&self.note);
        }
    }
}


fn read(session: &Session) -> Option<Media> {
    let info = session.GetPlaybackInfo().ok()?;
    let properties = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    let text = |text: windows::core::Result<windows::core::HSTRING>| text.map(|text| text.to_string()).unwrap_or_default();
    let controls = info.Controls().ok();
    let can = |ask: &dyn Fn(&windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackControls) -> windows::core::Result<bool>| controls.as_ref().is_some_and(|controls| ask(controls).unwrap_or(false));
    let timeline = session.GetTimelineProperties().ok();
    let ms = |ticks: i64| ticks as f64 / 10_000.0;
    let (position_ms, length_ms, stamp_ms) = timeline.map_or((0.0, 0.0, 0.0), |timeline| (timeline.Position().map_or(0.0, |at| ms(at.Duration)), timeline.EndTime().map_or(0.0, |end| ms(end.Duration)), timeline.LastUpdatedTime().map_or(0.0, |at| (ms(at.UniversalTime) - TO_UNIX_MS).max(0.0))));
    Some(Media {
        title: text(properties.Title()),
        artist: text(properties.Artist()),
        album: text(properties.AlbumTitle()),
        playing: info.PlaybackStatus().is_ok_and(|status| status == Status::Playing),
        position_ms,
        stamp_ms,
        length_ms,
        shuffle: info.IsShuffleActive().and_then(|shuffle| shuffle.Value()).unwrap_or(false),
        can: Can { play: can(&|controls| controls.IsPlayEnabled()), pause: can(&|controls| controls.IsPauseEnabled()), next: can(&|controls| controls.IsNextEnabled()), previous: can(&|controls| controls.IsPreviousEnabled()), seek: can(&|controls| controls.IsPlaybackPositionEnabled()), shuffle: can(&|controls| controls.IsShuffleEnabled()) },
    })
}

/// The picture the app shows for what plays, as the file it is (a JPEG or a PNG); or why there is none.
fn thumbnail(session: &Session) -> Result<Vec<u8>, String> {
    let step = |what: &str| {
        let what = what.to_string();
        move |error: windows::core::Error| format!("{what}: {}", error.message())
    };
    let properties = session.TryGetMediaPropertiesAsync().and_then(|asked| asked.join()).map_err(step("what plays was not told"))?;
    // The app hands one over once the song has played in it; a song only shown in it has none.
    let picture = properties.Thumbnail().map_err(|_| "it has no picture".to_string())?;
    let stream = picture.OpenReadAsync().and_then(|asked| asked.join()).map_err(step("the picture did not open"))?;
    let size = stream.Size().map_err(step("the picture has no size"))?;
    let size = u32::try_from(size).ok().filter(|size| (1..=COVER_MOST).contains(size)).ok_or_else(|| format!("the picture is {size} bytes"))?;
    let buffer = Buffer::Create(size).map_err(step("no room for the picture"))?;
    let read = stream.ReadAsync(&buffer, size, InputStreamOptions::None).and_then(|asked| asked.join()).map_err(step("the picture was not read"))?;
    let mut bytes = vec![0u8; read.Length().map_err(step("the picture was not read"))? as usize];
    DataReader::FromBuffer(&read).and_then(|reader| reader.ReadBytes(&mut bytes)).map_err(step("the picture was not read"))?;
    if bytes.is_empty() { Err("the picture is empty".to_string()) } else { Ok(bytes) }
}

/// Asks the app to do `command`. False when it does not let that be done, or did not do it.
fn carry_out(session: &Session, command: Command, can: Can) -> bool {
    let asked = match command {
        Command::Play => session.TryPlayAsync(),
        Command::Pause => session.TryPauseAsync(),
        Command::Skip(true) => session.TrySkipNextAsync(),
        Command::Skip(false) => session.TrySkipPreviousAsync(),
        Command::SeekTo(_) if !can.seek => return false,
        Command::SeekTo(ms) => session.TryChangePlaybackPositionAsync((ms * 10_000.0) as i64),
        Command::Shuffle(_) if !can.shuffle => return false,
        Command::Shuffle(on) => session.TryChangeShuffleActiveAsync(on),
    };
    asked.and_then(|asked| asked.join()).unwrap_or(false)
}

fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3))
}

fn unix_ms() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |time| time.as_secs_f64() * 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_job_is_told_so_that_a_guard_that_died_with_it_can_be_read_from_the_log() {
        assert_eq!(Job::default().told(), "in no job");
        let told = Job { inside: true, ends_with_it: true, may_leave: false, leaves: false }.told();
        assert!(told.contains("its programs end with it: yes") && told.contains("one may be started outside it: no"), "{told}");
    }

    fn process(id: u32, parent: u32, name: &str) -> (u32, u32, String) {
        (id, parent, name.to_string())
    }

    #[test]
    fn a_note_maps_to_the_youtube_music_profile_and_rewrites_log_lines() {
        let folder = Path::new(r"D:\My Games\plugins\ytm_radio");
        let window = Program::of_note(&folder.join(ytmusic::NOTE));
        assert_eq!(window, Program::Window(folder.join("ytmusic")));
        assert_eq!((window.stands(true), window.stands(false)), (App::WindowOpen, App::WindowClosed));
        let line = "Spotify: the Spotify app has its volume back (100%)";
        assert_eq!(window.told(line), "YouTube Music: the YouTube Music window has its volume back (100%)");
        assert_eq!(window.guard_said(), "ytmusic-volume-guard.txt");
        assert_eq!((window.find(&processes()), levels_of(&window)), (None, Vec::new()));
    }

    #[test]
    fn the_note_reads_back_and_says_what_to_give_back() {
        let level = Level { volume: 0.62, muted: true };
        assert_eq!(read_note(&write_note(level)), Some(level));
        assert_eq!(read_note("volume = 1\n"), Some(FULL));
        // Nothing that can be set, or the turned down volume itself: not a volume to give back.
        for text in ["", "volume = loud", "volume = 0.0001", "volume = 3", "muted = yes"] {
            assert_eq!(read_note(text), None, "{text}");
        }
        let down = Level { volume: QUIET, muted: false };
        assert_eq!(to_give_back(level, None), level);
        assert_eq!(to_give_back(level, Some(FULL)), level);
        assert_eq!(to_give_back(down, Some(level)), level);
        assert_eq!(to_give_back(down, None), FULL);
    }

    #[test]
    fn a_repair_sets_back_what_is_down_waits_for_a_closed_app_and_else_drops_the_note() {
        let (down, loud) = (Level { volume: QUIET, muted: false }, Level { volume: 0.8, muted: false });
        assert_eq!(mend(true, &[loud, down]), Mend::Set);
        // Left down with the note lost: set back all the same.
        assert_eq!(mend(false, &[down]), Mend::Set);
        assert_eq!(mend(true, &[]), Mend::Wait);
        assert_eq!(mend(false, &[]), Mend::Nothing);
        assert_eq!(mend(true, &[loud]), Mend::Nothing);
        // With no app running a note is kept, and no note is made up.
        let note = std::env::temp_dir().join(format!("radio-app-note-{}.txt", std::process::id()));
        std::fs::write(&note, write_note(loud)).unwrap();
        assert_eq!((repair_of(&note, &[]), note.is_file()), (Repair::Later, true));
        std::fs::remove_file(&note).unwrap();
        assert_eq!((repair_of(&note, &[]), note.is_file()), (Repair::Fine, false));
    }

    #[test]
    fn the_guard_is_told_whom_to_wait_for_and_where_the_note_is() {
        assert_eq!(guard_line(r" 4812 D:\My Games\plugins\ytm_radio\ytmusic-volume.txt "), Some((4812, PathBuf::from(r"D:\My Games\plugins\ytm_radio\ytmusic-volume.txt"))));
        for line in ["", "4812", "4812 ", "game D:\\note.txt", "-3 D:\\note.txt"] {
            assert_eq!(guard_line(line), None, "{line}");
        }
    }

    #[test]
    fn what_plays_runs_on_from_where_it_was_and_stops_at_its_end() {
        assert_eq!(place(10_000.0, 500_000.0, 503_000.0, true, 200_000.0), 13_000.0);
        assert_eq!(place(10_000.0, 500_000.0, 503_000.0, false, 200_000.0), 10_000.0);
        assert_eq!(place(199_000.0, 500_000.0, 503_000.0, true, 200_000.0), 200_000.0);
        // No time of the report, or a clock that went back: where it was.
        assert_eq!(place(10_000.0, 0.0, 503_000.0, true, 0.0), 10_000.0);
        assert_eq!(place(10_000.0, 500_000.0, 400_000.0, true, 0.0), 10_000.0);
        let mut media = Media { playing: true, position_ms: 1_000.0, stamp_ms: 2_000.0, length_ms: 60_000.0, ..Media::default() };
        media.set_playing(false, 4_500.0);
        assert_eq!((media.place(9_000.0), media.playing), (3_500.0, false));
        media.set_playing(true, 10_000.0);
        assert_eq!(media.place(11_000.0), 4_500.0);
    }

    #[test]
    fn nothing_starts_the_app_while_nobody_hears_the_station() {
        // The radio is off on the station: the keys still work, and must not set the app playing aloud.
        assert!(!passed_on(Command::Play, false) && !passed_on(Command::Skip(true), false) && !passed_on(Command::Skip(false), false));
        assert!(passed_on(Command::Pause, false) && passed_on(Command::SeekTo(1.0), false) && passed_on(Command::Shuffle(true), false));
        assert!(passed_on(Command::Play, true) && passed_on(Command::Skip(true), true));
        let app = Desktop::new(std::env::temp_dir().join("radio-test-note-none"), 100, |_| {});
        // Nothing plays and nobody listens: asked to carry on, it stays paused and asks the app for nothing.
        assert!(app.toggle_pause());
        app.skip(true);
        assert!(app.inner().commands.is_empty());
    }

    const TUNED: Seen = Seen { wanted: true, listening: true, own: true, playing: false, down: false, held_by_listener: false, waited_for: false };

    #[test]
    fn tuning_in_turns_the_app_down_first_and_then_starts_it_once() {
        let (mut mind, start) = (Mind::default(), Instant::now());
        let at = |ms: u64| start + Duration::from_millis(ms);
        // Not yet silent on the speakers: it is not started.
        assert_eq!(mind.decide(TUNED, at(0)), [Act::TurnDown]);
        assert_eq!(mind.decide(Seen { down: true, ..TUNED }, at(40)), [Act::TurnDown, Act::Play]);
        // The app takes a moment: it is not asked again at once, but again when it still does not play.
        assert_eq!(mind.decide(Seen { down: true, ..TUNED }, at(80)), [Act::TurnDown]);
        assert_eq!(mind.decide(Seen { down: true, ..TUNED }, at(3_100)), [Act::TurnDown, Act::Play]);
        assert_eq!(mind.decide(Seen { down: true, playing: true, ..TUNED }, at(3_300)), [Act::TurnDown]);
        // Paused from the app itself after that: left paused.
        assert_eq!(mind.decide(Seen { down: true, ..TUNED }, at(9_000)), [Act::TurnDown]);
        assert!(mind.holding);
    }

    #[test]
    fn tuning_away_pauses_the_app_and_gives_its_volume_back_once_it_is_silent() {
        let (mut mind, start) = (Mind::default(), Instant::now());
        let at = |ms: u64| start + Duration::from_millis(ms);
        let playing = Seen { down: true, playing: true, ..TUNED };
        let away = Seen { listening: false, own: false, ..playing };
        mind.decide(playing, at(0));
        // The radio stops asking for an instant: nothing happens.
        assert_eq!(mind.decide(away, at(100)), [Act::TurnDown]);
        assert_eq!(mind.decide(playing, at(200)), [Act::TurnDown]);
        assert_eq!(mind.decide(away, at(1_000)), [Act::TurnDown]);
        assert_eq!(mind.decide(away, at(2_400)), [Act::TurnDown]);
        assert_eq!(mind.decide(away, at(2_500)), [Act::TurnDown, Act::Pause]);
        assert_eq!(mind.decide(away, at(2_540)), [Act::TurnDown]);
        // It stopped: turned down a moment longer for its last sound, then let go.
        let stopped = Seen { playing: false, ..away };
        assert_eq!(mind.decide(stopped, at(2_700)), [Act::TurnDown]);
        assert_eq!(mind.decide(stopped, at(3_100)), [Act::GiveBack]);
        assert!(!mind.holding);
        assert_eq!(mind.decide(stopped, at(3_140)), []);
        // Back in the car: it is taken hold of and started again.
        assert_eq!(mind.decide(TUNED, at(3_200)), [Act::TurnDown]);
        assert_eq!(mind.decide(Seen { down: true, ..TUNED }, at(3_240)), [Act::TurnDown, Act::Play]);
    }

    #[test]
    fn an_app_that_plays_on_gets_its_volume_back_all_the_same() {
        let (mut mind, start) = (Mind::default(), Instant::now());
        let at = |ms: u64| start + Duration::from_millis(ms);
        let away = Seen { listening: false, own: false, down: true, playing: true, ..TUNED };
        mind.decide(Seen { down: true, playing: true, ..TUNED }, at(0));
        mind.decide(away, at(10));
        assert_eq!(mind.decide(away, at(1_600)), [Act::TurnDown, Act::Pause]);
        assert_eq!(mind.decide(away, at(4_700)), [Act::TurnDown, Act::Pause]);
        assert_eq!(mind.decide(away, at(5_600)), [Act::TurnDown]);
        assert_eq!(mind.decide(away, at(6_100)), [Act::GiveBack]);
    }

    #[test]
    fn a_window_that_takes_no_pause_is_never_turned_up_while_it_plays() {
        let (mut mind, start) = (Mind::default(), Instant::now());
        let at = |ms: u64| start + Duration::from_millis(ms);
        let playing = Seen { down: true, playing: true, waited_for: true, ..TUNED };
        let away = Seen { listening: false, own: false, ..playing };
        mind.decide(playing, at(0));
        // Its close button was pressed: a question is up and it plays on. An hour of that: asked to pause every
        // few seconds, and turned down in every round.
        let mut asked = 0;
        for ms in (40..3_600_000).step_by(40) {
            let acts = mind.decide(away, at(ms));
            assert!(acts.contains(&Act::TurnDown) && !acts.contains(&Act::GiveBack) && !acts.contains(&Act::Play), "{ms}: {acts:?}");
            asked += usize::from(acts.contains(&Act::Pause));
        }
        assert!((1_150..=1_200).contains(&asked), "{asked}");
        // A gap in its sound shorter than its last sound may take is not the end of it.
        let silent = Seen { playing: false, ..away };
        assert_eq!(mind.decide(silent, at(3_600_100)), [Act::TurnDown]);
        assert!(!mind.decide(away, at(3_600_300)).contains(&Act::GiveBack));
        assert_eq!(mind.decide(silent, at(3_600_600)), [Act::TurnDown]);
        // The question was answered and the pause taken: its volume is its own again.
        assert_eq!(mind.decide(silent, at(3_601_100)), [Act::GiveBack]);
        assert!(!mind.holding);
        // Back in the car with the question still up: it goes to the radio as before.
        mind.decide(playing, at(3_602_000));
        mind.decide(away, at(3_602_100));
        mind.decide(away, at(3_612_000));
        assert_eq!(mind.decide(playing, at(3_613_000)), [Act::TurnDown]);
    }

    #[test]
    fn silence_is_only_what_lasts() {
        let looks = std::cell::Cell::new(0);
        let sounds_at = |look: i32| {
            looks.set(0);
            let sounds = || {
                looks.set(looks.get() + 1);
                looks.get() == look
            };
            stays_silent(&sounds, Duration::from_millis(100))
        };
        // Sounding at once, or again after a gap: not silent.
        assert!(!sounds_at(1) && !sounds_at(3));
        assert!(sounds_at(0));
        assert!(looks.get() >= 2);
        // Processes that are not there give no sound.
        assert!(!gives_sound(&[]));
    }

    #[test]
    fn a_window_closed_during_a_song_is_not_taken_for_the_listeners_own_browser() {
        let all = [process(100, 900, "msedge.exe"), process(110, 100, "msedge.exe"), process(200, 50, "msedge.exe"), process(210, 200, "msedge.exe"), process(220, 200, "msedge.exe"), process(300, 1, "explorer.exe")];
        let mut known = Vec::new();
        remember(&mut known, &[200, 210, 220], &all);
        assert_eq!(known, [200, 210, 220]);
        // Its first process went and with it the way to find them; the one that makes the sound is still there.
        let left: Vec<_> = all.iter().filter(|(id, ..)| ![200, 210].contains(id)).cloned().collect();
        remember(&mut known, &[], &left);
        assert_eq!(known, [220]);
        assert_eq!(ytmusic::others(&known, &left), [100, 110]);
        // Opened again: the new ones and what is left of the old; and a number given to another program is not one.
        remember(&mut known, &[400, 410], &left);
        assert_eq!(known, [220, 400, 410]);
        let mut known = vec![300, 999];
        remember(&mut known, &[], &all);
        assert!(known.is_empty());
    }

    #[test]
    fn the_processes_are_listed_again_only_when_something_may_have_changed() {
        let s = |seconds: f64| Some(Duration::from_secs_f64(seconds));
        assert!(list_due(None, true, false, true));
        // Open and still there: every ten seconds. Its first process went, or its window came: at once.
        assert!(!list_due(s(9.9), true, false, true) && list_due(s(10.0), true, false, false) && list_due(s(0.1), true, true, false));
        // Closed: every second for someone who is tuned in and may just be opening it, less often otherwise.
        assert!(list_due(s(1.0), false, false, true) && !list_due(s(1.0), false, false, false) && list_due(s(3.0), false, false, false));

        let mut watch = Watch::default();
        let all = [process(300, 1, "explorer.exe"), process(20, 1, "msedge.exe"), process(100, 20, "msedge.exe")];
        watch.list(&all);
        assert_eq!((watch.listed.clone(), watch.listed_at.is_some()), (vec![20, 100, 300], true));
        let asked = |watch: &Watch, pids: &[u32]| {
            let strange = RefCell::default();
            let yes = pids.iter().copied().filter(|pid| asked_about(&[20, 100], &watch.listed, &strange)(*pid)).collect::<Vec<_>>();
            (yes, strange.take())
        };
        // Sound sessions of processes in the list ask for nothing; one of a process that is not in it does.
        assert_eq!(asked(&watch, &[300, 100]), (vec![100], vec![]));
        let (yes, strange) = asked(&watch, &[100, 120, 7]);
        assert_eq!((yes, strange.clone()), (vec![100], vec![120, 7]));
        watch.looked_at = Some(Instant::now());
        watch.meet(vec![]);
        assert!(watch.looked_at.is_some() && watch.listed_at.is_some());
        watch.meet(strange);
        assert!(watch.looked_at.is_none() && watch.listed_at.is_none());
        // 120 runs since a moment ago, 7 is gone with its session still there: neither is asked after twice.
        watch.list(&[&all[..], &[process(120, 20, "msedge.exe")]].concat());
        assert_eq!((watch.listed.clone(), watch.gone.clone()), (vec![7, 20, 100, 120, 300], vec![7]));
        assert_eq!(asked(&watch, &[120, 7]).1, Vec::<u32>::new());
        watch.meet((1000..1200).collect());
        watch.list(&all);
        assert_eq!((watch.gone.len(), watch.listed.len()), (GONE_MOST, 3 + GONE_MOST));
    }

    #[test]
    fn a_guard_leaves_the_window_to_a_game_that_was_started_again() {
        let note = write_note(FULL);
        let me = std::process::id();
        assert_eq!((owed_by(&note), read_note(&note)), (Some(me), Some(FULL)));
        assert!(runs(me));
        // The note of the game it waited for, one of a game that has ended too, and one from before notes said so.
        assert!(!taken_over(&note, me, &|_| true) && !taken_over(&note, 7, &|_| false) && !taken_over("volume = 1", 7, &|_| true));
        assert!(taken_over(&note, 7, &|pid| pid == me));
    }

    #[test]
    fn another_radio_does_not_take_the_app_and_a_pause_of_the_listener_holds() {
        let (mut mind, start) = (Mind::default(), Instant::now());
        let at = |ms: u64| start + Duration::from_millis(ms);
        // A car going by is on the station: the listener's app is not touched.
        let passing = Seen { own: false, down: false, playing: true, ..TUNED };
        assert_eq!((mind.decide(passing, at(0)), mind.holding), (vec![], false));
        // The station takes its sound elsewhere: neither.
        assert_eq!(mind.decide(Seen { wanted: false, ..TUNED }, at(40)), []);
        // The listener paused in the game before: tuning in keeps the app turned down and paused.
        let held = Seen { down: true, held_by_listener: true, ..TUNED };
        assert_eq!(mind.decide(held, at(80)), [Act::TurnDown]);
        assert_eq!(mind.decide(held, at(5_000)), [Act::TurnDown]);
        // Once it is ours, another radio near them keeps it so.
        assert_eq!(mind.decide(Seen { own: false, ..held }, at(5_040)), [Act::TurnDown]);
        // The own player came up while the app was ours: the app is let go at once.
        let not_wanted = Seen { wanted: false, playing: true, ..held };
        assert_eq!(mind.decide(not_wanted, at(5_080)), [Act::TurnDown, Act::Pause]);
        assert_eq!(mind.decide(Seen { playing: false, ..not_wanted }, at(5_120)), [Act::TurnDown]);
        assert_eq!(mind.decide(Seen { playing: false, ..not_wanted }, at(5_600)), [Act::GiveBack]);
    }
}
