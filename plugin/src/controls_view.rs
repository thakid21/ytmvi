//! What plays and the buttons for it, each with its key beside it: the small bar that stands under the radio
//! menu until the listener goes in, and the same controls inside the panel. A part of `screen`.

use super::*;
use crate::glass::skip_sign;

/// The bar on the screen: where the panel begins, and as wide.
pub(super) const BAR_SIZE: [u32; 2] = [PANEL[0], 136];
/// In the middle, under the radio menu.
const BAR_AT: [f32; 2] = [180.0, 296.0];
const BAR_COVER: u32 = 100;
/// Under the bar on its picture: a title too long for its place, whole, to be slid through it.
const BAR_STRIP: i32 = BAR_SIZE[1] as i32 + 2;
pub(super) const BAR_SHEET: [u32; 2] = [BAR_SIZE[0], BAR_SIZE[1] + 40 + STATIONS[3] as u32 + 2];
/// The strip under the game's row of stations with its LB, its line and its RB, on the 1920 x 1080 screen. In the
/// panel LB and RB turn the panel's pages, and the game goes on drawing its own: this is laid over them.
const STATIONS: [i32; 4] = [800, 163, 320, 34];
const STATIONS_AT: i32 = BAR_SIZE[1] as i32 + 42;
const TWICE: &str = "2\u{d7}";
const BAR_TEXT: i32 = 148;
const BAR_VOLUME: i32 = 80;
const BAR_ROOM: i32 = 400;
/// The line of how far the song is, under its name.
const BAR_LINE: i32 = 108;
const BAR_MIDDLE: i32 = BAR_SIZE[1] as i32 / 2;
/// The controls in the panel, from the top of the block of what plays: the middles of the three buttons, and where
/// the row of the volume begins.
const BUTTONS_AT: i32 = NOW[1] + 390;
const VOLUME_AT: i32 = NOW[1] + 464;
const BUTTON_WIDE: i32 = 78;
const BUTTON_TALL: i32 = 48;
const TRACK: Color = [90, 90, 90, 255];

/// The names of the keys that go with the controls.
pub(super) struct Keys {
    /// Pressed twice for the previous track; or the previous track's own key.
    pub before: (bool, String),
    pub pause: String,
    pub next: String,
    /// Held with the two of the volume, on a pad.
    pub with: Option<String>,
    pub volume: [String; 2],
}

pub(super) fn keys(pad: bool, hints: &Hints) -> Keys {
    if pad {
        Keys { before: (true, "Y".into()), pause: "X".into(), next: "Y".into(), with: Some("B".into()), volume: ["LT".into(), "RT".into()] }
    } else {
        Keys { before: (false, hints.track[0].clone()), pause: hints.pause.clone(), next: hints.track[1].clone(), with: None, volume: hints.volume.clone() }
    }
}

/// The volume: its two keys at the ends of a line that is as full as the volume. Gives where it ends.
pub(super) fn volume(canvas: &mut Canvas, fonts: &Fonts, keys: &Keys, volume: u32, x: f32, y: i32, line: i32) -> f32 {
    let mut x = x;
    if let Some(with) = &keys.with {
        key(canvas, fonts, with, x, y as f32);
        x = canvas.text(fonts, Face::Bold, 17.0, x + key_width(fonts, with) + 6.0, (y + 19) as f32, GREY, "+") + 6.0;
    }
    key(canvas, fonts, &keys.volume[0], x, y as f32);
    x += key_width(fonts, &keys.volume[0]) + 10.0;
    canvas.round([x as i32, y + 10, line, 6], 3.0, TRACK);
    let full = line * volume.min(100) as i32 / 100;
    if full > 0 {
        canvas.round([x as i32, y + 10, full.max(6), 6], 3.0, WHITE);
    }
    x += line as f32 + 10.0;
    key(canvas, fonts, &keys.volume[1], x, y as f32);
    x + key_width(fonts, &keys.volume[1])
}

/// How wide `volume` is.
pub(super) fn volume_width(fonts: &Fonts, keys: &Keys, line: i32) -> f32 {
    let with = keys.with.as_ref().map_or(0.0, |with| key_width(fonts, with) + 12.0 + fonts.width(Face::Bold, 17.0, "+"));
    with + key_width(fonts, &keys.volume[0]) + key_width(fonts, &keys.volume[1]) + 20.0 + line as f32
}

/// The key of the track before with its middle at `middle`: on a pad "2x Y".
pub(super) fn before_key(canvas: &mut Canvas, fonts: &Fonts, (twice, name): &(bool, String), middle: f32, y: f32) {
    let wide = key_width(fonts, name);
    if *twice {
        let word = fonts.width(Face::Bold, 15.0, TWICE) + 6.0;
        let left = middle - (word + wide) / 2.0;
        canvas.text(fonts, Face::Bold, 15.0, left, y + 19.0, GREY, TWICE);
        key(canvas, fonts, name, left + word, y);
    } else {
        key(canvas, fonts, name, middle - wide / 2.0, y);
    }
}

/// The three buttons and the volume, inside the panel under what plays.
pub(super) fn paint(canvas: &mut Canvas, fonts: &Fonts, now: &Now, keys: &Keys) {
    let (left, right) = (NOW[0] + NOW_PAD, NOW[0] + NOW[2] - NOW_PAD);
    let middles = [left + 50, (left + right) / 2, right - 50];
    for (at, middle) in middles.into_iter().enumerate() {
        let ground = if at == 1 { [62, 62, 64, 255] } else { CHIP };
        canvas.round([middle - BUTTON_WIDE / 2, BUTTONS_AT - BUTTON_TALL / 2, BUTTON_WIDE, BUTTON_TALL], 12.0, ground);
        let (x, y) = (middle as f32, BUTTONS_AT as f32);
        match at {
            0 | 2 => skip_sign(canvas, x, y, 24, at == 2, WHITE),
            _ if now.paused => canvas.play_sign(x - 10.0, y - 13.0, 26.0, WHITE),
            _ => canvas.pause_sign(x - 12.0, y - 12.0, 24.0, WHITE),
        }
    }
    let under = (BUTTONS_AT + BUTTON_TALL / 2 + 8) as f32;
    before_key(canvas, fonts, &keys.before, middles[0] as f32, under);
    for (name, middle) in [(&keys.pause, middles[1]), (&keys.next, middles[2])] {
        key(canvas, fonts, name, middle as f32 - key_width(fonts, name) / 2.0, under);
    }
    let middle = (left + right) as f32 / 2.0;
    volume(canvas, fonts, keys, now.volume, middle - volume_width(fonts, keys, 110) / 2.0, VOLUME_AT, 110);
    canvas.text_mid(fonts, Face::Regular, 15.0, middle, (VOLUME_AT + 46) as f32, GREY, &format!("Volume {}", now.volume));
}

/// LB and RB at the two ends of the row of kinds.
pub(super) fn tab_keys(canvas: &mut Canvas, fonts: &Fonts, kinds: &[usize]) {
    key(canvas, fonts, "LB", LEFT as f32, (TAB_TOP + 7) as f32);
    let last = kinds.last().map_or([LEFT as f32; 4], |last| tab_rect(fonts, kinds, *last, true));
    key(canvas, fonts, "RB", last[0] + last[2] + 12.0, (TAB_TOP + 7) as f32);
}

/// How far LB pushes the kinds to the right.
pub(super) fn tab_shift(fonts: &Fonts) -> f32 {
    key_width(fonts, "LB") + 12.0
}

impl Screen {
    /// The menu is held open on the station: what plays, what can be done to it from here, and how to go in.
    /// `idle` is said where nothing plays.
    pub fn bar(&mut self, now: &Now, pad: bool, hints: &Hints, idle: &str, look: Look) -> Vec<Sprite> {
        let fresh = self.covers_due();
        let playing = !now.uri.is_empty();
        let painted_for = format!("{pad} {hints:?} {idle} {:?} {} {} {} {:?}", (&now.uri, &now.title, &now.by), now.paused, now.cover, now.volume, look.accent);
        if self.bar_song != now.title || self.bar_at.is_none_or(|at| at.elapsed() > Duration::from_millis(500)) {
            (self.bar_song, self.bar_since) = (now.title.clone(), Instant::now());
        }
        self.bar_at = Some(Instant::now());
        if painted_for != self.bar_for || fresh {
            self.bar_for = painted_for;
            let Layer { canvas, version, .. } = &mut self.layers[BAR];
            let (fonts, covers) = (&self.fonts, &*self.covers);
            canvas.clear();
            let top = (BAR_SIZE[1] - BAR_COVER) as i32 / 2;
            let (title, by) = if playing {
                cover(canvas, covers, &Entry { image: now.cover.clone(), ..Entry::default() }, 24, top, BAR_COVER, 8.0);
                (cues::clean(&now.title), cues::clean(&now.by))
            } else {
                canvas.round([24, top, BAR_COVER as i32, BAR_COVER as i32], 8.0, NO_COVER);
                sign(canvas, now.app, 24.0 + 22.0, top as f32 + 22.0, 56.0);
                (idle.to_string(), "Everything else is inside".to_string())
            };
            let (x, room) = (BAR_TEXT as f32, BAR_ROOM as f32);
            let whole = fonts.width(Face::Bold, 25.0, &title);
            self.bar_title = if whole > room { whole.min(BAR_SHEET[0] as f32 - 4.0) } else { 0.0 };
            if whole > room {
                canvas.text_in(fonts, Face::Bold, 25.0, 2.0, (BAR_STRIP + 28) as f32, BAR_SHEET[0] as f32 - 4.0, WHITE, &title);
            } else {
                canvas.text(fonts, Face::Bold, 25.0, x, 50.0, WHITE, &title);
            }
            // What was just done is said in the place of the artist for a moment.
            let (colour, line) = if hints.said.is_empty() { (GREY, by) } else { (WHITE, cues::clean(&hints.said)) };
            canvas.text_in(fonts, Face::Regular, 19.0, x, 80.0, room, colour, &line);
            let keys = keys(pad, hints);
            let y = BAR_MIDDLE - 13;
            // The way in, at the right end, where the eye goes last.
            let inward = if pad { "RS" } else { "\u{2193}" };
            let wide = key_width(fonts, inward) + 12.0 + fonts.width(Face::Bold, 22.0, "Open") + 36.0;
            let open = [(PANEL[0] as f32 - 24.0 - wide) as i32, BAR_MIDDLE - 32, wide as i32, 64];
            canvas.round(open, 14.0, look.accent);
            key(canvas, fonts, inward, (open[0] + 18) as f32, y as f32);
            canvas.text(fonts, Face::Bold, 22.0, (open[0] + 18) as f32 + key_width(fonts, inward) + 12.0, (y + 21) as f32, BLACK, "Open");
            if playing {
                let mut x = (BAR_TEXT + BAR_ROOM + 44) as f32;
                for (name, does) in [(&keys.pause, if now.paused { "Play" } else { "Pause" }), (&keys.next, "Next"), (&keys.before.1, "Back")] {
                    if does == "Back" && keys.before.0 {
                        x = canvas.text(fonts, Face::Bold, 17.0, x, (y + 20) as f32, GREY, TWICE) + 5.0;
                    }
                    key(canvas, fonts, name, x, y as f32);
                    x = canvas.text(fonts, Face::Bold, 20.0, x + key_width(fonts, name) + 9.0, (y + 20) as f32, WHITE, does) + 24.0;
                }
                let end = volume(canvas, fonts, &keys, now.volume, x, y - 8, BAR_VOLUME);
                canvas.text_mid(fonts, Face::Regular, 15.0, (x + end) / 2.0, (y + 40) as f32, GREY, "Volume");
            }
            // What is laid over the game's LB and RB once the listener is in the panel.
            let [_, _, wide, tall] = STATIONS;
            canvas.round([0, STATIONS_AT, wide, tall], 10.0, [GROUND[0], GROUND[1], GROUND[2], 255]);
            let says = "Back to the radio";
            let hold = fonts.width(Face::Regular, 16.0, "Hold");
            let mut x = (wide as f32 - hold - 14.0 - key_width(fonts, "B") - fonts.width(Face::Bold, 16.0, says)) / 2.0;
            let baseline = (STATIONS_AT + 22) as f32;
            x = canvas.text(fonts, Face::Regular, 16.0, x, baseline, GREY, "Hold") + 6.0;
            key(canvas, fonts, "B", x, (STATIONS_AT + 4) as f32);
            canvas.text(fonts, Face::Bold, 16.0, x + key_width(fonts, "B") + 8.0, baseline, WHITE, says);
            *version += 1;
        }
        let area = [BAR_AT[0], BAR_AT[1], BAR_SIZE[0] as f32, BAR_SIZE[1] as f32];
        let mut sprites = nine(ROUND_AT, area, [GROUND[0], GROUND[1], GROUND[2], look.ground]);
        let sheet = BAR_SHEET.map(|side| side as f32);
        sprites.push(Sprite { layer: BAR, area, color: WHITE, part: part(sheet, [0.0, 0.0, area[2], area[3]]) });
        if self.bar_title > 0.0 {
            let (room, off) = (BAR_ROOM as f32, slide(self.bar_title - BAR_ROOM as f32, self.bar_since.elapsed()));
            sprites.push(Sprite { layer: BAR, area: [area[0] + BAR_TEXT as f32, area[1] + 24.0, room, 34.0], color: WHITE, part: part(sheet, [2.0 + off, BAR_STRIP as f32 + 2.0, room, 34.0]) });
        }
        if playing {
            let done = if now.length > 0.0 { (now.seconds / now.length).clamp(0.0, 1.0) as f32 } else { 0.0 };
            let line = [area[0] + BAR_TEXT as f32, area[1] + BAR_LINE as f32, BAR_ROOM as f32, 4.0];
            sprites.extend([block(line, TRACK), block([line[0], line[1], line[2] * done, line[3]], look.accent)]);
        }
        sprites
    }
}

impl Screen {
    /// In the panel with a pad: over the game's own LB and RB, which do nothing for its stations there. Painted with
    /// the bar, which a pad always comes through.
    pub fn over_the_stations(&self) -> Option<Sprite> {
        let sheet = BAR_SHEET.map(|side| side as f32);
        let [x, y, w, h] = STATIONS.map(|side| side as f32);
        (!self.layers[BAR].canvas.rested()).then(|| Sprite { layer: BAR, area: [x, y, w, h], color: WHITE, part: part(sheet, [0.0, STATIONS_AT as f32, w, h]) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_controls_fit_their_places_with_a_pads_names_and_with_a_keyboards() {
        let fonts = Fonts::load().expect("a font");
        let keyboard = Hints::keyboard("P".into(), ["PgUp".into(), "PgDn".into()], ["[".into(), "]".into()]);
        for (pad, hints) in [(true, Hints::pad()), (false, keyboard)] {
            let keys = keys(pad, &hints);
            assert!(volume_width(&fonts, &keys, 110) <= (NOW[2] - 2 * NOW_PAD) as f32);
            // The bar: from the end of the title's room to where the way in begins.
            let words = key_width(&fonts, &keys.pause) + key_width(&fonts, &keys.next) + key_width(&fonts, &keys.before.1) + 27.0 + 72.0 + fonts.width(Face::Bold, 17.0, TWICE) + 5.0 + ["Pause", "Next", "Back"].iter().map(|word| fonts.width(Face::Bold, 20.0, word)).sum::<f32>();
            let end = (BAR_TEXT + BAR_ROOM + 44) as f32 + words + volume_width(&fonts, &keys, BAR_VOLUME);
            let inward = if pad { "RS" } else { "\u{2193}" };
            assert!(end + 20.0 <= PANEL[0] as f32 - 24.0 - 48.0 - key_width(&fonts, inward) - fonts.width(Face::Bold, 22.0, "Open"), "{end}");
        }
        // Under the clocks of the song, over the strip of what comes next.
        let clocks = NOW[1] + NOW_PAD + NOW_COVER as i32 + BAR_UNDER + 12 + DIGIT[1] as i32;
        assert!(clocks <= BUTTONS_AT - BUTTON_TALL / 2 && BUTTONS_AT + BUTTON_TALL / 2 + 34 <= VOLUME_AT && VOLUME_AT + 50 <= NOW[1] + NOW[3]);
        // LB and RB leave the kinds clear of the chip at the row's end.
        let last = tab_rect(&fonts, &crate::browse::ORDER, SETTINGS, true);
        assert!(last[0] + last[2] + 12.0 + key_width(&fonts, "RB") < check_view::chip_rect(&fonts)[0]);
    }
}
