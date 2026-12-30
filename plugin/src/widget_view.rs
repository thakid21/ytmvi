//! The small sign of what plays while driving, right on the game's map, in the stack of the game's own small windows
//! (`larp::hud`): the next turn, the car's name and the others go on top of it. The song with its
//! cover for some seconds when it changes, then one thin line, dimmed while it is paused. Only to be looked at.
//! It holds one small picture of its own, let go with the rest when it is not shown. A part of `screen`.

use super::*;

/// Where the game's stack is not known: right of the map, on its foot.
pub const ELSEWHERE: [f32; 2] = [356.0, 1052.0];
/// As wide as the map and the game's windows on it.
const WIDE: i32 = 302;
const CARD_TALL: i32 = 92;
const LINE_TALL: i32 = 44;
/// It is painted at twice its size, so that its small letters stay sharp on a larger screen.
const SCALE: i32 = 2;
pub(super) const WIDGET_SIZE: [u32; 2] = [1200, (CARD_TALL * SCALE + 8 + 56) as u32];
/// A title too long for its place, whole, to be slid through it.
const STRIP: i32 = CARD_TALL * SCALE + 10;
/// A plain white block under the picture, for the line of how far the song is.
const BLOCK_AT: [i32; 4] = [0, CARD_TALL * SCALE + 1, 16, 7];
const CARD_COVER: u32 = 140;
const LINE_COVER: u32 = 64;
/// The whole song is shown for this long when it changes.
const CARD_FOR: Duration = Duration::from_secs(6);
const COMES_IN: f32 = 0.25;
const PAUSED: f32 = 0.8;

/// What the widget was last shown for.
#[derive(Default)]
pub struct Widget {
    painted_for: String,
    song: String,
    /// How wide the title is where it is too long, where its place begins and how wide that is, as painted.
    title: Option<[f32; 4]>,
    since: Option<Instant>,
}

impl Screen {
    /// The widget as it is at `at`: sprites laid out from its left edge and its foot. The first is its whole ground.
    pub fn widget(&mut self, now: &Now, look: Look, at: Instant) -> Vec<Sprite> {
        if now.uri.is_empty() {
            return Vec::new();
        }
        let song = format!("{} {}", now.uri, now.title);
        if self.widget.song != song {
            (self.widget.song, self.widget.since) = (song, Some(at));
        }
        let shown_for = self.widget.since.map_or(Duration::ZERO, |since| at.duration_since(since));
        let card = !now.paused && shown_for < CARD_FOR;
        let tall = if card { CARD_TALL } else { LINE_TALL };
        let fresh = self.covers_due();
        let painted_for = format!("{card} {} {} {} {} {}", look.ground, now.paused, now.title, now.by, now.cover);
        if painted_for != self.widget.painted_for || fresh || self.layers[WIDGET].canvas.rested() {
            self.widget.painted_for = painted_for;
            let Layer { canvas, version, .. } = &mut self.layers[WIDGET];
            let (fonts, covers) = (&self.fonts, &*self.covers);
            canvas.clear();
            canvas.fill(BLOCK_AT, WHITE);
            let (wide, high) = (WIDE * SCALE, tall * SCALE);
            // The same ground as the panel's: solid, tinted, glass or clear.
            canvas.round([0, 0, wide, high], 26.0, [GROUND[0], GROUND[1], GROUND[2], look.ground]);
            let playing = Entry { image: now.cover.clone(), ..Entry::default() };
            let title = cues::clean(&now.title);
            self.widget.title = None;
            // Too long for its place it is painted whole under the rest, and slid through there.
            let mut put = |canvas: &mut Canvas, size: f32, x: f32, baseline: f32, room: f32| {
                let whole = fonts.width(Face::Bold, size, &title);
                if whole <= room {
                    canvas.text(fonts, Face::Bold, size, x, baseline, WHITE, &title);
                } else {
                    let most = WIDGET_SIZE[0] as f32 - 4.0;
                    canvas.text_in(fonts, Face::Bold, size, 2.0, (STRIP + 40) as f32, most, WHITE, &title);
                    self.widget.title = Some([whole.min(most), x, baseline - 40.0, room]);
                }
            };
            if card {
                cover(canvas, covers, &playing, 18, 16, CARD_COVER, 14.0);
                let (x, room) = (184.0, (wide - 184 - 24) as f32);
                put(canvas, 37.0, x, 78.0, room);
                canvas.text_in(fonts, Face::Regular, 32.0, x, 124.0, room, [200, 200, 200, 255], &cues::clean(&now.by));
            } else {
                cover(canvas, covers, &playing, 12, 8, LINE_COVER, 10.0);
                let mut x = 94.0;
                if now.paused {
                    canvas.pause_sign(x, 24.0, 32.0, WHITE);
                    x += 46.0;
                }
                put(canvas, 33.0, x, 51.0, wide as f32 - x - 24.0);
            }
            *version += 1;
        }
        let strength = if now.paused { PAUSED } else { (shown_for.as_secs_f32() / COMES_IN).clamp(0.0, 1.0) };
        let faint = |[r, g, b, a]: Color| [r, g, b, (f32::from(a) * strength) as u8];
        let size = WIDGET_SIZE.map(|side| side as f32);
        let top = -tall as f32;
        let piece = part(size, [2.0, (BLOCK_AT[1] + 2) as f32, 12.0, 3.0]);
        let done = if now.length > 0.0 { (now.seconds / now.length).clamp(0.0, 1.0) as f32 } else { 0.0 };
        let line = [12.0, -6.0, (WIDE - 24) as f32, 3.0];
        let colour = if now.paused { GREY } else { look.accent };
        let mut sprites = vec![
            Sprite { layer: WIDGET, area: [0.0, top, WIDE as f32, tall as f32], color: faint(WHITE), part: part(size, [0.0, 0.0, (WIDE * SCALE) as f32, (tall * SCALE) as f32]) },
            Sprite { layer: WIDGET, area: line, color: faint([255, 255, 255, 60]), part: piece },
            Sprite { layer: WIDGET, area: [line[0], line[1], line[2] * done, line[3]], color: faint(colour), part: piece },
        ];
        if let Some([whole, x, y, room]) = self.widget.title {
            let off = slide(whole - room, if card { shown_for } else { shown_for.saturating_sub(CARD_FOR) });
            let small = |value: f32| value / SCALE as f32;
            sprites.push(Sprite { layer: WIDGET, area: [small(x), top + small(y), small(room), small(54.0)], color: faint(WHITE), part: part(size, [2.0 + off, STRIP as f32, room, 54.0]) });
        }
        sprites
    }

    /// The widget has not been shown for a while: lets go of what it is painted on. Gives whether there was any.
    pub fn rest_widget(&mut self) -> bool {
        let held = !self.layers[WIDGET].canvas.rested();
        self.layers[WIDGET].canvas.rest();
        held
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_song_is_shown_whole_for_some_seconds_and_then_as_one_line_over_the_map() {
        let folder = std::env::temp_dir().join(format!("radio-widget-{}", std::process::id()));
        let mut screen = Screen::new(Arc::new(Covers::new(folder.clone()))).expect("a font");
        let (look, start) = (Look { ground: 150, accent: [30, 215, 96, 255] }, Instant::now());
        let after = |seconds: f32| start + Duration::from_secs_f32(seconds);
        let now = crate::demo::first();
        assert!(screen.widget(&Now::default(), look, start).is_empty(), "nothing plays, nothing is shown");
        let first = screen.widget(&now, look, start);
        assert_eq!((first[0].area, first[0].color[3]), ([0.0, -92.0, 302.0, 92.0], 0), "it comes in, it does not jump in");
        let version = screen.layers[WIDGET].version;
        assert_eq!(screen.widget(&now, look, after(2.0))[0].color[3], 255);
        // The line runs on without anything painted anew.
        let later = Now { seconds: now.length / 2.0, ..now.clone() };
        let sprites = screen.widget(&later, look, after(3.0));
        assert_eq!((sprites[2].area[2], screen.layers[WIDGET].version), (139.0, version));
        assert_eq!(screen.widget(&later, look, after(7.0))[0].area, [0.0, -44.0, 302.0, 44.0]);
        // Paused it is dimmed; a paused song that goes on is not shown whole again, another one is.
        assert_eq!(screen.widget(&Now { paused: true, ..later.clone() }, look, after(8.0))[0].color[3], 204);
        assert_eq!(screen.widget(&later, look, after(9.0))[0].area[3], 44.0);
        let other = Now { uri: "spotify:track:other".into(), ..later };
        assert_eq!(screen.widget(&other, look, after(10.0))[0].area[3], 92.0);
        // A title too long for its place is slid through it after a while, to its end and back; a short one stands.
        assert_eq!(sprites.len(), 3);
        let long = Now { uri: "spotify:track:long".into(), title: "A Title That Is Much Too Long For The Widget To Hold At Once".into(), ..now.clone() };
        let left = |sprites: &[Sprite]| sprites[3].part[0];
        let (begins, rests) = (left(&screen.widget(&long, look, after(20.0))), left(&screen.widget(&long, look, after(22.0))));
        assert_eq!(begins, rests);
        assert!(left(&screen.widget(&long, look, after(24.0))) > begins);
        assert_eq!((slide(120.0, Duration::from_secs(4)), slide(120.0, Duration::from_secs(9))), (90.0, 0.0));
        // Let go, it is painted again when it is next shown.
        assert!(screen.rest_widget() && !screen.rest_widget());
        let version = screen.layers[WIDGET].version;
        screen.widget(&other, look, after(30.0));
        assert!(screen.layers[WIDGET].version > version);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
