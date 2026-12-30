//! Configuration file (`plugins\ytm_radio.ini`) next to the plugin. Created with defaults if missing.
//! Live settings adjusted inside the game's Settings tab are stored in `plugins\ytm_radio\ytm-settings.txt`.

use std::path::{Path, PathBuf};

use crate::glass::{Pane, Place};
use crate::keys;
use crate::prefs::{BOOST, OLD_BOOST};

#[derive(Debug, Clone, PartialEq)]
pub struct Config {
    pub play_pause: u32,
    pub back: u32,
    pub forward: u32,
    pub previous: u32,
    pub next: u32,
    pub volume_down: u32,
    pub volume_up: u32,
    pub panel: u32,
    pub tune_in: u32,
    /// Milliseconds after the last letter before querying YouTube Music search.
    pub search_pause: u64,
    pub seek_seconds: f64,
    /// Base station gain in dB (-40..=10).
    pub volume: f32,
    pub subtitles: bool,
    pub subtitles_folder: PathBuf,
    pub subtitle_delay: f64,
    pub speaker: String,
    pub speaker_always: bool,
    pub speaker_color: String,
    pub debug: bool,
    /// Enable the YouTube Music Premium radio station.
    pub enabled: bool,
    pub station_name: String,
    /// Initial browser capture volume (0..=100).
    pub station_volume: u32,
    /// Default gain boost in dB until changed live in Settings.
    pub station_gain: f32,
    /// Custom square PNG/JPEG radio wheel icon; empty uses built-in YouTube Music tile.
    pub station_logo: PathBuf,
    /// Default vehicle-exit behavior until changed live in Settings (`no` = pause on exit, `yes` = keep car radio).
    pub other_radios: bool,
    /// Default on-foot headphones behavior until changed live in Settings.
    pub auto_headphones: bool,
    /// Default minimap Driving widget state until changed live in Settings.
    pub widget: bool,
    /// Default in-game phone app state until changed live in Settings.
    pub phone: bool,
    pub phone_car: Place,
    pub phone_foot: Place,
    pub phone_card: bool,
    pub phone_track: bool,
    pub phone_pane: Pane,
    pub phone_hold: Hold,
    pub phone_guard: bool,
    pub phone_disable: bool,
    pub phone_inside: bool,
    pub phone_hide: i32,
    pub phone_top: i32,
    pub phone_poke: [u64; 5],
    pub phone_prompts: bool,
    pub phone_gauge: bool,
    pub phone_lead: f32,
    pub phone_order: i32,
    pub phone_rt: i32,
    pub phone_trace: bool,
    pub phone_fade: f32,
    /// Offline demo library mode for UI testing without signing in.
    pub demo: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Hold {
    Auto,
    All,
    Keys,
    Press,
    Nothing,
}

pub const FILE: &str = "ytm_radio.ini";

impl Default for Config {
    fn default() -> Config {
        Config {
            play_pause: 0x50,
            back: 0xBC,
            forward: 0xBE,
            previous: keys::PAGE_UP,
            next: keys::PAGE_DOWN,
            volume_down: 0xDB,
            volume_up: 0xDD,
            panel: keys::HOME,
            tune_in: 0x23,
            search_pause: 600,
            seek_seconds: 10.0,
            volume: 0.0,
            subtitles: true,
            subtitles_folder: PathBuf::new(),
            subtitle_delay: 60.0,
            speaker: String::new(),
            speaker_always: true,
            speaker_color: "YELLOW".into(),
            debug: false,
            enabled: true,
            station_name: "YouTube Music".into(),
            station_volume: 100,
            station_gain: BOOST,
            station_logo: PathBuf::new(),
            other_radios: false,
            auto_headphones: true,
            widget: true,
            phone: true,
            phone_car: Place::CAR,
            phone_foot: Place::FOOT,
            phone_card: false,
            phone_track: true,
            phone_pane: Pane::PHONE,
            phone_hold: Hold::Auto,
            phone_guard: true,
            phone_disable: false,
            phone_inside: true,
            phone_hide: crate::inside::AS_IT_COMES,
            phone_top: 54,
            phone_poke: [0; 5],
            phone_prompts: true,
            phone_gauge: false,
            phone_lead: 0.0,
            phone_order: -1,
            phone_rt: 0,
            phone_trace: false,
            phone_fade: 0.0,
            demo: false,
        }
    }
}

impl Config {
    pub fn load(file: &Path) -> (Config, Vec<String>) {
        match std::fs::read_to_string(file) {
            Ok(text) => parse(&text),
            Err(_) => {
                let config = Config::default();
                let _ = std::fs::write(file, config.write());
                (config, Vec::new())
            }
        }
    }

    pub fn write(&self) -> String {
        let key = keys::name;
        let yes = |on: bool| if on { "yes" } else { "no" };
        [
            "# YTMVI — YouTube Music Premium on GTA VI's native car radio & on-foot headphones.".to_string(),
            "# Restart the game after editing this file. Live settings changed inside the game's".to_string(),
            "# Settings tab are persisted in plugins\\ytm_radio\\ytm-settings.txt.".to_string(),
            "#".to_string(),
            "# Keyboard controls while tuned in (controller works automatically via D-pad / Right Stick):".to_string(),
            format!("play_pause = {}", key(self.play_pause)),
            format!("back = {}", key(self.back)),
            format!("forward = {}", key(self.forward)),
            format!("seek_seconds = {}", self.seek_seconds),
            format!("previous = {}", key(self.previous)),
            format!("next = {}", key(self.next)),
            format!("volume_down = {}", key(self.volume_down)),
            format!("volume_up = {}", key(self.volume_up)),
            format!("panel = {}", key(self.panel)),
            format!("tune_in = {}", key(self.tune_in)),
            format!("search_pause = {}", self.search_pause),
            String::new(),
            "# Audio & station defaults (adjustable live in Settings):".to_string(),
            format!("enabled = {}", yes(self.enabled)),
            format!("station_name = {}", self.station_name),
            format!("volume = {}", self.volume),
            format!("station_volume = {}", self.station_volume),
            format!("station_gain = {}", self.station_gain),
            format!("station_logo = {}", self.station_logo.display()),
            "# no = pause playback on vehicle exit; yes = keep car radio playing externally:".to_string(),
            format!("other_radios = {}", yes(self.other_radios)),
            "# yes = auto-equip & tune owned headphones on foot / bikes / car exit:".to_string(),
            format!("auto_headphones = {}", yes(self.auto_headphones)),
            "# yes = show current track widget over the minimap while driving:".to_string(),
            format!("widget = {}", yes(self.widget)),
            String::new(),
            "# Podcast .srt subtitles and synced song lyrics (native subtitle line):".to_string(),
            format!("subtitles = {}", yes(self.subtitles)),
            format!("subtitles_folder = {}", self.subtitles_folder.display()),
            format!("subtitle_delay = {}", self.subtitle_delay),
            format!("speaker = {}", self.speaker),
            format!("speaker_always = {}", yes(self.speaker_always)),
            format!("speaker_color = {}", self.speaker_color),
            String::new(),
            "# In-game phone app (also toggleable live in Settings):".to_string(),
            format!("phone = {}", yes(self.phone)),
            format!("phone_inside = {}", yes(self.phone_inside)),
            format!("phone_track = {}", yes(self.phone_track)),
            format!("phone_pane = {}", self.phone_pane.written()),
            format!("phone_car = {}", self.phone_car.written()),
            format!("phone_foot = {}", self.phone_foot.written()),
            format!("phone_card = {}", yes(self.phone_card)),
            String::new(),
            "# Offline UI demo mode & debug logging:".to_string(),
            format!("demo = {}", yes(self.demo)),
            format!("debug = {}", yes(self.debug)),
            String::new(),
        ]
        .join("\r\n")
    }
}

fn parse(text: &str) -> (Config, Vec<String>) {
    let mut config = Config::default();
    let mut unknown = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        let Some((name, value)) = line.split_once('=').filter(|_| !line.starts_with(['#', ';'])) else {
            continue;
        };
        let (name, value) = (name.trim().to_ascii_lowercase(), value.trim());
        let key = |to: &mut u32, unknown: &mut Vec<String>| match keys::code(value) {
            Some(code) => *to = code,
            None => unknown.push(format!("{name} = {value}")),
        };
        let lower = value.to_ascii_lowercase();
        let unless_no = !matches!(lower.as_str(), "no" | "off" | "0" | "false");
        let only_yes = matches!(lower.as_str(), "yes" | "on" | "1" | "true");
        match name.as_str() {
            "play_pause" => key(&mut config.play_pause, &mut unknown),
            "back" => key(&mut config.back, &mut unknown),
            "forward" => key(&mut config.forward, &mut unknown),
            "previous" => key(&mut config.previous, &mut unknown),
            "next" => key(&mut config.next, &mut unknown),
            "volume_down" => key(&mut config.volume_down, &mut unknown),
            "volume_up" => key(&mut config.volume_up, &mut unknown),
            "panel" => key(&mut config.panel, &mut unknown),
            "tune_in" => key(&mut config.tune_in, &mut unknown),
            "search_pause" => config.search_pause = value.parse().ok().map_or(config.search_pause, |pause: u64| pause.clamp(100, 5000)),
            "seek_seconds" => config.seek_seconds = value.parse().ok().filter(|seconds| (1.0..=600.0).contains(seconds)).unwrap_or(config.seek_seconds),
            "volume" => config.volume = value.parse().ok().map_or(config.volume, |volume: f32| volume.clamp(-40.0, 10.0)),
            "subtitles" => config.subtitles = unless_no,
            "subtitles_folder" => config.subtitles_folder = PathBuf::from(value),
            "subtitle_delay" => config.subtitle_delay = value.parse().ok().map_or(config.subtitle_delay, |delay: f64| delay.clamp(-2000.0, 5000.0)),
            "speaker" => config.speaker = value.to_string(),
            "speaker_always" => config.speaker_always = unless_no,
            "speaker_color" if !value.is_empty() => config.speaker_color = value.to_ascii_uppercase(),
            "speaker_color" => {}
            "enabled" => config.enabled = unless_no,
            "station_name" if !value.is_empty() => config.station_name = value.to_string(),
            "station_name" => {}
            "station_volume" => config.station_volume = value.parse().ok().map_or(config.station_volume, |volume: u32| volume.min(100)),
            "station_gain" => config.station_gain = value.parse().ok().filter(|gain| *gain != OLD_BOOST).map_or(config.station_gain, |gain: f32| gain.clamp(-20.0, 10.0)),
            "station_logo" => config.station_logo = PathBuf::from(value),
            "other_radios" => config.other_radios = only_yes,
            "auto_headphones" => config.auto_headphones = unless_no,
            "widget" => config.widget = unless_no,
            "phone" => config.phone = unless_no,
            "phone_car" | "phone_foot" => match Place::read(value) {
                Some(place) if name == "phone_car" => config.phone_car = place,
                Some(place) => config.phone_foot = place,
                None => unknown.push(format!("{name} = {value}")),
            },
            "phone_card" => config.phone_card = only_yes,
            "phone_track" => config.phone_track = unless_no,
            "phone_hold" => {
                config.phone_hold = match lower.as_str() {
                    "all" => Hold::All,
                    "keys" => Hold::Keys,
                    "press" => Hold::Press,
                    "none" => Hold::Nothing,
                    _ => Hold::Auto,
                }
            }
            "phone_guard" => config.phone_guard = unless_no,
            "phone_disable" => config.phone_disable = only_yes,
            "phone_gauge" => config.phone_gauge = only_yes,
            "phone_inside" => config.phone_inside = unless_no,
            "phone_poke" => {
                let parts: Vec<u64> = value.split(':').filter_map(|part| u64::from_str_radix(part.trim(), 16).ok()).collect();
                config.phone_poke = match parts[..] {
                    [name, at, size, what] => [name, at, size, what, 0],
                    [name, at, size, what, inner] => [name, at, size, what, inner + 1],
                    _ => [0; 5],
                };
            }
            "phone_prompts" => config.phone_prompts = unless_no,
            "phone_hide" => config.phone_hide = value.parse().unwrap_or(crate::inside::AS_IT_COMES),
            "phone_top" => config.phone_top = value.parse().ok().map_or(54, |top: i32| top.clamp(0, 200)),
            "phone_trace" => config.phone_trace = only_yes,
            "phone_lead" => config.phone_lead = value.parse().ok().map_or(config.phone_lead, |lead: f32| lead.clamp(-1.0, 3.0)),
            "phone_fade" => config.phone_fade = value.parse().ok().map_or(config.phone_fade, |fade: f32| fade.clamp(0.0, 10.0)),
            "phone_order" => config.phone_order = value.parse().ok().map_or(config.phone_order, |order: i32| order.clamp(-1, 11)),
            "phone_rt" => config.phone_rt = value.parse().unwrap_or(0),
            "phone_pane" => match Pane::read(value) {
                Some(pane) => config.phone_pane = pane,
                None => unknown.push(format!("{name} = {value}")),
            },
            "demo" => config.demo = only_yes,
            "debug" => config.debug = only_yes,
            _ => unknown.push(line.to_string()),
        }
    }
    (config, unknown)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn written_ini_parses_back_identically() {
        let config = Config {
            play_pause: keys::SPACE,
            volume: -3.5,
            subtitles: false,
            subtitles_folder: "D:\\Subtitles".into(),
            debug: true,
            speaker: "Host".into(),
            speaker_always: false,
            speaker_color: "TEAL".into(),
            enabled: false,
            station_name: "YT Music".into(),
            station_volume: 60,
            station_gain: -2.5,
            other_radios: true,
            auto_headphones: false,
            widget: false,
            station_logo: "D:\\Art\\ytm.png".into(),
            demo: true,
            phone: false,
            phone_car: Place { x: 0.7, y: 0.5, w: 0.2, h: 0.6, turn: -2.5 },
            phone_foot: Place { turn: 12.0, ..Place::FOOT },
            phone_card: true,
            phone_track: false,
            phone_pane: Pane { middle: [0.0, 0.004, 0.01], right: [0.035, 0.0, 0.0], up: [0.0, 0.0, 0.07] },
            ..Config::default()
        };
        assert_eq!(parse(&config.write()), (config, Vec::new()));
        assert_eq!(parse(&Config::default().write()), (Config::default(), Vec::new()));
    }
}
