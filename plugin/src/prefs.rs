//! Live settings (Ajustes en vivo) for the YouTube Music Premium radio station, persisted in
//! `plugins\ytm_radio\ytm-settings.txt` so updates never overwrite user preferences.

use std::path::Path;

use crate::limit::LEVELS;

pub type Color = [u8; 4];

/// Radio gain boost in decibels.
pub const BOOSTS: [(&str, f32); 4] = [("Off", 0.0), ("+3 dB", 3.0), ("+6 dB", 6.0), ("+9 dB", 9.0)];
pub const BOOST: f32 = 6.0;
pub const OLD_BOOST: f32 = 3.0;

/// Panel background opacity.
pub const GLASS: [(&str, u8); 4] = [("Solid", 245), ("Tinted", 205), ("Glass", 150), ("Clear", 100)];

/// Accent colours (YouTube Red is default).
pub const ACCENTS: [(&str, Color); 6] = [
    ("Red", [255, 0, 51, 255]),
    ("White", [236, 236, 236, 255]),
    ("Pink", [255, 110, 180, 255]),
    ("Blue", [70, 160, 255, 255]),
    ("Orange", [255, 150, 30, 255]),
    ("Gold", [245, 200, 40, 255]),
];

/// Subtitle/lyrics line modes.
pub const WORDS: [(&str, bool, bool); 4] = [
    ("Podcasts", true, false),
    ("Podcasts and songs", true, true),
    ("Songs", false, true),
    ("Off", false, false),
];

/// Auto-close timer when using the keyboard.
pub const STAYS: [(&str, Option<u64>); 4] = [
    ("5 s", Some(5)),
    ("10 s", Some(10)),
    ("20 s", Some(20)),
    ("Until closed", None),
];

/// Total live setting rows under the YouTube Music Premium account row.
pub const ROWS: usize = 10;
pub const BOOST_ROW: usize = 0;
pub const EXIT_ROW: usize = 1;
pub const PLAYER_ROW: usize = 2;
pub const HEADPHONES_ROW: usize = 3;
pub const WIDGET_ROW: usize = 4;
pub const PHONE_ROW: usize = 5;
pub const SUBTITLES_ROW: usize = 6;
pub const GLASS_ROW: usize = 7;
pub const COLOUR_ROW: usize = 8;
pub const STAY_ROW: usize = 9;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Prefs {
    /// Which of `BOOSTS`.
    pub boost: usize,
    /// When true, stepping out of the car leaves the car radio playing externally (`other_radios`);
    /// when false, playback pauses on exit (unless auto-headphones hands off on foot).
    pub keep_car_radio: bool,
    /// Which of `limit::LEVELS` (idle browser close timeout).
    pub player: usize,
    /// Auto-equip & tune owned headphones on foot / bikes.
    pub auto_headphones: bool,
    /// Show the minimap Driving widget while driving on YouTube Music.
    pub widget: bool,
    /// Show the YouTube Music app tile on the in-game phone.
    pub phone: bool,
    /// Which of `WORDS`.
    pub words: usize,
    /// Which of `GLASS`.
    pub glass: usize,
    /// Which of `ACCENTS`.
    pub accent: usize,
    /// Which of `STAYS`.
    pub stay: usize,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub title: &'static str,
    pub value: &'static str,
    pub about: &'static str,
    pub colours: bool,
}

impl Prefs {
    pub fn first(subtitles: bool, gain: f32, keep_car_radio: bool, auto_headphones: bool, widget: bool, phone: bool) -> Prefs {
        let boost = (0..BOOSTS.len()).min_by(|a, b| (BOOSTS[*a].1 - gain).abs().total_cmp(&(BOOSTS[*b].1 - gain).abs())).unwrap_or(0);
        Prefs {
            boost,
            keep_car_radio,
            player: 1,
            auto_headphones,
            widget,
            phone,
            words: if subtitles { 0 } else { WORDS.len() - 1 },
            glass: 2,
            accent: 0,
            stay: 1,
        }
    }

    pub fn load(file: &Path, first: Prefs) -> Prefs {
        let mut prefs = first;
        for line in std::fs::read_to_string(file).unwrap_or_default().lines() {
            let Some((name, value)) = line.split_once('=') else {
                continue;
            };
            let value = value.trim();
            let among = |names: &[&str]| names.iter().position(|name| name.eq_ignore_ascii_case(value));
            let is_on = |v: &str| matches!(v.to_ascii_lowercase().as_str(), "on" | "yes" | "true" | "1" | "auto" | "keep car radio");
            match name.trim() {
                "volume_boost" => prefs.boost = among(&BOOSTS.map(|(name, _)| name)).unwrap_or(prefs.boost),
                "on_exit" => prefs.keep_car_radio = is_on(value),
                "player" => prefs.player = among(&LEVELS.each_ref().map(|level| level.name)).unwrap_or(prefs.player),
                "headphones" => prefs.auto_headphones = is_on(value),
                "widget" => prefs.widget = !value.eq_ignore_ascii_case("off"),
                "phone" => prefs.phone = is_on(value),
                "subtitles" => prefs.words = if value.eq_ignore_ascii_case("on") { 0 } else { among(&WORDS.map(|(name, ..)| name)).unwrap_or(prefs.words) },
                "glass" => prefs.glass = among(&GLASS.map(|(name, _)| name)).unwrap_or(prefs.glass),
                "accent" => prefs.accent = among(&ACCENTS.map(|(name, _)| name)).unwrap_or(prefs.accent),
                "stay" => prefs.stay = among(&STAYS.map(|(name, _)| name)).unwrap_or(prefs.stay),
                _ => {}
            }
        }
        prefs
    }

    pub fn save(&self, file: &Path) -> bool {
        let text = format!(
            "volume_boost = {}\non_exit = {}\nplayer = {}\nheadphones = {}\nwidget = {}\nphone = {}\nsubtitles = {}\nglass = {}\naccent = {}\nstay = {}\n",
            BOOSTS[self.boost].0,
            if self.keep_car_radio { "Keep car radio" } else { "Pause on exit" },
            LEVELS[self.player].name,
            if self.auto_headphones { "Auto" } else { "Manual" },
            if self.widget { "On" } else { "Off" },
            if self.phone { "On" } else { "Off" },
            WORDS[self.words].0,
            GLASS[self.glass].0,
            ACCENTS[self.accent].0,
            STAYS[self.stay].0,
        );
        std::fs::write(file, text).is_ok()
    }

    pub fn rows(&self) -> [Row; ROWS] {
        let row = |title, value, about| Row { title, value, about, colours: false };
        [
            row("Volume boost", BOOSTS[self.boost].0, "Makes YouTube Music louder beside the game's own radio stations."),
            row(
                "On vehicle exit",
                if self.keep_car_radio { "Keep car radio" } else { "Pause on exit" },
                if self.keep_car_radio {
                    "Leaving a vehicle keeps its radio playing externally (and other radios tuned to YouTube Music)."
                } else {
                    "Leaving a vehicle pauses playback unless headphones on foot take over."
                },
            ),
            row(
                "CPU & RAM (pause)",
                LEVELS[self.player].name,
                [
                    "Closes hidden player 15 s after pause/exit (saves RAM; next song takes a few seconds).",
                    "Closes hidden player 90 s after pause/exit.",
                    "Keeps hidden player alive 10 min after pause/exit for instant resume.",
                ][self.player],
            ),
            row(
                "Headphones on foot",
                if self.auto_headphones { "Auto" } else { "Manual" },
                if self.auto_headphones {
                    "Automatically equips & tunes owned headphones on foot, on bikes, and when exiting a car."
                } else {
                    "Only plays on foot when you equip your headphones manually."
                },
            ),
            row("Driving widget", if self.widget { "On" } else { "Off" }, "Shows the current track & cover above the minimap while driving."),
            row("Phone app", if self.phone { "On" } else { "Off" }, "Adds the YouTube Music app tile to the in-game phone (live toggle)."),
            row("Subtitles & lyrics", WORDS[self.words].0, "Podcast .srt subtitles and synced song lyrics (via lrclib.net) on the native subtitle line."),
            row("Panel opacity", GLASS[self.glass].0, "How much of the game shows behind the native radio panel."),
            Row { title: "Colour", value: ACCENTS[self.accent].0, about: "Accent colour for active controls and the Driving widget.", colours: true },
            row("Closes by itself", STAYS[self.stay].0, "Keyboard auto-close timeout without a press. On controller it follows D-pad Left."),
        ]
    }

    pub fn step(&mut self, row: usize) -> Option<String> {
        match row {
            BOOST_ROW => self.boost = (self.boost + 1) % BOOSTS.len(),
            EXIT_ROW => self.keep_car_radio = !self.keep_car_radio,
            PLAYER_ROW => self.player = (self.player + 1) % LEVELS.len(),
            HEADPHONES_ROW => self.auto_headphones = !self.auto_headphones,
            WIDGET_ROW => self.widget = !self.widget,
            PHONE_ROW => self.phone = !self.phone,
            SUBTITLES_ROW => self.words = (self.words + 1) % WORDS.len(),
            GLASS_ROW => self.glass = (self.glass + 1) % GLASS.len(),
            COLOUR_ROW => self.accent = (self.accent + 1) % ACCENTS.len(),
            STAY_ROW => self.stay = (self.stay + 1) % STAYS.len(),
            _ => return None,
        }
        let rows = self.rows();
        Some(format!("{}: {}", rows[row].title, rows[row].value))
    }

    pub fn episodes(&self) -> bool {
        WORDS[self.words].1
    }

    pub fn songs(&self) -> bool {
        WORDS[self.words].2
    }

    pub fn gain(&self) -> f32 {
        BOOSTS[self.boost].1
    }

    pub fn ground(&self) -> u8 {
        GLASS[self.glass].1
    }

    pub fn colour(&self) -> Color {
        ACCENTS[self.accent].1
    }

    pub fn stay(&self) -> Option<u64> {
        STAYS[self.stay].1
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_settings_roundtrip_and_cycle_cleanly() {
        let first = Prefs::first(true, BOOST, false, true, true, true);
        assert_eq!(first.gain(), 6.0);
        assert_eq!(first.colour(), [255, 0, 51, 255]);
        assert!(first.auto_headphones && first.widget && first.phone && !first.keep_car_radio);

        let file = std::env::temp_dir().join(format!("ytm-prefs-{}.txt", std::process::id()));
        let _ = std::fs::remove_file(&file);
        assert_eq!(Prefs::load(&file, first), first);

        let mut prefs = first;
        for row in 0..ROWS {
            assert!(prefs.step(row).is_some());
        }
        assert_eq!(prefs.step(ROWS), None);
        assert!(prefs.keep_car_radio && !prefs.auto_headphones && !prefs.widget && !prefs.phone);
        assert!(prefs.save(&file));
        assert_eq!(Prefs::load(&file, first), prefs);
        assert!(prefs.rows().iter().all(|row| row.about.ends_with('.')) && prefs.rows()[COLOUR_ROW].colours);
        let _ = std::fs::remove_file(&file);
    }
}
