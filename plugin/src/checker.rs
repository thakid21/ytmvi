//! Reads live game and YouTube Music Premium diagnostics for the "Is it working?" page.

use std::time::{Duration, Instant};

use crate::check::{self, Facts, Headphones, Line, Sounds, State, Version};
use crate::larp::{self, ears::Ears};
use crate::library::Library;
use crate::sound::Sound;
use crate::{vicehook, ytmusic};

const WARDROBE_EVERY: Duration = Duration::from_secs(5);
const PATIENCE: Duration = Duration::from_secs(4);

pub struct Station<'a> {
    pub sound: &'a Sound,
    pub library: &'a Library,
    pub tuned: bool,
    pub demo: bool,
}

#[derive(Default)]
pub struct Checker {
    version: Option<Version>,
    headphones: Option<Headphones>,
    looked_at: Option<Instant>,
    took: Duration,
    unheard: Option<Instant>,
    said: Option<Vec<(State, String)>>,
}

impl Checker {
    pub fn lines(&mut self, station: &Station, take: &str, open: bool, now: Instant) -> Vec<Line> {
        if self.version.is_none() {
            self.version = version(larp::build(), larp::subtitle::available());
        }
        if self.looked_at.is_none_or(|at| now.duration_since(at) >= WARDROBE_EVERY) {
            self.looked_at = Some(now);
            self.headphones = larp::ears::known().map(|ears| match ears {
                Ears::Without => Headphones::NoneOwned,
                Ears::Off => Headphones::Off,
                Ears::On => Headphones::On,
            });
            self.took = now.elapsed();
        }
        let playing = station.sound.now();
        let (asked, sounding) = station.sound.hearing();
        let sounds = self.sounds(
            &Heard {
                picked: !playing.uri.is_empty(),
                paused: playing.paused,
                asked: station.tuned && asked,
                sounding: station.tuned && sounding,
            },
            now,
        );
        let facts = Facts {
            version: self.version,
            vise: Some(larp::vise_answers()),
            has_browser: ytmusic::browser().is_some(),
            signed_in: station.sound.tube().signed_in(),
            answered: station.library.answered(),
            headphones: self.headphones,
            sounds,
            demo: station.demo,
        };
        let lines = check::lines(&facts, take).to_vec();
        self.tell(&lines, open);
        lines
    }

    fn sounds(&mut self, heard: &Heard, now: Instant) -> Sounds {
        let should = heard.picked && !heard.paused && !heard.sounding;
        self.unheard = if should { self.unheard.or(Some(now)) } else { None };
        match self.unheard {
            _ if !heard.picked => Sounds::NothingPicked,
            _ if heard.paused => Sounds::Paused,
            None => Sounds::Flows,
            Some(since) if now.duration_since(since) < PATIENCE => Sounds::Waiting,
            _ if heard.asked => Sounds::Silent,
            _ => Sounds::NotAsked,
        }
    }

    fn tell(&mut self, lines: &[Line], open: bool) {
        if !open {
            self.said = None;
            return;
        }
        let said: Vec<(State, String)> = lines.iter().map(|line| (line.state, line.value.clone())).collect();
        if self.said.as_ref() != Some(&said) {
            let words: Vec<String> = lines.iter().zip(&said).map(|(line, (state, value))| format!("{}: {state:?} ({value})", line.title)).collect();
            vicehook::log(&format!("is it working: {}; wardrobe read in {:.1} ms", words.join("; "), self.took.as_secs_f64() * 1000.0));
            self.said = Some(said);
        }
    }
}

struct Heard {
    picked: bool,
    paused: bool,
    asked: bool,
    sounding: bool,
}

fn version(build: Option<u32>, whole: bool) -> Option<Version> {
    build.map(|build| if build == larp::BUILD { Version::Ours } else { Version::Other { whole } })
}
