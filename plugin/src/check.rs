//! "Is it working?" diagnostics page inside the Settings tab, tailored to YouTube Music Premium.

use crate::browse::{Asked, Browser, Key, SETTINGS};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum At {
    #[default]
    Elsewhere,
    Chip,
    Page,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Good,
    ToDo,
    NotKnown,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub title: &'static str,
    pub state: State,
    pub value: String,
    pub about: String,
}

pub const LINES: usize = 6;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Version {
    Ours,
    Other { whole: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Headphones {
    NoneOwned,
    Off,
    On,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sounds {
    Flows,
    NothingPicked,
    Paused,
    Waiting,
    NotAsked,
    Silent,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    pub version: Option<Version>,
    pub vise: Option<bool>,
    pub has_browser: bool,
    pub signed_in: bool,
    pub answered: Option<bool>,
    pub headphones: Option<Headphones>,
    pub sounds: Sounds,
    pub demo: bool,
}

const NOT_KNOWN: &str = "Not known yet";

fn line(title: &'static str, state: State, value: impl Into<String>, about: impl Into<String>) -> Line {
    Line { title, state, value: value.into(), about: about.into() }
}

pub fn lines(facts: &Facts, take: &str) -> [Line; LINES] {
    [version(facts), vise(facts), player(facts), account(facts, take), headphones(facts), sounds(facts)]
}

fn version(facts: &Facts) -> Line {
    let (state, value, about) = match facts.version {
        Some(Version::Ours) => (State::Good, "1.0.2.1", "The GTA VI build YTMVI is built for."),
        Some(Version::Other { whole: true }) => (State::NotKnown, "Another version", "YTMVI targets 1.0.2.1. Hooks were found, but this build is untested."),
        Some(Version::Other { whole: false }) => (State::ToDo, "Another version", "Use build 1.0.2.1 of the game: required hooks are missing."),
        None => (State::NotKnown, NOT_KNOWN, "The game's version could not be read."),
    };
    line("Game version", state, value, about)
}

fn vise(facts: &Facts) -> Line {
    let (state, value, about) = match facts.vise {
        Some(true) => (State::Good, "Working", "VISE loader 1.1.0+ active (no overlay needed; DLSS Frame Gen safe)."),
        Some(false) => (State::ToDo, "Not answering", "Install VISE runner bundle 1.1.0+ beside vodka-continued.exe."),
        None => (State::NotKnown, NOT_KNOWN, "The VISE loader YTMVI runs under."),
    };
    line("VISE loader", state, value, about)
}

fn player(facts: &Facts) -> Line {
    let (state, value, about) = if facts.demo {
        (State::NotKnown, "Demo mode", "Offline demo mode does not launch the browser player.")
    } else if facts.has_browser {
        (State::Good, "Ready", "Isolated Edge/Chrome YouTube IFrame player (no CDP during playback -> no 1-min cutoff).")
    } else {
        (State::ToDo, "No browser found", "Install Microsoft Edge or Google Chrome on this PC.")
    };
    line("YouTube player", state, value, about)
}

fn account(facts: &Facts, take: &str) -> Line {
    let (state, value, about) = match (facts.signed_in, facts.answered) {
        _ if facts.demo => (State::NotKnown, "Demo mode".to_string(), "Using offline demo library.".to_string()),
        (false, _) => (State::ToDo, "Not signed in".to_string(), format!("Go back and press {take} on YouTube Music Premium to sign in once.")),
        (true, Some(false)) => (State::ToDo, "Did not answer".to_string(), "Check your internet connection or sign in again on the first row.".to_string()),
        (true, None) => (State::NotKnown, "Signed in".to_string(), "Waiting for YouTube Music to answer with your library.".to_string()),
        (true, Some(true)) => (State::Good, "Signed in".to_string(), "Your Premium library, private playlists, Liked Songs & mixes are loaded.".to_string()),
    };
    line("Premium account", state, value, about)
}

fn headphones(facts: &Facts) -> Line {
    let (state, value, about) = match facts.headphones {
        Some(Headphones::On) => (State::Good, "On", "Audio routes to your headphones on foot and on rides without a radio."),
        Some(Headphones::Off) => (State::Good, "Owned", "Ready for on-foot playback (auto-equips when Headphones on foot is Auto)."),
        Some(Headphones::NoneOwned) => (State::ToDo, "None owned", "Buy Clef headphones/earbuds at an Electronics shop for on-foot audio."),
        None => (State::NotKnown, NOT_KNOWN, "Could not read wardrobe yet."),
    };
    line("Headphones", state, value, about)
}

fn sounds(facts: &Facts) -> Line {
    let (state, value, about) = match &facts.sounds {
        _ if facts.demo => (State::NotKnown, "Demo mode", "Demo mode plays no audio."),
        Sounds::Flows => (State::Good, "Flowing", "Audio is routing cleanly through the game's native radio engine."),
        Sounds::NothingPicked => (State::NotKnown, NOT_KNOWN, "Nothing is playing yet. Pick a song to verify audio."),
        Sounds::Paused => (State::NotKnown, NOT_KNOWN, "Playback is paused. Resume to verify audio."),
        Sounds::Waiting => (State::NotKnown, NOT_KNOWN, "Starting playback. One moment."),
        Sounds::NotAsked => (State::ToDo, "Not heard in game", "Tune the vehicle radio or headphones to YouTube Music."),
        Sounds::Silent => (State::ToDo, "Only silence", "No sound arrived from the isolated browser. Try skipping or restarting the game."),
    };
    line("Sound", state, value, about)
}

pub fn worst(lines: &[Line]) -> State {
    let any = |state: State| lines.iter().any(|line| line.state == state);
    if any(State::ToDo) {
        State::ToDo
    } else if lines.is_empty() || any(State::NotKnown) {
        State::NotKnown
    } else {
        State::Good
    }
}

pub fn summary(lines: &[Line]) -> String {
    let count = |state: State| lines.iter().filter(|line| line.state == state).count();
    let unknown = match count(State::NotKnown) {
        0 => String::new(),
        1 => "1 is not known yet".to_string(),
        more => format!("{more} are not known yet"),
    };
    match (count(State::ToDo), unknown.is_empty()) {
        (0, true) if !lines.is_empty() => "Everything YTMVI needs is ready.".to_string(),
        (0, true) => "Nothing was checked yet.".to_string(),
        (0, false) => format!("Nothing to do. {unknown}."),
        (1, true) => "1 thing to do, in red.".to_string(),
        (1, false) => format!("1 thing to do, in red. {unknown}."),
        (more, true) => format!("{more} things to do, in red."),
        (more, false) => format!("{more} things to do, in red. {unknown}."),
    }
}

pub fn to_chip(browser: &mut Browser) {
    if browser.tab == SETTINGS {
        (browser.on_now, browser.tabs, browser.chip, browser.check) = (false, false, None, At::Chip);
    }
}

pub fn press(browser: &mut Browser, key: Key) -> Option<Asked> {
    browser.check = match (browser.check, key) {
        (At::Elsewhere, _) => return None,
        (At::Chip, Key::Take) => At::Page,
        (At::Page, Key::Take | Key::Back) => At::Chip,
        (at, _) => at,
    };
    Some(Asked::Nothing)
}

pub fn back(browser: &mut Browser) -> bool {
    let open = browser.check == At::Page;
    if open {
        browser.check = At::Chip;
    }
    open
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all_well() -> Facts {
        Facts { version: Some(Version::Ours), vise: Some(true), has_browser: true, signed_in: true, answered: Some(true), headphones: Some(Headphones::On), sounds: Sounds::Flows, demo: false }
    }

    #[test]
    fn all_green_reports_ready() {
        let out = lines(&all_well(), "A");
        assert_eq!(worst(&out), State::Good);
        assert_eq!(summary(&out), "Everything YTMVI needs is ready.");
    }

    #[test]
    fn missing_sign_in_is_flagged() {
        let out = lines(&Facts { signed_in: false, ..all_well() }, "Enter");
        assert_eq!(worst(&out), State::ToDo);
        assert!(out[3].about.contains("press Enter"));
    }
}
