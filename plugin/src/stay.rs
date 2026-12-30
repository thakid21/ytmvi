//! When the panel under the radio menu is on screen, and what the D-pad, A and B do in it. All of it is told
//! here from presses and times alone, so that it is tried without the game (the tests replay a drive).
//!
//! With the radio menu held open on the station the panel shows under it, to be looked at: `Peek`. Let the
//! menu's button go and it is gone, after the moment a thumb needs to come from Left to Down. Down, into the
//! panel, goes in: `Inside`. There the D-pad moves, A takes, B goes back one step: out of what is opened, up to
//! the row of kinds, and from there out of the panel; B kept down leaves from anywhere. The game's radio menu
//! stays open all the while, with the world slowed behind it: the game is told that its button is still held
//! and is not told of the D-pad, A and B (`hold`). The panel goes by itself after a song was picked, after a time
//! without a press, and when the station, the car or the game's own screen changes.
//!
//! That is a keyboard's way. On a pad the listener holds D-pad Left the whole time (`holding`), as the game's
//! own radio menu wants it, and lets go of it to be rid of all of it. The left thumb being there, the right
//! stick moves: down goes in, on to the first thing of the page, then it moves in four directions; LB and RB
//! turn to the kind before and after; A takes, B goes back and, with nothing opened, gives the stick back to the
//! radio menu. X pauses, Y is the next track and kept down the previous one, B with LT or RT the volume: these
//! three also while the menu is only held open. A thumb that rolls over the D-pad moves too, and has not let go.

use std::time::{Duration, Instant};

use crate::browse::{Browser, Place};
use crate::grid::{self, Way};
use crate::hold::{self, Stick, Told};
use crate::keys;
use crate::library::Library;
use crate::search::Typed;

/// The keys kept from the game while the listener is in the panel: the arrows (the D-pad on a keyboard),
/// Enter (A) and Backspace (B). The pad's own D-pad, A and B are kept from it with them.
pub const KEYS: [u32; 6] = [keys::LEFT, keys::UP, keys::RIGHT, keys::DOWN, keys::ENTER, BACKSPACE];
pub const BACKSPACE: u32 = 0x08;
/// The menu's button down this long is the menu held open; a tap of it shows nothing.
pub const HOLD: Duration = Duration::from_millis(180);
/// The menu's button let go: the panel fades for this long, and Down still goes in.
pub const GRACE: Duration = Duration::from_millis(500);
/// On a pad, in the panel: the D-pad not touched for this long is Left let go. Less is a thumb that slipped.
pub const SLIP: Duration = Duration::from_millis(300);
/// On a pad, in the panel: A or B down this long is held for what the stick does with it; before that the
/// stick is already on its way to the next thing, and the button was a press.
const MODIFIER: Duration = Duration::from_millis(220);
/// Something was picked to play: the panel goes this long after, unless another button is pressed.
pub const AFTER_PLAY: Duration = Duration::from_millis(2500);
/// B kept down this long leaves the panel from wherever the listener is.
pub const CLOSE_HOLD: Duration = Duration::from_millis(700);
/// Left kept down this long in the panel is the hold that opens the game's radio menu: it is given back.
pub const HAND_BACK: Duration = Duration::from_millis(600);
/// A direction pressed this long before A or B, and still down, was meant with that button.
pub const TOGETHER: Duration = crate::chord::TOGETHER;
/// A direction kept down moves on after this long, and then this often. (Not Left: see `HAND_BACK`.)
const REPEAT_AFTER: Duration = Duration::from_millis(400);
const REPEAT_EVERY: Duration = Duration::from_millis(110);
/// A kept down this long on a song adds it to the queue.
const LONG: Duration = Duration::from_millis(600);
/// No frame of the game for this long: it stood still. Its pause menu was open, or a shader was compiled in play.
const STOOD_STILL: Duration = Duration::from_millis(500);
/// B held this long over a trigger that was down before it: the volume is meant, not a step back while driving.
const TAKE_OVER: Duration = Duration::from_millis(300);
/// Two presses of Y within this time are one asking for the previous track.
const TWICE: Duration = Duration::from_millis(350);
/// Y and a trigger kept down move on in the song this often. Slower than the volume: each is a step of seconds, and a
/// player told more often answers late.
const SEEK_EVERY: Duration = Duration::from_millis(500);
/// How much of the panel is left at the end of its fading.
const FADED: f32 = 0.2;

/// What was pressed: a direction of the D-pad, A, or B.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Button {
    Move(Way),
    Take,
    Back,
}

/// The button a key of this frame is, if any. `pad`: the press came from a pad, whose B the loader
/// names as Escape; a keyboard's Escape is the game's own.
pub fn button(key: u32, pad: bool) -> Option<Button> {
    match key {
        keys::LEFT => Some(Button::Move(Way::Left)),
        keys::RIGHT => Some(Button::Move(Way::Right)),
        keys::UP => Some(Button::Move(Way::Up)),
        keys::DOWN => Some(Button::Move(Way::Down)),
        keys::STICK_LEFT => Some(Button::Move(Way::Left)),
        keys::STICK_RIGHT => Some(Button::Move(Way::Right)),
        keys::STICK_UP => Some(Button::Move(Way::Up)),
        keys::STICK_DOWN => Some(Button::Move(Way::Down)),
        keys::ENTER => Some(Button::Take),
        BACKSPACE => Some(Button::Back),
        keys::ESCAPE if pad => Some(Button::Back),
        _ => None,
    }
}

/// Whether `button` is down, given which keys are.
pub fn is_down(button: Button, down: impl Fn(u32) -> bool) -> bool {
    match button {
        Button::Move(Way::Left) => down(keys::LEFT),
        Button::Move(Way::Right) => down(keys::RIGHT),
        Button::Move(Way::Up) => down(keys::UP),
        Button::Move(Way::Down) => down(keys::DOWN),
        Button::Take => down(keys::ENTER),
        Button::Back => down(BACKSPACE) || down(keys::ESCAPE),
    }
}

/// The right stick's key for a direction.
fn stick(way: Way) -> u32 {
    match way {
        Way::Up => keys::STICK_UP,
        Way::Down => keys::STICK_DOWN,
        Way::Left => keys::STICK_LEFT,
        Way::Right => keys::STICK_RIGHT,
    }
}

/// What the presses come to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Did {
    Move(Way),
    /// The move of a moment ago was meant with the button that followed it: it is taken back.
    Unmove,
    Take,
    Back,
    /// B kept down: out of the panel.
    Close,
    /// A kept down: the song the listener is on is to be queued.
    Queue,
    /// The next (true) or the previous track; louder (true) or quieter.
    Track(bool),
    Volume(bool),
    /// Left was kept down: the listener wants the game's radio menu.
    HandBack,
}

/// The D-pad, A and B inside the panel. A and B count when they are let go, so that either can be held with
/// a direction; which of the two lands first does not matter.
#[derive(Default)]
pub struct Pad {
    /// A (false) or B while it is held, whether it was used with a direction, and since when.
    held: Option<(bool, bool, Instant)>,
    /// The direction last pressed alone, and when.
    moved: Option<(Way, Instant)>,
    /// A direction kept down, and when it next moves on.
    repeat: Option<(Way, Instant)>,
    /// Left pressed alone and still down, since when.
    left: Option<Instant>,
    /// The moves are the right stick's, the left thumb holding the menu open: Left is a direction like the
    /// others, and A or B right after a push is a press of its own.
    holding: bool,
    /// RT (true) or LT pulled while B was held, and when it next turns the volume. Until it is let go it is the
    /// panel's: the car must not feel it. The last: it was down before B, and is the car's again without it.
    trigger: Option<(bool, Instant, bool)>,
}

impl Pad {
    /// B held and RT pulled: louder; LT: quieter; and on while it is kept down. A trigger that was down before
    /// B is the listener driving: it counts once B is held for longer than a step back takes.
    fn triggers(&mut self, fresh: &[u32], down: impl Fn(u32) -> bool, now: Instant) -> Option<Did> {
        let key = |up: bool| if up { keys::PAD_RT } else { keys::PAD_LT };
        let b_held = matches!(self.held, Some((true, ..)));
        self.trigger = self.trigger.filter(|(up, _, before)| down(key(*up)) && (b_held || !before));
        let Some((true, used, since)) = &mut self.held else {
            return None;
        };
        if let Some(up) = [true, false].into_iter().find(|up| fresh.contains(&key(*up))) {
            *used = true;
            self.trigger = Some((up, now + REPEAT_AFTER, false));
            return Some(Did::Volume(up));
        }
        if !*used
            && now.duration_since(*since) >= TAKE_OVER
            && let Some(up) = [true, false].into_iter().find(|up| down(key(*up)))
        {
            *used = true;
            self.trigger = Some((up, now + REPEAT_AFTER, true));
            return Some(Did::Volume(up));
        }
        let (up, at, before) = self.trigger?;
        (now >= at).then(|| {
            self.trigger = Some((up, now + REPEAT_EVERY, before));
            Did::Volume(up)
        })
    }

    pub fn update(&mut self, fresh: &[Button], down: impl Fn(Button) -> bool, now: Instant) -> Vec<Did> {
        let mut did = Vec::new();
        for pressed in fresh {
            match *pressed {
                Button::Move(way) => match &mut self.held {
                    Some((back, used, since)) if self.holding && now.duration_since(*since) < MODIFIER => {
                        if !std::mem::replace(used, true) {
                            did.push(if *back { Did::Back } else { Did::Take });
                        }
                        did.push(Did::Move(way));
                    }
                    Some((back, used, _)) => {
                        *used = true;
                        did.extend(with(*back, way));
                    }
                    None => {
                        did.push(Did::Move(way));
                        self.moved = Some((way, now));
                        self.repeat = (self.holding || way != Way::Left).then_some((way, now + REPEAT_AFTER));
                        self.left = (!self.holding && way == Way::Left).then_some(now);
                    }
                },
                Button::Take | Button::Back if self.held.is_some() => {}
                pressed => {
                    let back = pressed == Button::Back;
                    // The direction of a moment ago, still down, was meant with this button.
                    let meant = self.moved.take().filter(|(way, at)| !self.holding && now.duration_since(*at) <= TOGETHER && down(Button::Move(*way))).and_then(|(way, _)| with(back, way));
                    if let Some(meant) = meant {
                        did.extend([Did::Unmove, meant]);
                    }
                    (self.held, self.repeat) = (Some((back, meant.is_some(), now)), None);
                }
            }
        }
        self.left = self.left.filter(|_| self.held.is_none() && down(Button::Move(Way::Left)));
        if self.left.is_some_and(|since| now.duration_since(since) >= HAND_BACK) {
            // The step its press made is taken back: it was the menu's button, not a step.
            (self.left, self.repeat, self.moved) = (None, None, None);
            did.extend([Did::Unmove, Did::HandBack]);
            return did;
        }
        self.repeat = self.repeat.filter(|(way, _)| self.held.is_none() && down(Button::Move(*way)));
        if let Some((way, at)) = self.repeat
            && now >= at
        {
            did.push(Did::Move(way));
            (self.repeat, self.moved) = (Some((way, now + REPEAT_EVERY)), None);
        }
        if let Some((back, false, since)) = self.held
            && down(if back { Button::Back } else { Button::Take })
            && now.duration_since(since) >= if back { CLOSE_HOLD } else { LONG }
        {
            self.held = Some((back, true, since));
            did.push(if back { Did::Close } else { Did::Queue });
        }
        if let Some((back, used, _)) = self.held
            && !down(if back { Button::Back } else { Button::Take })
        {
            self.held = None;
            if !used {
                did.push(if back { Did::Back } else { Did::Take });
            }
        }
        did
    }
}

/// A direction with A held: the track before or after. With B held: the volume, as with the triggers. The other two
/// directions do nothing with either.
fn with(back: bool, way: Way) -> Option<Did> {
    match (back, way) {
        (false, Way::Left) => Some(Did::Track(false)),
        (false, Way::Right) => Some(Did::Track(true)),
        (true, Way::Down) => Some(Did::Volume(false)),
        (true, Way::Up) => Some(Did::Volume(true)),
        _ => None,
    }
}

/// Why the panel went away.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    /// The menu's button was let go.
    LetGo,
    /// B, on the row of kinds or kept down; or the panel's key.
    Closed,
    /// Something was picked to play a moment ago.
    Picked,
    /// No press for as long as the listener set.
    Quiet,
    /// The car is no longer on the station.
    TunedAway,
    /// The app on the game's phone was opened.
    Phone,
    /// The game stood still: its pause menu.
    Paused,
    OnFoot,
}

/// What a frame knows of the game.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Facts {
    pub tuned: bool,
    /// In a vehicle, or on foot with headphones that play. Asked of the game only while it matters
    /// (`Stay::asks_for_the_car`).
    pub in_car: bool,
    pub on_phone: bool,
    /// The listener's setting: for how many seconds without a press the panel stays; None, until closed.
    pub lasts: Option<u64>,
}

/// What a frame knows of the buttons.
pub struct Input<'a> {
    /// The radio menu's button is held where the game takes it for the radio. Not while `is_inside`.
    pub held: bool,
    /// The keys that went down in this frame, and whether the last came from a pad.
    pub fresh: &'a [u32],
    pub pad: bool,
    pub down: &'a dyn Fn(u32) -> bool,
    /// X and Y went down (or what stands in for them).
    pub x: bool,
    pub y: bool,
    /// The keyboard's key that opens the panel, and closes it.
    pub toggle: bool,
}

/// What is to be done for the listener. Where the highlight is has been seen to already.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Act {
    /// The panel shows under the radio menu.
    Shown,
    /// The listener is in the panel.
    Entered,
    /// A direction moved the highlight, or was taken back.
    Moved,
    /// Take what the highlight is on.
    Take,
    Queue,
    Pause,
    Track(bool),
    Volume(bool),
    /// On (true) or back in what plays, by one step.
    Seek(bool),
    /// The radio menu is the game's again, the panel under it.
    HandedBack,
    Gone(Why),
}

/// What the foot of the panel says.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Foot {
    /// The menu is held open: how to go in.
    Peek { pad: bool },
    /// In the panel: its buttons, and after how many seconds without a press it closes by itself.
    Inside { pad: bool, lasts: Option<u64> },
}

impl Foot {
    /// The listener uses a pad.
    pub fn pad(&self) -> bool {
        match self {
            Foot::Peek { pad } | Foot::Inside { pad, .. } => *pad,
        }
    }
}

impl Default for Foot {
    fn default() -> Foot {
        Foot::Inside { pad: true, lasts: None }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
enum Phase {
    #[default]
    Away,
    /// The menu's button went down: not yet known to be a hold.
    Pressed(Instant),
    Peek,
    /// The menu's button was let go: fading, and Down still goes in.
    Leaving(Instant),
    Inside,
}

#[derive(Default)]
pub struct Stay {
    phase: Phase,
    pad: Pad,
    /// The last press inside.
    pressed_at: Option<Instant>,
    /// Something was picked: when the panel goes.
    closes_at: Option<Instant>,
    /// The listener is in the panel with a pad, D-pad Left held; since when it is not; and the other direction
    /// of the D-pad the thumb rolled on to.
    holding: bool,
    let_go: Option<Instant>,
    rolled: Option<u32>,
    /// The panel was left with a button still down: it is kept from the game until it is let go.
    letting_go: bool,
    /// The game's last frame.
    frame_at: Option<Instant>,
    /// Where the highlight was before the last move, to take the move back.
    before: Option<Place>,
    /// Y was pressed once: when. A second press soon after makes it the previous track.
    y: Option<Instant>,
    /// RT (true) or LT pulled while Y was held, as `Pad::trigger` has it for B.
    seek: Option<(bool, Instant, bool)>,
}

impl Stay {
    /// The panel is on screen.
    pub fn is_shown(&self) -> bool {
        matches!(self.phase, Phase::Peek | Phase::Leaving(_) | Phase::Inside)
    }

    /// The D-pad, A and B are the panel's.
    pub fn is_inside(&self) -> bool {
        self.phase == Phase::Inside
    }

    /// What the game is to be told of the buttons in this frame.
    pub fn told(&self) -> Told {
        const PANELS: u16 = hold::UP | hold::DOWN | hold::RIGHT | hold::A | hold::B;
        const HELD: u16 = PANELS | hold::X | hold::Y | hold::LB | hold::RB | hold::RS;
        let told = match self.phase {
            Phase::Inside if self.holding => Told { hidden: HELD, menu: true, stick: Stick::Hidden, triggers: false },
            // Just come from the panel: what is still pressed was meant for it.
            _ if self.letting_go && self.holding => Told { hidden: HELD, menu: false, stick: Stick::Hidden, triggers: false },
            // The menu fades with the panel, and Down may still go in.
            Phase::Inside | Phase::Leaving(_) => Told { hidden: PANELS, menu: true, stick: Stick::Seen, triggers: false },
            // A is the game's there (it switches the radio off), LB and RB too (the stations), and Left the
            // listener's own. The right stick pressed in opens the panel (a keyboard: Down); pushed down, as a thumb
            // that presses it easily does, it would leave the radio for what is on demand. B is the volume's.
            Phase::Peek => Told { hidden: hold::DOWN | hold::B | hold::RS, menu: false, stick: Stick::NoDown, triggers: false },
            _ if self.letting_go => Told { hidden: PANELS | hold::LEFT, menu: false, stick: Stick::Seen, triggers: false },
            _ => Told::default(),
        };
        Told { triggers: self.pad.trigger.is_some() || self.seek.is_some(), ..told }
    }

    /// The listener is in the panel and the menu's button is not held for it: a press of it is a step.
    pub fn takes_the_menus_button(&self) -> bool {
        self.is_inside() && !self.holding
    }

    /// Whether the player sits in a car matters now.
    pub fn asks_for_the_car(&self, toggle: bool) -> bool {
        self.is_inside() || toggle
    }

    /// How much of the panel shows, 0 to 1: it fades while it leaves.
    pub fn strength(&self, now: Instant) -> f32 {
        match self.phase {
            Phase::Leaving(since) => 1.0 - (1.0 - FADED) * (now.duration_since(since).as_secs_f32() / GRACE.as_secs_f32()).min(1.0),
            Phase::Inside => self.let_go.map_or(1.0, |since| 1.0 - (1.0 - FADED) * (now.duration_since(since).as_secs_f32() / SLIP.as_secs_f32()).min(1.0)),
            _ => 1.0,
        }
    }

    /// What was taken plays: the listener has what they came for.
    pub fn picked(&mut self, now: Instant) {
        self.closes_at = self.is_inside().then_some(now + AFTER_PLAY);
    }

    /// What the foot of the panel says.
    pub fn foot(&self, pad: bool, lasts: Option<u64>) -> Foot {
        if self.is_inside() { Foot::Inside { pad, lasts } } else { Foot::Peek { pad } }
    }

    /// One frame of the game.
    pub fn frame(&mut self, browser: &mut Browser, library: &Library, input: &Input, facts: Facts, now: Instant) -> Vec<Act> {
        let stood_still = self.frame_at.replace(now).is_some_and(|at| now.duration_since(at) > STOOD_STILL);
        // On a pad Left is the menu's and stays down: it is not among what has to be let go.
        let still = |key: &u32| !(self.holding && *key == keys::LEFT) && (input.down)(*key);
        self.letting_go = self.letting_go && !stood_still && (KEYS.iter().chain(&[keys::ESCAPE]).any(still) || (self.holding && keys::STICK.iter().chain(&[keys::PAD_X, keys::PAD_Y, keys::PAD_LB, keys::PAD_RB, keys::PAD_RS]).any(still)));
        let over = match self.phase {
            Phase::Away => None,
            _ if !facts.tuned => Some(Why::TunedAway),
            _ if facts.on_phone => Some(Why::Phone),
            // With the menu's button still held it was no pause menu but a stall (a runner compiles shaders in play),
            // and the panel stays: gone, the next A would reach the game's radio menu, where it turns the radio off.
            _ if stood_still && !((self.holding || !self.is_inside()) && (input.down)(keys::LEFT)) => Some(Why::Paused),
            Phase::Inside if !facts.in_car => Some(Why::OnFoot),
            _ => None,
        };
        if let Some(why) = over {
            return self.leave(why);
        }
        if !facts.tuned || facts.on_phone {
            return Vec::new();
        }
        if self.is_inside() {
            return self.inside(browser, library, input, facts, now);
        }
        if input.toggle && facts.in_car {
            return self.enter(browser, library, input, false, now);
        }
        let went_down = |key: u32| input.fresh.contains(&key);
        match self.phase {
            Phase::Away if input.held => self.phase = Phase::Pressed(now),
            Phase::Pressed(_) if !input.held => self.phase = Phase::Away,
            Phase::Pressed(since) if now.duration_since(since) >= HOLD => {
                self.phase = Phase::Peek;
                browser.look();
                return vec![Act::Shown];
            }
            Phase::Peek | Phase::Leaving(_) if !input.pad && went_down(keys::DOWN) => return self.enter(browser, library, input, false, now),
            Phase::Peek if input.held && went_down(keys::PAD_RS) => return self.enter(browser, library, input, true, now),
            Phase::Peek if !input.held => self.phase = Phase::Leaving(now),
            Phase::Peek => return self.playing(input, now),
            Phase::Leaving(_) if input.held => self.phase = Phase::Peek,
            // Another button: the listener is back in the game, which gets it as soon as it is let have it.
            Phase::Leaving(since) if now.duration_since(since) >= GRACE || input.fresh.iter().any(|key| button(*key, input.pad).is_some()) => return self.leave(Why::LetGo),
            _ => {}
        }
        Vec::new()
    }

    /// X, Y, and on a pad B or Y with a trigger: what they do to what plays, in the panel and before it.
    fn playing(&mut self, input: &Input, now: Instant) -> Vec<Act> {
        let mut acts: Vec<Act> = input.x.then_some(Act::Pause).into_iter().collect();
        // Before Y alone is looked at: with a trigger it is no next track.
        acts.extend(self.seeking(input, now));
        acts.extend(self.y(input, now));
        if self.phase == Phase::Peek && input.pad {
            let b: Vec<Button> = input.fresh.iter().filter_map(|key| button(*key, true)).filter(|button| *button == Button::Back).collect();
            // Alone it does nothing here.
            self.pad.update(&b, |button| button == Button::Back && is_down(button, input.down), now);
            if let Some(Did::Volume(up)) = self.pad.triggers(input.fresh, input.down, now) {
                acts.push(Act::Volume(up));
            }
        }
        acts
    }

    /// Y once is the next track, twice the previous one: once is known when no second press came.
    fn y(&mut self, input: &Input, now: Instant) -> Option<Act> {
        if input.y {
            if self.y.take().is_some() {
                return Some(Act::Track(false));
            }
            self.y = Some(now);
            return None;
        }
        // Still down it may yet get a trigger.
        let down = (input.down)(keys::PAD_Y);
        self.y.take_if(|at| !down && now.duration_since(*at) >= TWICE).map(|_| Act::Track(true))
    }

    /// Y held and RT pulled: on in the song; LT: back; and again while both are kept down. A trigger that was down
    /// before Y is the listener driving, and a short Y then the next track: it counts once Y is held for longer.
    fn seeking(&mut self, input: &Input, now: Instant) -> Option<Act> {
        let key = |on: bool| if on { keys::PAD_RT } else { keys::PAD_LT };
        let held = (input.down)(keys::PAD_Y);
        self.seek = self.seek.filter(|(on, _, before)| (input.down)(key(*on)) && (held || !before));
        if !held || self.pad.held.is_some() {
            return None;
        }
        let fresh = [true, false].into_iter().find(|on| input.fresh.contains(&key(*on))).map(|on| (on, false));
        let taken = || self.y.filter(|at| now.duration_since(*at) >= TAKE_OVER).and_then(|_| [true, false].into_iter().find(|on| (input.down)(key(*on)))).map(|on| (on, true));
        if let Some((on, before)) = fresh.or_else(taken) {
            (self.y, self.seek) = (None, Some((on, now + SEEK_EVERY, before)));
            return Some(Act::Seek(on));
        }
        let (on, at, before) = self.seek?;
        (now >= at).then(|| {
            self.seek = Some((on, now + SEEK_EVERY, before));
            Act::Seek(on)
        })
    }

    fn enter(&mut self, browser: &mut Browser, library: &Library, input: &Input, holding: bool, now: Instant) -> Vec<Act> {
        browser.enter();
        if holding {
            // LB and RB turn the kinds: the stick is on the page at once.
            grid::to_page(browser, library);
        }
        (self.phase, self.pad, self.pressed_at, self.closes_at, self.before) = (Phase::Inside, Pad { holding, ..Pad::default() }, Some(now), None, None);
        (self.holding, self.let_go, self.letting_go) = (holding, None, false);
        // The press that went in is no step.
        self.rolled = Some(keys::DOWN).filter(|key| (input.down)(*key));
        vec![Act::Entered]
    }

    fn leave(&mut self, why: Why) -> Vec<Act> {
        let shown = self.is_shown();
        self.letting_go = why == Why::Closed || (self.is_inside() && self.holding) || self.pad.held.is_some();
        self.let_go = None;
        // Pressed once and the menu let go before it was known to be no double press: it is the next track.
        let next = self.y.take().filter(|_| why == Why::LetGo).map(|_| Act::Track(true));
        (self.phase, self.pad, self.closes_at, self.before, self.seek) = (Phase::Away, Pad::default(), None, None, None);
        if shown { next.into_iter().chain([Act::Gone(why)]).collect() } else { Vec::new() }
    }

    /// On a pad, in the panel: whether the left thumb still holds the menu, and the D-pad's direction it has
    /// just rolled on to. With Left down another direction is a thumb that sits askew, not a step.
    fn thumb(&mut self, input: &Input, now: Instant) -> (bool, Option<Button>) {
        let down = |key: &u32| (input.down)(*key);
        let left = down(&keys::LEFT);
        let before = self.rolled.filter(down);
        let other = [keys::UP, keys::RIGHT, keys::DOWN].into_iter().find(down);
        self.rolled = before.or(other.filter(|_| !left));
        let fresh = self.rolled.filter(|key| before != Some(*key)).and_then(|key| button(key, true));
        self.let_go = if left || other.is_some() { None } else { self.let_go.or(Some(now)) };
        (self.let_go.is_none(), fresh)
    }

    fn inside(&mut self, browser: &mut Browser, library: &Library, input: &Input, facts: Facts, now: Instant) -> Vec<Act> {
        if input.toggle {
            return self.leave(Why::Closed);
        }
        let mut acts = Vec::new();
        let (fresh, dids) = if self.holding {
            let (held, rolled) = self.thumb(input, now);
            if !held {
                // The stick is the game's camera again in a moment: it moves nothing here.
                let over = self.let_go.is_some_and(|since| now.duration_since(since) >= SLIP);
                return if over { self.leave(Why::LetGo) } else { acts };
            }
            acts.extend(self.playing(input, now));
            for next in input.fresh.iter().filter_map(|key| [(keys::PAD_LB, false), (keys::PAD_RB, true)].into_iter().find(|(button, _)| button == key)).map(|(_, next)| next) {
                if grid::turn(browser, library, next) {
                    self.before = None;
                    acts.push(Act::Moved);
                }
            }
            let arrows = &KEYS[..4];
            let fresh: Vec<Button> = rolled.into_iter().chain(input.fresh.iter().filter(|key| !arrows.contains(key)).filter_map(|key| button(*key, true))).collect();
            let rolled = self.rolled.and_then(|key| button(key, true));
            let down = |button: Button| match button {
                Button::Move(way) => (input.down)(stick(way)) || rolled == Some(button),
                button => is_down(button, input.down),
            };
            let mut dids = self.pad.update(&fresh, down, now);
            dids.extend(self.pad.triggers(input.fresh, input.down, now));
            (fresh, dids)
        } else {
            let fresh: Vec<Button> = input.fresh.iter().filter(|key| !keys::STICK.contains(key)).filter_map(|key| button(*key, input.pad)).collect();
            let dids = self.pad.update(&fresh, |button| is_down(button, input.down), now);
            (fresh, dids)
        };
        if !fresh.is_empty() || !dids.is_empty() {
            (self.pressed_at, self.closes_at) = (Some(now), None);
        }
        for did in dids {
            acts.push(match did {
                Did::Move(way) => {
                    self.before = Some(browser.place());
                    grid::step(browser, way, library);
                    Act::Moved
                }
                Did::Unmove => {
                    if let Some(place) = self.before.take() {
                        browser.return_to(&place);
                    }
                    Act::Moved
                }
                Did::Take => Act::Take,
                Did::Queue => Act::Queue,
                Did::Track(next) => Act::Track(next),
                Did::Volume(up) => Act::Volume(up),
                // Someone typing at a keyboard: Backspace takes a letter away while there is one.
                Did::Back if !input.pad && browser.typing() && !browser.search.text.is_empty() => {
                    browser.search.key(Typed::Backspace, library);
                    Act::Moved
                }
                Did::Back if !(self.holding && grid::at_top(browser)) && !grid::back(browser) => Act::Moved,
                // Left is still held: the radio menu is the game's again, and the way in is where it was.
                Did::Back | Did::Close if self.holding => {
                    (self.phase, self.letting_go) = (Phase::Peek, true);
                    browser.look();
                    acts.push(Act::HandedBack);
                    return acts;
                }
                Did::Back | Did::Close => {
                    acts.extend(self.leave(Why::Closed));
                    return acts;
                }
                Did::HandBack => {
                    self.phase = Phase::Peek;
                    browser.look();
                    acts.push(Act::HandedBack);
                    return acts;
                }
            });
        }
        if self.holding {
            return acts;
        }
        let quiet = self.pressed_at.is_some_and(|at| facts.lasts.is_some_and(|seconds| now.duration_since(at) >= Duration::from_secs(seconds)));
        let picked = facts.lasts.is_some() && self.closes_at.is_some_and(|at| now >= at);
        if picked || quiet {
            acts.extend(self.leave(if picked { Why::Picked } else { Why::Quiet }));
        }
        acts
    }

    /// Keys of the keyboard that typed something: a press like any other.
    pub fn typed(&mut self, now: Instant) {
        (self.pressed_at, self.closes_at) = (Some(now), None);
    }
}

#[cfg(test)]
#[path = "stay_tests.rs"]
mod tests;
