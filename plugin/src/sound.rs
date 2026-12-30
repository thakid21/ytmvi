//! Audio router for the YouTube Music Premium station: feeds WASAPI loopback audio from the isolated
//! YouTube Music browser process directly into GTA VI's native car radio / headphones audio engine.

use std::path::PathBuf;
use std::sync::Arc;

use crate::desktop::Desktop;
use crate::model::{App, Now};
use crate::tube::Tube;

pub struct Sound {
    window: Arc<Desktop>,
    tube: Arc<Tube>,
}

impl Sound {
    pub fn new(window: Arc<Desktop>, folder: PathBuf, log: fn(&str)) -> Sound {
        window.want(true);
        let tube = Arc::new(Tube::new(folder, window.clone(), log));
        Sound { window, tube }
    }

    pub fn tube(&self) -> &Arc<Tube> {
        &self.tube
    }

    pub fn window(&self) -> &Arc<Desktop> {
        &self.window
    }

    pub fn from(&self) -> App {
        App::NotUsed
    }

    /// Called by the game's audio thread (`fill_in`). Never blocks.
    pub fn fill(&self, out: &mut [i16], own: bool) {
        self.window.fill(out, own);
    }

    pub fn now(&self) -> Now {
        self.tube.now()
    }

    /// Whether the game's radio asks for audio, and whether non-silence is flowing.
    pub fn hearing(&self) -> (bool, bool) {
        self.window.hearing()
    }

    pub fn toggle_pause(&self) -> bool {
        self.tube.toggle_pause()
    }

    pub fn skip(&self, forward: bool) {
        self.tube.skip(forward);
    }

    pub fn seek_by(&self, seconds: f64) -> bool {
        self.tube.seek_by(seconds)
    }

    pub fn step_volume(&self, up: bool) -> u32 {
        self.window.step_volume(up)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_routes_directly_to_youtube_music_window() {
        let folder = std::env::temp_dir().join(format!("ytm-sound-test-{}", std::process::id()));
        let window = Arc::new(Desktop::new(folder.join(crate::ytmusic::NOTE), 80, |_| {}));
        let sound = Sound::new(window, folder, |_| {});
        assert_eq!((sound.from(), sound.now().volume, sound.step_volume(true)), (App::NotUsed, 80, 88));
        assert!(!sound.seek_by(5.0) && sound.toggle_pause());
        let mut out = [7i16; 4];
        sound.fill(&mut out, true);
        assert_eq!((out, sound.now().heard), ([0; 4], true));
    }
}
