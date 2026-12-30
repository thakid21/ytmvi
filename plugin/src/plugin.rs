//! Plugin entry point for YTMVI (`plugins\ytm_radio.asi`): registers the YouTube Music Premium
//! station on GTA VI's native car radio & headphones and routes captured audio into the game engine.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use crate::car::Car;
use crate::config::{self, Config};
use crate::covers::Covers;
use crate::desktop::{self, Desktop};
use crate::keys::{self, Keyboard};
use crate::larp::{self, Listing, Radio, Source};
use crate::library::Library;
use crate::menu::Menu;
use crate::prefs::Prefs;
use crate::sound::Sound;
use crate::{demo, folder, logo, vicehook, ytmusic};

pub const MARK: &str = concat!("YTMVI plugin version ", env!("CARGO_PKG_VERSION"), ";");

const STATION_ID: &str = "ytm_in_the_car";
const COVERS_FOLDER: &str = "covers";
const SETTINGS_FILE: &str = "ytm-settings.txt";
const COVER_FETCHERS: usize = 4;
const RETRY: Duration = Duration::from_secs(1);
const UPDATE_EVERY: Duration = Duration::from_millis(100);
const STOP_CHECKS: u32 = 500;
const STOP_CHECK: Duration = Duration::from_millis(10);
const DESCRIBE_AFTER: Duration = Duration::from_secs(20);
const TUNE_TRIES: u32 = 24;
const TUNE_EVERY: Duration = Duration::from_secs(5);
const GAME_STOPPED_AFTER: u64 = 500;
const DLL_PROCESS_DETACH: u32 = 0;
const DLL_PROCESS_ATTACH: u32 = 1;

pub(crate) static SHUTDOWN: AtomicBool = AtomicBool::new(false);
static WORKERS: AtomicU32 = AtomicU32::new(0);
pub(crate) static RADIO: Mutex<Option<Radio>> = Mutex::new(None);
pub(crate) static FIRST: AtomicU32 = AtomicU32::new(0);
static SOUND: OnceLock<Arc<Sound>> = OnceLock::new();
static STATION_HASH: AtomicU32 = AtomicU32::new(0);
/// Live gain boost in dB (stored as f32 bits).
pub static STATION_GAIN: AtomicU32 = AtomicU32::new(0);
static STATION_LOGO: Mutex<Option<u64>> = Mutex::new(None);
/// True while the player's own car radio or headphones are tuned to YouTube Music.
pub(crate) static STATION_TUNED: AtomicBool = AtomicBool::new(false);
/// Live toggle: whether stepping out of the car keeps the vehicle radio playing externally.
pub(crate) static OTHER_RADIOS: AtomicBool = AtomicBool::new(false);
/// Handle of our active subtitle line so we can clear it cleanly on unload.
pub(crate) static LINE: AtomicU32 = AtomicU32::new(0);
static STARTED: OnceLock<Instant> = OnceLock::new();
static FRAME_AT: AtomicU64 = AtomicU64::new(0);
static TURN_AT: AtomicU64 = AtomicU64::new(0);

#[unsafe(no_mangle)]
pub extern "system" fn DllMain(module: *mut c_void, reason: u32, process_ending: *mut c_void) -> i32 {
    match reason {
        DLL_PROCESS_ATTACH => load(module),
        DLL_PROCESS_DETACH => {
            SHUTDOWN.store(true, Ordering::SeqCst);
            if process_ending.is_null() {
                unload(module);
            }
        }
        _ => {}
    }
    1
}

fn load(module: *mut c_void) {
    folder::set_module(module);
    #[cfg(feature = "robot")]
    crate::robot::start();
    if vicehook::register(module, run) && !vicehook::on_keys(keys::on_key) {
        vicehook::log("this ViceHook has no key events: keyboard hotkeys will not work");
    }
}

fn unload(module: *mut c_void) {
    crate::hold::uninstall();
    crate::sony::uninstall();
    vicehook::off_keys(keys::on_key);
    let mut line = LINE.swap(0, Ordering::SeqCst);
    larp::subtitle::clear(&mut line);
    if let Some(radio) = RADIO.try_lock().ok().and_then(|mut radio| radio.take()) {
        radio.leave();
    }
    larp::uninstall();
    for _ in 0..STOP_CHECKS {
        if WORKERS.load(Ordering::SeqCst) == 0 {
            break;
        }
        std::thread::sleep(STOP_CHECK);
    }
    std::thread::sleep(5 * STOP_CHECK);
    vicehook::unregister(module);
}

extern "C" fn run() {
    let Some(base) = vicehook::game_base() else {
        vicehook::log("no game base from ViceHook: not started");
        return;
    };
    if !larp::install(base, Source { fill }) {
        return;
    }
    vicehook::log(MARK);
    vicehook::log(&format!("pad: PlayStation pad support active: {}", crate::sony::install()));
    let (config, unknown) = Config::load(&folder::plugin().join(config::FILE));
    let unknown = crate::mem::take(unknown);
    for line in unknown {
        vicehook::log(&format!("{}: cannot read \"{line}\"", config::FILE));
    }
    for folder in [folder::data(), folder::logos()] {
        let _ = std::fs::create_dir_all(folder);
    }
    let subtitles = config.subtitles && larp::subtitle::available();
    if config.subtitles && !subtitles {
        vicehook::log("subtitles are not available on this game build");
    }
    if config.debug {
        vicehook::log(&format!("Speaker Name setting is {}", if larp::subtitle::speaker_names() { "on" } else { "off" }));
    }

    let station_hash = larp::name_hash(STATION_ID);
    let mut car = config.enabled.then(|| {
        STATION_HASH.store(station_hash, Ordering::SeqCst);
        let covers = Arc::new(Covers::new(folder::data().join(COVERS_FOLDER)));
        for _ in 0..COVER_FETCHERS {
            let covers = covers.clone();
            work(move || covers.run(&SHUTDOWN));
        }
        let window_note = folder::data().join(ytmusic::NOTE);
        let window = Arc::new(Desktop::new(window_note.clone(), config.station_volume, vicehook::log));
        window.guarded_by(folder::file());
        if window_note.is_file() {
            work(move || {
                if let desktop::Repair::Done(..) = desktop::repair_alone(&window_note) {
                    vicehook::log("YouTube Music: restored window volume from previous session");
                }
            });
        }
        let sound = SOUND.get_or_init(|| Arc::new(Sound::new(window, folder::data(), vicehook::log))).clone();
        let library = Arc::new(if config.demo {
            vicehook::log("YouTube Music: demo = yes (offline demo library active)");
            Library::with(&demo::lists())
        } else {
            Library::of_tube(sound.tube().clone(), vicehook::log)
        });
        if !config.demo {
            let (running, capturing, playing, lists) = (sound.window().clone(), sound.window().clone(), sound.tube().clone(), library.clone());
            work(move || running.run(&SHUTDOWN));
            work(move || capturing.capture(&SHUTDOWN));
            work(move || playing.run(&SHUTDOWN));
            work(move || lists.run(&SHUTDOWN));
        }
        let own_logo = (!config.station_logo.as_os_str().is_empty()).then(|| config.station_logo.clone());
        work(move || {
            let default_tile = ytmusic::tile().unwrap_or_default();
            let key = logo::prepare(own_logo.as_deref(), &default_tile, &folder::logos());
            if let Some(key) = key {
                logo::make_pool(&folder::logos(), key);
            }
            *STATION_LOGO.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = key;
        });
        let prefs_file = folder::data().join(SETTINGS_FILE);
        let prefs = Prefs::load(
            &prefs_file,
            Prefs::first(subtitles, config.station_gain, config.other_radios, config.auto_headphones, config.widget, config.phone),
        );
        OTHER_RADIOS.store(prefs.keep_car_radio, Ordering::SeqCst);
        Car::new(station_hash, sound, library, covers, larp::subtitle::available(), config.demo, prefs, prefs_file)
    });

    crate::mem::started();
    let mut keyboard = Keyboard::default();
    keys::STICK_KEYS.store(config.debug, Ordering::Relaxed);
    let mut menu = Menu::default();
    let mut kept = Kept::default();
    #[cfg(feature = "robot")]
    crate::perf::start();
    #[cfg(feature = "robot")]
    let mut frames = crate::perf::Frames::default();
    while !SHUTDOWN.load(Ordering::SeqCst) {
        vicehook::wait(0);
        FRAME_AT.store(since_start(), Ordering::Relaxed);
        TURN_AT.store(micros(), Ordering::Relaxed);
        #[cfg(feature = "robot")]
        let turn = Instant::now();
        keyboard.update();
        let staying = car.as_ref().is_some_and(Car::staying);
        let on_phone = car.as_ref().is_some_and(Car::on_the_phone);
        let (open, said) = menu.open(keyboard.is_down(keys::LEFT) && !staying && !on_phone, larp::action::radio, Instant::now());
        keyboard.set_menu(open && !car.as_ref().is_some_and(Car::on_the_phone));
        if let Some(said) = said {
            vicehook::log(&said);
        }
        if kept.is_due() {
            let mut listings = Vec::new();
            if config.enabled {
                let name = if config.station_name.is_empty() { ytmusic::STATION.to_string() } else { config.station_name.clone() };
                listings.push(Listing {
                    hash: station_hash,
                    name,
                    logo: *STATION_LOGO.lock().unwrap_or_else(|poisoned| poisoned.into_inner()),
                    gain: f32::from_bits(STATION_GAIN.load(Ordering::SeqCst)),
                });
            }
            kept.update(listings, &config);
        }
        if let Some(car) = &mut car {
            car.frame(&keyboard, &config);
        }
        #[cfg(feature = "robot")]
        frames.turn(turn_began(), turn.elapsed().as_nanos() as u64, car.as_ref().map_or("none", Car::on_screen));
    }
    if let Some(car) = &mut car {
        car.leave_phone();
    }
}

#[derive(Default)]
struct Kept {
    updated_at: Option<Instant>,
    settled_at: Option<Instant>,
    described: u32,
    tune_tries: (u32, Option<Instant>),
    heard: Option<larp::Heard>,
}

impl Kept {
    fn is_due(&self) -> bool {
        self.updated_at.is_none_or(|at| at.elapsed() >= UPDATE_EVERY)
    }

    fn update(&mut self, listings: Vec<Listing>, config: &Config) {
        self.updated_at = Some(Instant::now());
        let ours: Vec<u32> = listings.iter().map(|listing| listing.hash).collect();
        let Some(first) = ours.first().copied() else {
            return;
        };
        FIRST.store(first, Ordering::SeqCst);
        let Ok(mut radio) = RADIO.lock() else {
            return;
        };
        let radio = radio.get_or_insert_default();
        radio.show(listings, config.volume);
        if radio.show_next_logo(&folder::logos()) {
            self.settled_at = None;
        }
        if !radio.settled() && self.settled_at.is_none_or(|at| at.elapsed() >= RETRY) {
            self.settled_at = Some(Instant::now());
            radio.settle();
        }
        if config.debug && radio.settled() && self.described < 2 && self.settled_at.is_none_or(|at| at.elapsed() >= DESCRIBE_AFTER * self.described) {
            self.described += 1;
            let dump = folder::data().join(format!("dump{}", self.described));
            let _ = std::fs::create_dir_all(&dump);
            larp::describe(Some(&dump)).iter().for_each(|line| vicehook::log(line));
        }
        let heard = radio.heard();
        if self.heard != Some(heard) && (heard.0 != heard.1 || heard.2.is_some() || self.heard.is_some_and(|(own, car, carried)| own != car || carried.is_some())) {
            let name = |station: Option<u32>| station.map_or("none".to_string(), |hash| format!("{hash:08x}{}", if ours.contains(&hash) { " (ours)" } else { "" }));
            vicehook::log(&format!("radio: player station {}, vehicle {}, headphones {}", name(heard.0), name(heard.1), name(heard.2)));
        }
        self.heard = Some(heard);
        let on_ours = radio.tuned().is_some_and(|tuned| ours.contains(&tuned));
        if config.debug && !on_ours && radio.settled() && self.tune_tries.0 < TUNE_TRIES && self.tune_tries.1.is_none_or(|at| at.elapsed() >= TUNE_EVERY) {
            self.tune_tries = (self.tune_tries.0 + 1, Some(Instant::now()));
            vicehook::log(&format!("debug: auto-tuning car, try {}: {}", self.tune_tries.0, larp::tune_in(first)));
        }
        if on_ours {
            self.tune_tries.0 = TUNE_TRIES;
        }
    }
}

fn fill(station: u32, stream: u32, samples: &mut [i16]) {
    #[cfg(feature = "robot")]
    let began = Instant::now();
    fill_in(station, stream, samples);
    #[cfg(feature = "robot")]
    crate::perf::filled(began.elapsed().as_nanos() as u64);
}

fn fill_in(station: u32, _stream: u32, samples: &mut [i16]) {
    if since_start().saturating_sub(FRAME_AT.load(Ordering::Relaxed)) > GAME_STOPPED_AFTER {
        return samples.fill(0);
    }
    if station == STATION_HASH.load(Ordering::Relaxed) && station != 0 {
        let own = STATION_TUNED.load(Ordering::Relaxed);
        return match SOUND.get() {
            Some(sound) if own || OTHER_RADIOS.load(Ordering::Relaxed) => sound.fill(samples, own),
            _ => samples.fill(0),
        };
    }
    samples.fill(0);
}

fn since_start() -> u64 {
    STARTED.get_or_init(Instant::now).elapsed().as_millis() as u64
}

pub(crate) fn micros() -> u64 {
    STARTED.get_or_init(Instant::now).elapsed().as_micros() as u64
}

pub(crate) fn turn_began() -> u64 {
    TURN_AT.load(Ordering::Relaxed)
}

pub(crate) fn work(run: impl FnOnce() + Send + 'static) {
    WORKERS.fetch_add(1, Ordering::SeqCst);
    std::thread::spawn(move || {
        run();
        WORKERS.fetch_sub(1, Ordering::SeqCst);
    });
}
