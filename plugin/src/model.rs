//! Shared data structures for YTMVI (YouTube Music Premium for GTA VI).

use std::ffi::c_void;
use std::os::windows::io::AsRawHandle;
use std::process::Child;

use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject};

use crate::modes::Modes;

/// Display name for the listener's Liked Songs collection.
pub const LIKED: &str = "Liked Songs";

/// How many devices tiles can be shown in the phone view.
pub const DEVICE_TILES: usize = 10;

/// One item of the YouTube Music library: a playlist, podcast show, album, song, or episode.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Entry {
    pub title: String,
    /// Artist, creator, or episode date.
    pub by: String,
    pub uri: String,
    /// Cover URL (~300px) and thumbnail URL (~96px).
    pub image: String,
    pub thumb: String,
    /// Duration in seconds (0 for collections).
    pub seconds: f64,
    /// Number of items in a collection (0 when unknown).
    pub count: u64,
    /// Progress ratio for episodes (0..=1).
    pub heard: f64,
    /// Short description.
    pub about: String,
}

/// Playback state of the YouTube Music station.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Now {
    pub uri: String,
    pub title: String,
    pub by: String,
    pub episode: bool,
    pub seconds: f64,
    pub length: f64,
    pub paused: bool,
    pub shuffle: bool,
    /// 0 to 100.
    pub volume: u32,
    pub cover: String,
    /// The game audio thread pulled audio recently.
    pub heard: bool,
    pub ready: bool,
    pub album: String,
    pub app: App,
}

/// Status of the isolated YouTube Music browser process.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum App {
    #[default]
    NotUsed,
    WindowClosed,
    WindowOpen,
}

impl App {
    pub fn is_window(self) -> bool {
        matches!(self, App::WindowClosed | App::WindowOpen)
    }
}

/// A status row at the top of the Settings page.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub title: &'static str,
    pub state: String,
    pub about: String,
    pub good: bool,
}

/// Playback output device entry shown on the phone's player screen.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Device {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub active: bool,
    pub restricted: bool,
    pub ours: bool,
}

/// Shape icon for a playback device on the phone screen.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum DeviceShape {
    Car,
    Computer,
    Phone,
    Speaker,
    Screen,
    Other,
}

pub fn device_shape(device: &Device) -> DeviceShape {
    if device.ours {
        return DeviceShape::Car;
    }
    match device.kind.to_ascii_lowercase().as_str() {
        "computer" => DeviceShape::Computer,
        "smartphone" | "tablet" => DeviceShape::Phone,
        "speaker" => DeviceShape::Speaker,
        "tv" | "castvideo" => DeviceShape::Screen,
        _ => DeviceShape::Other,
    }
}

/// What the player view lacks to show queue/controls (always `Nothing` for YouTube Music).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Needs {
    #[default]
    Nothing,
    Window,
}

/// Snapshot of playback modes, queue, and device for the panel and phone UI.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct View {
    pub version: u32,
    pub modes: Option<Modes>,
    pub needs: Needs,
    pub queue: Vec<Entry>,
    pub queue_known: bool,
    pub devices: Vec<Device>,
    pub devices_known: bool,
    pub elsewhere: Option<String>,
}

/// Win32 Job Object that guarantees the hidden YouTube Music browser ends with the game process.
pub(crate) struct Job(isize);

impl Job {
    pub(crate) fn holding(child: &Child) -> Option<Job> {
        unsafe {
            let job = CreateJobObjectW(None, None).ok()?;
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let set = SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast::<c_void>(),
                size_of::<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>() as u32,
            );
            if set.is_err() || AssignProcessToJobObject(job, HANDLE(child.as_raw_handle())).is_err() {
                let _ = CloseHandle(job);
                return None;
            }
            Some(Job(job.0 as isize))
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(HANDLE(self.0 as *mut c_void));
        }
    }
}
