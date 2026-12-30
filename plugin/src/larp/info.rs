use std::ffi::{CString, c_char};
use std::path::Path;

use super::memory::{allocate, game, image, matches, read, read_all, write, write_all};
use crate::{logo, vicehook};

type TextureFind = extern "system" fn(u64) -> u64;
type PoolLoad = extern "system" fn(*const c_char) -> u8;

const TABLE: u64 = 0x8;
const COUNT: u64 = 0x10;
const ENTRY_WORDS: usize = 6;

const TEXTURE_FIND: u64 = 0x04F6_6AC0;
const TEXTURE_FIND_PROLOGUE: [u8; 14] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x80, 0x3d];
const POOL_LOAD: u64 = 0x03BD_D340;
const POOL_LOAD_PROLOGUE: [u8; 19] = [0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53, 0x48, 0x81, 0xec, 0x88, 0x02, 0x00, 0x00];
const POOL_DEVICE: u64 = 0x09C3_E068;
const POOL_COUNT: u64 = 0x0929_CF18;
const POOLS_MAX: u32 = 240;
const POOL_PATH_MAX: usize = 0xFB;

/// Puts `entries` among the tiles in place of `ours`: right after the tile of the station `after`, else last.
pub fn set(manager: u64, ours: &[u32], entries: &[(u32, u32, Option<u64>)], after: Option<u32>) -> bool {
    let Some((table, count)) = table(manager) else {
        return false;
    };
    let Some(known) = read_all::<[u32; ENTRY_WORDS]>(table, count) else {
        return false;
    };
    let mut all: Vec<[u32; ENTRY_WORDS]> = known.iter().copied().filter(|entry| !ours.contains(&entry[0])).collect();
    let at = after.and_then(|after| all.iter().position(|entry| entry[0] == after)).map_or(all.len(), |at| at + 1);
    all.splice(at..at, entries.iter().map(|(station, label, logo)| {
        let logo = logo.and_then(shown).unwrap_or(0);
        [*station, *label, logo as u32, (logo >> 32) as u32, 0, 0]
    }));
    if all == known {
        return true;
    }
    let Some(ours) = allocate((all.len() + 1) * size_of::<[u32; ENTRY_WORDS]>()) else {
        return false;
    };
    let size = all.len() as u16;
    write_all(ours, &all) && write(manager + TABLE, ours) && write_all(manager + COUNT, &[size, size])
}

#[derive(Clone, Copy, PartialEq)]
pub enum LogoLoad {
    Loaded,
    NotReady,
    Failed,
}

pub fn load_logo(key: u64, pool: &Path) -> LogoLoad {
    if !matches(image(TEXTURE_FIND), &TEXTURE_FIND_PROLOGUE) || !matches(image(POOL_LOAD), &POOL_LOAD_PROLOGUE) {
        return LogoLoad::Failed;
    }
    if is_loaded(logo::texture(key)) {
        return LogoLoad::Loaded;
    }
    let (Some(count), Some(1u64..)) = (read::<u32>(image(POOL_COUNT)), read(image(POOL_DEVICE))) else {
        return LogoLoad::NotReady;
    };
    if count >= POOLS_MAX {
        vicehook::log("the game holds no more logos: restart the game to see the new ones");
        return LogoLoad::Failed;
    }
    let Some(path) = pool.to_str().filter(|path| path.len() < POOL_PATH_MAX && pool.is_file()).and_then(|path| CString::new(path).ok()) else {
        return LogoLoad::Failed;
    };
    let load: PoolLoad = game(POOL_LOAD);
    if load(path.as_ptr()) != 0 && is_loaded(logo::texture(key)) {
        return LogoLoad::Loaded;
    }
    // larp-more-better 0.9 loads no pool file of ours: the logo goes in the way the panel's pictures do.
    let given = logo::picture(pool, key).and_then(|pixels| super::vise::picture(&logo::texture_name(key), logo::SIZE, logo::SIZE, &pixels));
    let Some(texture) = given else {
        vicehook::log(&format!("the game did not take the logo {key:016x}"));
        return LogoLoad::Failed;
    };
    vicehook::log(&format!("the logo {key:016x} went in through VISE (as {texture:016x}, found by the game: {})", is_loaded(texture)));
    GIVEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).push((key, texture));
    LogoLoad::Loaded
}

/// The logos the game's own loader refused and VISE took: the logo, and the picture it is now.
static GIVEN: std::sync::Mutex<Vec<(u64, u64)>> = std::sync::Mutex::new(Vec::new());

/// The picture the game shows for this logo, if it holds one.
fn shown(key: u64) -> Option<u64> {
    let given = GIVEN.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).iter().find(|given| given.0 == key).map(|given| given.1);
    given.or_else(|| Some(logo::texture(key)).filter(|texture| is_loaded(*texture)))
}

pub fn is_loaded(texture: u64) -> bool {
    if !matches(image(TEXTURE_FIND), &TEXTURE_FIND_PROLOGUE) {
        return false;
    }
    let find: TextureFind = game(TEXTURE_FIND);
    find(texture) != 0
}

pub fn describe(manager: u64) -> Vec<String> {
    let Some((table, count)) = table(manager) else {
        return vec!["no tile table".to_string()];
    };
    let entries = read_all::<[u32; ENTRY_WORDS]>(table, count).unwrap_or_default();
    let mut lines = vec![format!("tile table {table:x}: {count} tiles")];
    lines.extend(entries.iter().enumerate().map(|(at, entry)| format!("tile {at:3}: {}", entry.map(|word| format!("{word:08x}")).join(" "))));
    lines
}

fn table(manager: u64) -> Option<(u64, usize)> {
    let table = read(manager + TABLE).filter(|table| *table != 0u64)?;
    Some((table, usize::from(read::<u16>(manager + COUNT)?)))
}
