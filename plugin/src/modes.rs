//! Shuffle and repeat state for YouTube Music playback and UI controls.

use crate::browse::{Asked, Browser, Key};
use crate::model::DEVICE_TILES;

pub const SHUFFLE: usize = 0;
pub const REPEAT: usize = 1;
pub const DEVICES: usize = 2;
pub const CHIPS: usize = 3;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Repeat {
    #[default]
    Off,
    All,
    One,
}

impl Repeat {
    pub fn next(self) -> Repeat {
        match self {
            Repeat::Off => Repeat::All,
            Repeat::All => Repeat::One,
            Repeat::One => Repeat::Off,
        }
    }

    pub fn words(self) -> &'static str {
        match self {
            Repeat::Off => "Repeat",
            Repeat::All => "Repeat all",
            Repeat::One => "Repeat one",
        }
    }

    pub fn said(self) -> &'static str {
        if self == Repeat::Off { "Repeat off" } else { self.words() }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Modes {
    pub shuffle: bool,
    pub repeat: Repeat,
    pub can_shuffle: bool,
    pub can_repeat: bool,
}

pub fn press(browser: &mut Browser, key: Key) -> Option<Asked> {
    if let Some(at) = browser.device {
        let last = browser.devices.saturating_sub(1).min(DEVICE_TILES - 1);
        let at = at.min(last);
        match key {
            Key::Previous => browser.device = Some(at.saturating_sub(1)),
            Key::Next => browser.device = Some((at + 1).min(last)),
            Key::Take if browser.devices > 0 => return Some(Asked::Device(at)),
            Key::Take => {}
            Key::Back => browser.device = None,
        }
        return Some(Asked::Nothing);
    }
    match (browser.chip, key) {
        (Some(_), Key::Back) => {
            (browser.chip, browser.on_now) = (None, true);
            None
        }
        (Some(chip), Key::Previous) => {
            browser.chip = Some(chip.saturating_sub(1));
            Some(Asked::Nothing)
        }
        (Some(chip), Key::Next) if chip + 1 < CHIPS => {
            browser.chip = Some(chip + 1);
            Some(Asked::Nothing)
        }
        (Some(_), Key::Next) => {
            (browser.chip, browser.on_now) = (None, true);
            Some(Asked::Nothing)
        }
        (Some(DEVICES), Key::Take) => {
            browser.device = Some(0);
            Some(Asked::Nothing)
        }
        (Some(chip), Key::Take) => Some(Asked::Chip(chip)),
        (None, Key::Previous) if browser.on_now => {
            (browser.chip, browser.on_now) = (Some(CHIPS - 1), false);
            Some(Asked::Nothing)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn repeat_cycles_cleanly() {
        assert_eq!((Repeat::Off.next(), Repeat::All.next(), Repeat::One.next()), (Repeat::All, Repeat::One, Repeat::Off));
        assert_eq!((Repeat::Off.said(), Repeat::One.said(), Repeat::Off.words()), ("Repeat off", "Repeat one", "Repeat"));
    }
}
