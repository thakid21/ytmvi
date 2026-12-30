//! The game's own stack of small windows over the map: the next turn, the car's name and state, the district. The game
//! lays them out itself, each on top of the one below. Ours stand between them and the map: every popup asks for its
//! place each frame it is shown (`place`), and once a frame (`settle`) the game is told how much room they take
//! together. The game moves its own windows up by that and back down after; nothing of them is drawn or changed here.
//!
//! The room is the space the game's map keeps above itself in that stack. The parts are found by their names from the
//! top of the game's layout, and looked at again each frame: where they are not as known, there is no place.

use std::sync::Mutex;
use std::time::Instant;

use super::memory;
use crate::vicehook;

/// The top of the game's layout, and the names from there down to the map: ..., the stack, the map in it.
const TOP: u64 = 0x74E_40B0;
const PATH: [u32; 6] = [0x51D1_2F6E, 0x86E0_2469, 0xA08A_1439, 0x86CC_A9A7, 0xDADF_2726, 0x3B21_4A1B];
/// `(part)`: it and what it lies in are to be measured again; and `(part, what)`: this of it has changed. The game calls
/// the two in this order when one of its windows changes its size.
const MEASURE: (u64, [u8; 8]) = (0x66_A450, [0x56, 0x48, 0x83, 0xec, 0x20, 0x48, 0x89, 0xce]);
const CHANGED: (u64, [u8; 8]) = (0x76_C100, [0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0x8b]);
const ITS_SIZE: u32 = 0x600;
/// Of a part: its margins (left, top, right, bottom), its name, the size it wants, where it is, and those in it.
const MARGINS: u64 = 0x30;
const NAME: u64 = 0x84;
const WANTS: u64 = 0x98;
const IS_AT: u64 = 0x120;
const COUNT: u64 = 0x16C;
const PARTS: u64 = 0x170;
const MOST_PARTS: u32 = 64;
/// The marks on the map's edge stand out of it by this much: the map's part is that much larger on every side.
const EDGE: f32 = 80.0;
/// The layout is this tall, whatever the screen: two for each of the 1080 the sprites are laid out on.
const TALL: f32 = 2160.0;
const TO_LAYOUT: f32 = 2.0;
/// Between two windows of the stack, on 1080.
const GAP: f32 = 8.0;
/// How fast the room grows and shrinks, on 1080 a second.
const PACE: f32 = 500.0;
const LOOK_AGAIN: f32 = 1.0;

static STACK: Mutex<Stack> = Mutex::new(Stack { popups: Vec::new(), room: 0.0, told: 0.0, map: None, looked: None, settled: None, said: false });

struct Stack {
    /// Those that asked for a place in this frame, the lowest first, and how tall each is.
    popups: Vec<(&'static str, f32)>,
    /// The room as it is now, on its way to what they need; and what the game was last told.
    room: f32,
    told: f32,
    /// The map's part, and the space it keeps above itself without us.
    map: Option<(u64, f32)>,
    looked: Option<Instant>,
    settled: Option<Instant>,
    said: bool,
}

/// A place in the stack for the popup `name`, `tall` high, for this frame: its left edge and its foot on the
/// 1920 x 1080 screen. The first to ask lies on the map, the next on top of it. None where the game's stack is not
/// as known. Script thread only, as `settle`.
pub fn place(name: &'static str, tall: f32) -> Option<[f32; 2]> {
    let mut stack = STACK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let stack = &mut *stack;
    let [left, top] = stack.map_corner()?;
    stack.popups.retain(|(known, _)| *known != name);
    let foot = top - GAP - needed(&stack.popups);
    stack.popups.push((name, tall));
    Some([left, foot])
}

/// Once each frame, after the popups have asked: the game is told the room they need. Those that did not ask are gone.
pub fn settle() {
    let mut stack = STACK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let passed = stack.settled.replace(Instant::now()).map_or(0.0, |at| at.elapsed().as_secs_f32().min(0.1));
    let to = needed(&stack.popups);
    stack.popups.clear();
    stack.room = towards(stack.room, to, PACE * passed);
    let room = stack.room;
    if room != stack.told && stack.tell(room, true) {
        stack.told = stack.room;
    }
}

/// The game gets its map back as it was. From any thread, at the end.
pub fn give_back() {
    let mut stack = STACK.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    if stack.told != 0.0 {
        stack.tell(0.0, false);
        (stack.told, stack.room) = (0.0, 0.0);
    }
}

fn needed(popups: &[(&'static str, f32)]) -> f32 {
    popups.iter().map(|(_, tall)| tall + GAP).sum()
}

fn towards(from: f32, to: f32, step: f32) -> f32 {
    if (to - from).abs() <= step { to } else { from + step.copysign(to - from) }
}

impl Stack {
    fn map_corner(&mut self) -> Option<[f32; 2]> {
        let (map, _) = self.map()?;
        let [x, y] = memory::read::<[f32; 2]>(map + IS_AT)?;
        let [wide, tall] = memory::read::<[f32; 2]>(map + WANTS)?;
        let (left, top) = (x + EDGE, y + EDGE);
        // No map on the screen (it is switched off, or not laid out yet): nothing to stand on.
        (wide > 0.0 && tall > 0.0 && left >= 0.0 && top > TALL / 2.0 && top < TALL).then_some([left / TO_LAYOUT, top / TO_LAYOUT])
    }

    /// The map's part, looked up anew when it is no longer what it was.
    fn map(&mut self) -> Option<(u64, f32)> {
        if let Some((map, _)) = self.map {
            if memory::read::<u32>(map + NAME) == PATH.last().copied() {
                return self.map;
            }
            (self.map, self.told) = (None, 0.0);
        }
        if self.looked.is_some_and(|at| at.elapsed().as_secs_f32() < LOOK_AGAIN) {
            return None;
        }
        self.looked = Some(Instant::now());
        let known = [MEASURE, CHANGED].iter().all(|(at, code)| !matches!(memory::start(memory::image(*at), code), memory::Start::Other(_)));
        self.map = known.then(|| PATH.iter().try_fold(memory::image(TOP), |part, name| inside(part, *name))).flatten().and_then(|map| Some((map, memory::read::<[f32; 4]>(map + MARGINS)?[1])));
        if self.map.is_some() && !std::mem::replace(&mut self.said, true) {
            vicehook::log("the game's stack of windows over the map is found: ours take their place in it");
        }
        self.map
    }

    fn tell(&mut self, room: f32, lay_out: bool) -> bool {
        let Some((map, above)) = self.map() else {
            return false;
        };
        let written = memory::write(map + MARGINS + 4, above + room * TO_LAYOUT);
        if written && lay_out {
            let measure: extern "system" fn(u64) = memory::game(MEASURE.0);
            let changed: extern "system" fn(u64, u32) = memory::game(CHANGED.0);
            measure(map);
            changed(map, ITS_SIZE);
        }
        written
    }
}

/// The part called `name` directly in `part`.
fn inside(part: u64, name: u32) -> Option<u64> {
    let count = memory::read::<u32>(part + COUNT)?.min(MOST_PARTS);
    let parts = memory::read_all::<u64>(memory::read::<u64>(part + PARTS)?, count as usize)?;
    parts.into_iter().find(|one| memory::read::<u32>(one + NAME) == Some(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_room_is_that_of_all_popups_and_it_goes_there_step_by_step() {
        assert_eq!(needed(&[]), 0.0);
        let ten: Vec<(&'static str, f32)> = vec![("one", 44.0); 10];
        assert_eq!((needed(&ten[..1]), needed(&ten)), (52.0, 520.0));
        assert_eq!((towards(0.0, 52.0, 10.0), towards(48.0, 52.0, 10.0), towards(52.0, 0.0, 10.0)), (10.0, 52.0, 42.0));
    }
}
