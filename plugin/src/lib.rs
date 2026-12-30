//! YTMVI — YouTube Music Premium on GTA VI's native car radio and on-foot headphones.
//!
//! Clean AGPL-3.0-only fork of AuxVI (https://github.com/MenfaMAN/auxvi) with game hooks originally
//! from ViceRadio by EmberReD (https://git.gtahub.st/EmberReD/viceradio).
//!
//! Zero external DX12 overlays: the radio UI, Driving widget and in-game phone app are painted as
//! native game textures/sprites so DLSS/FSR Frame Generation remains active (`enable_overlay = false`,
//! `frame_gen_compat = safe` in `vise.ini`).

pub mod app;
pub mod audio;
pub mod browse;
pub mod brush;
pub mod check;
pub mod clipboard;
pub mod covers;
pub mod cues;
pub mod demo;
pub mod desktop;
pub mod even;
pub mod glass;
pub mod grid;
pub mod hold;
pub mod inside;
pub mod kept;
pub mod library;
pub mod limit;
pub mod lyrics;
pub mod mem;
pub mod menu;
pub mod model;
pub mod modes;
pub mod paint;
pub mod prefs;
pub mod queue;
pub mod screen;
pub mod search;
pub mod sony;
pub mod sound;
pub mod stay;
pub mod subtitles;
pub mod tap;
pub mod tube;
pub mod viseplugin;
pub mod ytmusic;

mod car;
mod checker;
mod chord;
mod config;
#[allow(dead_code)]
mod folder;
mod guard;
mod keys;
#[allow(dead_code)]
mod larp;
mod listen;
#[allow(dead_code)]
mod logo;
#[cfg(feature = "robot")]
mod perf;
mod phone;
mod plugin;
mod rest;
#[cfg(feature = "robot")]
mod robot;
#[allow(dead_code)]
mod vicehook;
