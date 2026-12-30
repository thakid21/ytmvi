//! The panel while YouTube Music is the source, laid out as that service's own page on the web is: the kinds
//! down the left side, the field to search in at the top, shelves of covers under large titles, a playlist
//! as its cover beside its songs, and along the foot the bar of what plays with its line in red. With the
//! listener on that bar the page shows what plays, large, beside what comes next. A part of `screen`; where
//! each press lands on it is `grid::step_tube`'s.

use crate::browse::SHELF;
use super::*;
use crate::browse::SEARCH;
use crate::glass::{repeat_sign, section_sign, shuffle_sign, skip_sign};
use crate::modes::Repeat;
use crate::search::{self, CELLS, Cell, Found, KINDS, SHOWN, State, cell, spot};

pub(crate) const RED: Color = [255, 0, 51, 255];
const PAGE_GROUND: [u8; 3] = [3, 3, 3];
const CHOSEN: Color = [38, 38, 38, 255];
const FIELD_GROUND: Color = [255, 255, 255, 30];
const LINE: Color = [255, 255, 255, 32];
const QUIET: Color = [170, 170, 170, 255];
const BAR_GROUND: Color = [33, 33, 33, 255];
const DIM: Color = [112, 112, 112, 255];

/// The side with the kinds, and the page right of it.
const SIDE: i32 = 232;
const L: i32 = 264;
const R: i32 = 1536;
const TOP: i32 = 74;
/// The bar of what plays; the page ends over it.
const BAR: i32 = 594;
const BAR_TALL: i32 = 72;
const KIND_TOP: i32 = 74;
const KIND_STEP: i32 = 52;
const FIELD: [i32; 4] = [L, 14, 560, 44];
/// Home: a shelf's title, its covers, and how tall it is.
const HEAD: i32 = 42;
const SHELF_SIDE: u32 = 156;
const SHELF_WIDE: i32 = SHELF_SIDE as i32 + 16;
const SHELF_ALL: i32 = 260;
/// A grid's cover.
const GRID_SIDE: u32 = 192;
const GRID_CELL: [i32; 2] = [208, 256];
/// What is opened: its cover at the left with the two buttons under it, its songs at the right.
const HEAD_AT: [i32; 2] = [L + 20, 84];
const HEAD_SIDE: u32 = 250;
const PLAY: [f32; 4] = [(L + 20 + 125 - 82) as f32, 494.0, 72.0, 72.0];
const MIX: [f32; 4] = [(L + 20 + 125 + 24) as f32, 502.0, 56.0, 56.0];
const ROWS_LEFT: i32 = 612;
const ROW_STEP: i32 = 73;
const SETTING_STEP: i32 = 47;
const KEYS: i32 = TOP;
const KEYS_STEP: i32 = 31;
const FOUND_TOP: i32 = 238;
const FOUND_STEP: i32 = 80;
const NOW_SIDE: u32 = 488;
const NEXT_LEFT: i32 = 850;
const NEXT_STEP: i32 = 58;
const NEXT_SHOWN: usize = 7;

fn kind_rect(kinds: &[usize], tab: usize) -> [f32; 4] {
    let at = kinds.iter().position(|kind| *kind == tab).unwrap_or(0) as i32;
    [10.0, (KIND_TOP + at * KIND_STEP) as f32, (SIDE - 20) as f32, (KIND_STEP - 4) as f32]
}

/// How far down Home is scrolled: the shelf before the listener's leads the view, as on the other panel.
fn scroll_of(on: usize) -> i32 {
    on.saturating_sub(1) as i32 * SHELF_ALL
}

fn shelf_rect(shelf: usize, slot: usize, scroll: i32) -> [f32; 4] {
    let step = (R - L - SHELF_WIDE) as f32 / (SHELF - 1) as f32;
    [L as f32 + (slot as f32 * step).round(), (TOP + shelf as i32 * SHELF_ALL - scroll + HEAD - 6) as f32, SHELF_WIDE as f32, (SHELF_ALL - HEAD) as f32]
}

fn grid_rect(slot: usize) -> [f32; 4] {
    let step = (R - L - GRID_CELL[0]) as f32 / (COLUMNS - 1) as f32;
    [L as f32 + ((slot % COLUMNS) as f32 * step).round(), (TOP + (slot / COLUMNS) as i32 * (GRID_CELL[1] + 2)) as f32, GRID_CELL[0] as f32, GRID_CELL[1] as f32]
}

fn song_rect(slot: usize) -> [f32; 4] {
    [ROWS_LEFT as f32, (TOP + 4 + slot as i32 * ROW_STEP) as f32, (R - ROWS_LEFT) as f32, (ROW_STEP - 3) as f32]
}

fn row_of_settings(slot: usize) -> [f32; 4] {
    [L as f32, (TOP + slot as i32 * SETTING_STEP) as f32, (R - L) as f32, (SETTING_STEP - 2) as f32]
}

fn letter_rect(at: usize) -> [f32; 4] {
    let spot = spot(at);
    let step = (R - L + 6) as f32 / search::COLUMNS as f32;
    [(L as f32 + spot.column as f32 * step).round(), (KEYS + spot.row as i32 * KEYS_STEP) as f32, (spot.wide as f32 * step - 6.0).round(), (KEYS_STEP - 5) as f32]
}

fn hit_rect(column: usize, row: usize) -> [f32; 4] {
    let wide = (R - L - 36) / KINDS.len() as i32;
    [(L + column as i32 * (wide + 12)) as f32, (FOUND_TOP + 28 + row as i32 * FOUND_STEP) as f32, wide as f32, (FOUND_STEP - 4) as f32]
}

/// Shuffle and repeat at the bar's right end.
fn switch_at(chip: usize) -> [f32; 2] {
    [(R - 96 + chip.min(1) as i32 * 62) as f32, (BAR + BAR_TALL / 2) as f32]
}

fn round_ring([x, y, w, h]: [f32; 4], canvas: &mut Canvas) {
    canvas.ring([x as i32 - 5, y as i32 - 5, w as i32 + 10, h as i32 + 10], h / 2.0 + 5.0, 3.0, WHITE);
}

#[allow(clippy::too_many_lines)]
pub(super) fn panel(screen: &mut Screen, browser: &Browser, library: &Library, now: &Now, hints: &Hints, lines: &[Line], look: Look) -> Vec<Sprite> {
    let pad = screen.stay.pad();
    let settings = browser.tab == SETTINGS && browser.detail.is_none();
    let at_home = browser.tab == HOME && browser.detail.is_none();
    let checks = browser.check == At::Page;
    let peeks = matches!(screen.stay, crate::stay::Foot::Peek { .. });
    // On the bar of what plays the page shows that, large.
    let on_bar = !peeks && (browser.on_now || browser.chip.is_some()) && !now.uri.is_empty();
    let sought = (browser.tab == SEARCH && browser.detail.is_none()).then(|| browser.search.found(library));
    let fresh = screen.covers_due();
    let shelves = if at_home { home(library) } else { Vec::new() };
    let cards: Vec<Entry> = if at_home { shelves.iter().flat_map(|shelf| shelf.cards.iter().cloned()).collect() } else { browser.cards(library) };
    let (on_shelf, on_slot) = shelf_of(&shelves, browser.at().min(cards.len().saturating_sub(1)));
    let scroll = scroll_of(on_shelf);
    let listing = browser.detail.as_ref().map(|detail| library.get(&detail.source));
    let view = match (&browser.detail, &listing) {
        _ if on_bar => "bar".to_string(),
        (Some(detail), Some(listing)) => format!("{:?} {} {} {} {:?}", detail.source, detail.first, listing.rows.len(), listing.done, detail.button),
        _ if settings => format!("{lines:?} {:?} {:?}", screen.checks, browser.check),
        _ if sought.is_some() => sought.as_ref().map(|(found, state)| search_view::painted_for(browser, found, state)).unwrap_or_default(),
        _ if at_home => format!("home {scroll}"),
        _ => format!("{} {}", browser.first_row(), cards.len()),
    };
    let on_song = crate::queue::song_on(browser, library).is_some();
    let painted_for = format!("tube {view} {} {} {peeks} {} {} {} {} {hints:?} {} {on_song} {:?} {} {:?} {}", now.by, browser.tab, library.version(), now.uri, now.paused, now.cover, screen.player.version, screen.stay, crate::grid::back_word(browser, pad), browser.chip, now.volume);
    if painted_for != screen.painted_for || fresh {
        screen.painted_for = painted_for;
        screen.begin();
        let canvas = &mut screen.layers[PAGE].canvas;
        let (fonts, covers) = (&screen.fonts, &*screen.covers);
        canvas.clear();
        // The page's head takes a little of a cover's colour, as the web page's does.
        let tint = if on_bar { Some(Entry { image: now.cover.clone(), ..Entry::default() }) } else { browser.detail.as_ref().map(|detail| detail.head.clone()).or_else(|| cards.first().filter(|_| at_home).cloned()) };
        let side = if on_bar { NOW_SIDE } else if browser.detail.is_some() { HEAD_SIDE } else { SHELF_SIDE };
        if let Some(image) = tint.and_then(|tint| covers.get(&tint.image, side)) {
            canvas.wash([SIDE + 1, 2, PANEL[0] as i32 - SIDE - 3, 300], 12.0, tone(&image), 120);
        }
        paint_side(canvas, fonts, browser, pad);
        if checks {
            check_view::paint_page(canvas, fonts, &screen.checks);
        } else {
            paint_field(canvas, fonts, browser, sought.as_ref());
            match (&browser.detail, &listing) {
                _ if on_bar => paint_large(canvas, fonts, covers, now, &screen.player),
                (Some(detail), Some(listing)) => paint_opened(canvas, fonts, covers, detail, listing, now, browser, peeks),
                _ if settings => {
                    paint_settings(canvas, fonts, lines, WHITE, row_of_settings);
                    check_view::paint_chip(canvas, fonts, &screen.checks);
                }
                _ => match &sought {
                    Some((found, state)) => paint_sought(canvas, fonts, covers, browser, found, state),
                    None if at_home => paint_shelves(canvas, fonts, covers, &shelves, scroll, library),
                    None => paint_covers(canvas, fonts, covers, browser, &cards, library),
                },
            }
            paint_bar(canvas, fonts, covers, now, &screen.player, browser.chip.filter(|_| !peeks), &controls_view::keys(pad, hints));
        }
        let take = match browser.check {
            At::Chip => "Open",
            At::Page => "Done",
            At::Elsewhere if browser.on_now => "Pause / play",
            At::Elsewhere => if settings { "Change" } else { "Select" },
        };
        stay_view::paint(canvas, fonts, &screen.stay, hints, take, crate::grid::back_word(browser, pad), now.episode, on_song);
        screen.finish();
    }

    let mut sprites = nine(ROUND_AT, on_screen([0.0, 0.0, PANEL[0] as f32, PANEL[1] as f32]), [PAGE_GROUND[0], PAGE_GROUND[1], PAGE_GROUND[2], look.ground.max(222)]);
    let mut over = Vec::new();
    if peeks || checks || browser.chip.is_some() {
        // Looked at from outside, read as a whole, or on a switch of the bar, which has its ring painted.
    } else if browser.check == At::Chip {
        over.extend(nine(RING_AT, on_screen(grown(check_view::chip_rect(&screen.fonts), 5)), WHITE));
    } else if browser.on_now {
        over.extend(nine(RING_AT, on_screen([4.0, (BAR + 5) as f32, PANEL[0] as f32 - 8.0, (BAR_TALL - 8) as f32]), WHITE));
    } else if browser.tabs && browser.detail.is_none() {
        over.extend(nine(RING_AT, on_screen(kind_rect(browser.kinds, browser.tab)), WHITE));
    } else {
        match &browser.detail {
            // Its two buttons are round: their rings are painted.
            Some(detail) => {
                if detail.button.is_none() && listing.as_ref().is_some_and(|listing| !listing.rows.is_empty()) {
                    sprites.extend(nine(ROUND_AT, on_screen(song_rect(detail.at - detail.first)), FOCUS));
                }
            }
            None if sought.is_some() => {
                if let Some((found, _)) = &sought {
                    let places = found.places();
                    match places.get(browser.search.at.min(places.len().saturating_sub(1))) {
                        Some((column, row)) if browser.search.in_results => sprites.extend(nine(ROUND_AT, on_screen(hit_rect(*column, *row)), FOCUS)),
                        _ => {
                            let area = letter_rect(browser.search.cell % CELLS);
                            sprites.extend(nine(ROUND_AT, on_screen(area), [120, 120, 120, 255]));
                            over.extend(nine(RING_AT, on_screen(grown(area, 3)), WHITE));
                        }
                    }
                }
            }
            None if settings && !lines.is_empty() => sprites.extend(nine(ROUND_AT, on_screen(row_of_settings(browser.setting.min(lines.len() - 1))), FOCUS)),
            None if !cards.is_empty() => {
                let (area, side) = if at_home { (shelf_rect(on_shelf, on_slot, scroll), SHELF_SIDE) } else { (grid_rect(browser.at().min(cards.len() - 1) - browser.first_row() * COLUMNS), GRID_SIDE) };
                sprites.extend(nine(ROUND_AT, on_screen(area), FOCUS));
                // The card that adds a playlist plays nothing.
                if cards.get(browser.at()).is_none_or(|card| card.uri != crate::tube::ADD) {
                    let foot = 8.0 + side as f32 - 52.0;
                    over.push(disc(on_screen([area[0] + foot, area[1] + foot, 44.0, 44.0]), WHITE));
                }
            }
            None => {}
        }
    }
    sprites.push(whole(PAGE, on_screen([0.0, 0.0, PANEL[0] as f32, PANEL[1] as f32])));
    sprites.extend(over);
    if !checks && !now.uri.is_empty() {
        let done = if now.length > 0.0 { (now.seconds / now.length).clamp(0.0, 1.0) as f32 } else { 0.0 };
        let wide = PANEL[0] as f32;
        sprites.extend([block(on_screen([0.0, BAR as f32, wide, 3.0]), [90, 90, 90, 255]), block(on_screen([0.0, BAR as f32, wide * done, 3.0]), RED)]);
        let elapsed = clock(now.seconds);
        let [x, y, ..] = on_screen([TIME_AT - elapsed.len() as f32 * DIGIT[0], (BAR + 23) as f32, 0.0, 0.0]);
        sprites.extend(digits(&elapsed, x, y));
    }
    sprites
}

/// Where how far it is ends and how long it is begins, on the bar.
const TIME_AT: f32 = 262.0;
/// Where the volume begins.
const VOLUME_AT: f32 = 1168.0;

fn paint_side(canvas: &mut Canvas, fonts: &Fonts, browser: &Browser, pad: bool) {
    crate::ytmusic::draw_sign(canvas, 26.0, 20.0, 32.0);
    canvas.text(fonts, Face::Bold, 23.0, 68.0, 45.0, WHITE, "Music");
    canvas.fill([SIDE, 0, 1, BAR], LINE);
    for kind in browser.kinds {
        let [x, y, w, h] = rect(kind_rect(browser.kinds, *kind));
        let chosen = *kind == browser.tab;
        if chosen {
            canvas.round([x, y, w, h], 8.0, CHOSEN);
        }
        kind_sign(canvas, *kind, (x + 28) as f32, y as f32 + h as f32 / 2.0, chosen);
        canvas.text(fonts, if chosen { Face::Bold } else { Face::Regular }, 19.0, (x + 58) as f32, (y + 31) as f32, WHITE, TABS[*kind]);
    }
    if pad {
        // Under the last of them: what turns them.
        let y = (KIND_TOP + browser.kinds.len() as i32 * KIND_STEP + 14) as f32;
        key(canvas, fonts, "LB", 24.0, y);
        let x = 24.0 + key_width(fonts, "LB") + 6.0;
        key(canvas, fonts, "RB", x, y);
        canvas.text(fonts, Face::Regular, 16.0, x + key_width(fonts, "RB") + 10.0, y + 19.0, QUIET, "Up / down");
    }
}

/// The sign of a kind, in thin lines, or filled for the one in view.
fn kind_sign(canvas: &mut Canvas, kind: usize, cx: f32, cy: f32, chosen: bool) {
    let around = |half: f32| [(cx - half) as i32, (cy - half) as i32, (half * 2.0) as i32, (half * 2.0) as i32];
    match kind {
        HOME => section_sign(canvas, 0, cx, cy, 23.0, WHITE, CHOSEN, chosen),
        SEARCH => section_sign(canvas, 1, cx, cy, 23.0, WHITE, CHOSEN, chosen),
        crate::browse::PLAYLISTS => {
            for (row, wide) in [(-7, 20), (-1, 20), (5, 11)] {
                canvas.fill([cx as i32 - 10, cy as i32 + row, wide, 2], WHITE);
            }
            canvas.play_sign(cx + 4.0, cy + 2.0, 9.0, WHITE);
        }
        crate::browse::PODCASTS => {
            canvas.ring(around(10.0), 10.0, 2.0, WHITE);
            canvas.circle(cx, cy - 1.0, 3.5, WHITE);
            canvas.fill([cx as i32 - 1, cy as i32, 2, 10], WHITE);
        }
        crate::browse::ALBUMS => {
            canvas.ring(around(10.0), 10.0, 2.0, WHITE);
            canvas.circle(cx, cy, if chosen { 5.0 } else { 3.0 }, WHITE);
        }
        _ => {
            for (row, knob) in [(-7, 4), (0, -5), (7, 1)] {
                canvas.fill([cx as i32 - 10, cy as i32 + row - 1, 20, 2], WHITE);
                canvas.circle(cx + knob as f32, cy + row as f32, 3.5, WHITE);
            }
        }
    }
}

fn paint_field(canvas: &mut Canvas, fonts: &Fonts, browser: &Browser, sought: Option<&(std::sync::Arc<Found>, State)>) {
    let [x, y, w, h] = FIELD;
    canvas.round(FIELD, 8.0, FIELD_GROUND);
    canvas.ring(FIELD, 8.0, 1.0, [255, 255, 255, 50]);
    section_sign(canvas, 1, (x + 27) as f32, (y + h / 2) as f32, 19.0, QUIET, CHOSEN, false);
    let (left, base) = ((x + 54) as f32, (y + 29) as f32);
    let typed = &browser.search.text;
    let Some((found, state)) = sought.filter(|_| !typed.is_empty()) else {
        canvas.text(fonts, Face::Regular, 18.0, left, base, QUIET, "Search songs, albums, artists, podcasts");
        return;
    };
    let end = canvas.text_in(fonts, Face::Regular, 19.0, left, base, (w - 80) as f32, WHITE, typed);
    canvas.fill([end as i32 + 3, y + 11, 2, 22], WHITE);
    let said = match state {
        State::Looking => "Searching...".to_string(),
        State::Done if !found.is_empty() => format!("{} found", found.len()),
        _ => String::new(),
    };
    canvas.text(fonts, Face::Regular, 16.0, (x + w + 20) as f32, base, QUIET, &said);
}

fn paint_shelves(canvas: &mut Canvas, fonts: &Fonts, covers: &Covers, shelves: &[Shelf], scroll: i32, library: &Library) {
    if shelves.is_empty() {
        return middle_words(canvas, fonts, if library.version() < 3 { "Loading..." } else { "YouTube Music did not answer: look at your connection" });
    }
    for (number, shelf) in shelves.iter().enumerate() {
        let top = TOP + number as i32 * SHELF_ALL - scroll;
        if top < TOP || top + SHELF_ALL > BAR + 4 {
            continue;
        }
        canvas.text(fonts, Face::Bold, 27.0, (L + 8) as f32, (top + 25) as f32, WHITE, shelf.title);
        for (slot, card) in shelf.cards.iter().enumerate() {
            card_of(canvas, fonts, covers, card, rect(shelf_rect(number, slot, scroll)), SHELF_SIDE);
        }
    }
}

/// A cover with its name and who it is by under it.
fn card_of(canvas: &mut Canvas, fonts: &Fonts, covers: &Covers, card: &Entry, [x, y, ..]: [i32; 4], side: u32) {
    let (left, under, room) = ((x + 8) as f32, y + 8 + side as i32, side as f32);
    cover(canvas, covers, card, x + 8, y + 8, side, 6.0);
    canvas.text_in(fonts, Face::Bold, 16.0, left, (under + 22) as f32, room, WHITE, &cues::clean(&card.title));
    canvas.text_in(fonts, Face::Regular, 15.0, left, (under + 42) as f32, room, QUIET, &cues::clean(&card.by));
}

fn paint_covers(canvas: &mut Canvas, fonts: &Fonts, covers: &Covers, browser: &Browser, cards: &[Entry], library: &Library) {
    if cards.is_empty() {
        return middle_words(canvas, fonts, if library.version() < 3 { "Loading..." } else { "Nothing here yet" });
    }
    let words = format!("{} - {} of {}", browser.first_row() * COLUMNS + 1, ((browser.first_row() + GRID_ROWS) * COLUMNS).min(cards.len()), cards.len());
    canvas.text(fonts, Face::Regular, 16.0, R as f32 - fonts.width(Face::Regular, 16.0, &words), 43.0, QUIET, &words);
    for (slot, card) in cards.iter().skip(browser.first_row() * COLUMNS).take(GRID_ROWS * COLUMNS).enumerate() {
        card_of(canvas, fonts, covers, card, rect(grid_rect(slot)), GRID_SIDE);
    }
}

fn middle_words(canvas: &mut Canvas, fonts: &Fonts, words: &str) {
    canvas.text_mid(fonts, Face::Regular, 22.0, (L + R) as f32 / 2.0, 330.0, QUIET, words);
}

#[allow(clippy::too_many_arguments)]
fn paint_opened(canvas: &mut Canvas, fonts: &Fonts, covers: &Covers, detail: &Detail, listing: &Listing, now: &Now, browser: &Browser, peeks: bool) {
    let [x, y] = HEAD_AT;
    let (middle, room) = (x as f32 + HEAD_SIDE as f32 / 2.0, HEAD_SIDE as f32 + 30.0);
    cover(canvas, covers, &detail.head, x, y, HEAD_SIDE, 8.0);
    let under = y + HEAD_SIDE as i32;
    let title = fonts.fit(Face::Bold, 25.0, &cues::clean(&detail.head.title), room);
    canvas.text_mid(fonts, Face::Bold, 25.0, middle, (under + 40) as f32, WHITE, &title);
    let by = fonts.fit(Face::Bold, 15.0, &cues::clean(&detail.head.by), room);
    canvas.text_mid(fonts, Face::Bold, 15.0, middle, (under + 68) as f32, WHITE, &by);
    let (kind, thing) = match detail.kind {
        Kind::Playlist | Kind::Liked => ("Playlist", "song"),
        Kind::Album => ("Album", "song"),
        Kind::Show => ("Podcast", "episode"),
    };
    let count = listing.rows.len();
    let long: f64 = listing.rows.iter().map(|row| row.seconds).sum::<f64>() / 60.0;
    canvas.text_mid(fonts, Face::Regular, 16.0, middle, (under + 95) as f32, QUIET, kind);
    if count > 0 {
        let long = match long as u64 {
            0 => String::new(),
            minutes if minutes < 60 => format!(" \u{2022} {minutes} minutes"),
            minutes => format!(" \u{2022} {} h {} min", minutes / 60, minutes % 60),
        };
        let plus = if listing.done { "" } else { "+" };
        canvas.text_mid(fonts, Face::Regular, 16.0, middle, (under + 118) as f32, QUIET, &format!("{count}{plus} {thing}{}{long}", if count == 1 { "" } else { "s" }));
    }
    let [px, py, pw, _] = PLAY;
    canvas.circle(px + pw / 2.0, py + pw / 2.0, pw / 2.0, WHITE);
    canvas.play_sign(px + 25.0, py + 21.0, 30.0, BLACK);
    let [mx, my, mw, _] = MIX;
    canvas.circle(mx + mw / 2.0, my + mw / 2.0, mw / 2.0, if now.shuffle { [120, 120, 120, 255] } else { [48, 48, 48, 255] });
    shuffle_sign(canvas, mx + mw / 2.0, my + mw / 2.0, 26.0, WHITE);
    match detail.button.filter(|_| !peeks && !browser.on_now && browser.chip.is_none()) {
        Some(0) => round_ring(PLAY, canvas),
        Some(_) => round_ring(MIX, canvas),
        None => {}
    }
    if listing.rows.is_empty() {
        let words = match (&listing.failed, listing.done) {
            (Some(_), _) => "What is in this one did not come",
            (None, false) => "Loading...",
            (None, true) => "Nothing in here can be played",
        };
        return canvas.text_mid(fonts, Face::Regular, 22.0, (ROWS_LEFT + R) as f32 / 2.0, 330.0, QUIET, words);
    }
    let shown = format!("{} - {} of {count}{}", detail.first + 1, (detail.first + LIST_ROWS).min(count), if listing.done { "" } else { "+" });
    canvas.text(fonts, Face::Regular, 16.0, R as f32 - fonts.width(Face::Regular, 16.0, &shown), 43.0, QUIET, &shown);
    for (at, row) in listing.rows.iter().enumerate().skip(detail.first).take(LIST_ROWS) {
        song(canvas, fonts, covers, row, rect(song_rect(at - detail.first)), !now.uri.is_empty() && now.uri == row.uri, (detail.kind == Kind::Album).then_some(at + 1));
    }
}

/// A song in a list: its cover or its number, its name over who it is by, how long it is.
fn song(canvas: &mut Canvas, fonts: &Fonts, covers: &Covers, row: &Entry, [x, y, w, h]: [i32; 4], playing: bool, number: Option<usize>) {
    if playing {
        canvas.round([x, y, w, h], 6.0, [255, 255, 255, 28]);
    }
    let middle = y + h / 2;
    match number {
        Some(_) if playing => bars(canvas, x + 32, middle),
        Some(number) => canvas.text_mid(fonts, Face::Regular, 18.0, (x + 36) as f32, (middle + 6) as f32, QUIET, &number.to_string()),
        None => {
            thumb(canvas, covers, row, x + 12, middle - THUMB as i32 / 2);
            if playing {
                canvas.round([x + 12, middle - THUMB as i32 / 2, THUMB as i32, THUMB as i32], 4.0, [0, 0, 0, 150]);
                bars(canvas, x + 32, middle);
            }
        }
    }
    let length = if row.seconds > 0.0 { clock(row.seconds) } else { String::new() };
    canvas.text(fonts, Face::Regular, 17.0, (x + w - 16) as f32 - fonts.width(Face::Regular, 17.0, &length), (middle + 6) as f32, QUIET, &length);
    let (left, room) = ((x + 76) as f32, (w - 76 - 90) as f32);
    canvas.text_in(fonts, Face::Bold, 18.0, left, (middle - 3) as f32, room, WHITE, &cues::clean(&row.title));
    canvas.text_in(fonts, Face::Regular, 16.0, left, (middle + 20) as f32, room, QUIET, &cues::clean(&row.by));
}

/// Three level bars: this one plays.
fn bars(canvas: &mut Canvas, x: i32, middle: i32) {
    for (at, tall) in [(0, 10), (7, 20), (14, 14)] {
        canvas.fill([x + at - 6, middle + 10 - tall, 4, tall], WHITE);
    }
}

fn paint_sought(canvas: &mut Canvas, fonts: &Fonts, covers: &Covers, browser: &Browser, found: &Found, state: &State) {
    for at in 0..CELLS {
        let [x, y, w, h] = rect(letter_rect(at));
        canvas.round([x, y, w, h], 6.0, TILE_GROUND);
        let (middle, base) = (x as f32 + w as f32 / 2.0, (y + 19) as f32);
        match cell(at) {
            Cell::Letter(letter) => canvas.text_mid(fonts, Face::Bold, 17.0, middle, base, WHITE, &letter.to_ascii_uppercase().to_string()),
            Cell::Space => canvas.text_mid(fonts, Face::Bold, 15.0, middle, base - 1.0, WHITE, "space"),
            Cell::Delete => canvas.text_mid(fonts, Face::Bold, 15.0, middle, base - 1.0, WHITE, "delete"),
        }
    }
    if found.is_empty() {
        let words = match state {
            State::Looking => "Searching...".to_string(),
            State::Failed(_) => "No answer: change the words to ask again".to_string(),
            State::Done => format!("No results for \"{}\"", browser.search.text.trim()),
            _ => "Pick letters: songs, albums, playlists and podcasts appear here".to_string(),
        };
        return canvas.text_mid(fonts, Face::Regular, 22.0, (L + R) as f32 / 2.0, 410.0, QUIET, &words);
    }
    for (column, hits) in found.kinds.iter().enumerate() {
        let [x, ..] = hit_rect(column, 0);
        canvas.text(fonts, Face::Bold, 20.0, x + 6.0, (FOUND_TOP + 18) as f32, if hits.is_empty() { DIM } else { WHITE }, KINDS[column]);
        for (row, hit) in hits.iter().take(SHOWN).enumerate() {
            let [x, y, w, h] = rect(hit_rect(column, row));
            let side = 60;
            cover(canvas, covers, &small(&hit.entry), x + 8, y + (h - side) / 2, side as u32, 4.0);
            let (left, room) = ((x + 80) as f32, (w - 90) as f32);
            canvas.text_in(fonts, Face::Bold, 17.0, left, (y + 34) as f32, room, WHITE, &cues::clean(&hit.entry.title));
            canvas.text_in(fonts, Face::Regular, 15.0, left, (y + 56) as f32, room, QUIET, &cues::clean(&hit.entry.by));
        }
    }
}

/// What plays, large, beside what comes next.
fn paint_large(canvas: &mut Canvas, fonts: &Fonts, covers: &Covers, now: &Now, player: &crate::model::View) {
    let side = NOW_SIDE as i32;
    cover(canvas, covers, &Entry { image: now.cover.clone(), ..Entry::default() }, L + (NEXT_LEFT - L - side) / 2, TOP + 12, NOW_SIDE, 8.0);
    canvas.text(fonts, Face::Bold, 16.0, (NEXT_LEFT + 12) as f32, (TOP + 24) as f32, WHITE, "UP NEXT");
    canvas.fill([NEXT_LEFT, TOP + 38, R - NEXT_LEFT, 1], LINE);
    canvas.fill([NEXT_LEFT, TOP + 37, 92, 2], WHITE);
    let playing = Entry { title: now.title.clone(), by: now.by.clone(), image: now.cover.clone(), seconds: now.length, ..Entry::default() };
    for (slot, entry) in std::iter::once(&playing).chain(player.queue.iter()).take(NEXT_SHOWN + 1).enumerate() {
        song(canvas, fonts, covers, entry, [NEXT_LEFT, TOP + 46 + slot as i32 * NEXT_STEP, R - NEXT_LEFT, NEXT_STEP - 3], slot == 0, None);
    }
}

fn paint_bar(canvas: &mut Canvas, fonts: &Fonts, covers: &Covers, now: &Now, player: &crate::model::View, on: Option<usize>, keys: &controls_view::Keys) {
    canvas.fill([0, BAR, PANEL[0] as i32, BAR_TALL], BAR_GROUND);
    let cy = (BAR + BAR_TALL / 2) as f32;
    let idle = now.uri.is_empty();
    let ink = if idle { DIM } else { WHITE };
    // Each of the three with its key under it.
    let sign = cy - 15.0;
    skip_sign(canvas, 44.0, sign, 22, false, ink);
    if now.paused || idle {
        canvas.play_sign(94.0, sign - 12.0, 24.0, ink);
    } else {
        canvas.pause_sign(91.0, sign - 11.0, 22.0, ink);
    }
    skip_sign(canvas, 158.0, sign, 22, true, ink);
    controls_view::before_key(canvas, fonts, &keys.before, 44.0, cy + 4.0);
    for (name, middle) in [(&keys.pause, 102.0), (&keys.next, 158.0)] {
        key(canvas, fonts, name, middle - key_width(fonts, name) / 2.0, cy + 4.0);
    }
    controls_view::volume(canvas, fonts, keys, now.volume, VOLUME_AT, cy as i32 - 13, 70);
    if idle {
        canvas.text_mid(fonts, Face::Regular, 18.0, PANEL[0] as f32 / 2.0, cy + 6.0, QUIET, "Nothing is playing: pick something above");
    } else {
        canvas.text(fonts, Face::Regular, 17.0, TIME_AT + 6.0, cy + 7.0, QUIET, &format!("/ {}", clock(now.length)));
        let (left, room) = (440, 640.0);
        cover(canvas, covers, &Entry { image: now.cover.clone(), ..Entry::default() }, left, BAR + 12, 50, 4.0);
        canvas.text_in(fonts, Face::Bold, 18.0, (left + 66) as f32, cy - 2.0, room, WHITE, &cues::clean(&now.title));
        canvas.text_in(fonts, Face::Regular, 16.0, (left + 66) as f32, cy + 20.0, room, QUIET, &cues::clean(&now.by));
    }
    let modes = player.modes;
    let (shuffle, repeat) = (modes.is_some_and(|modes| modes.shuffle), modes.map_or(Repeat::Off, |modes| modes.repeat));
    let [sx, sy] = switch_at(crate::modes::SHUFFLE);
    shuffle_sign(canvas, sx, sy, 26.0, if shuffle { WHITE } else { DIM });
    let [rx, ry] = switch_at(crate::modes::REPEAT);
    repeat_sign(canvas, fonts, rx, ry, 26.0, if repeat == Repeat::Off { DIM } else { WHITE }, repeat == Repeat::One);
    if let Some(chip) = on {
        let [x, y] = switch_at(chip);
        canvas.ring([x as i32 - 25, y as i32 - 25, 50, 50], 25.0, 3.0, WHITE);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_part_of_the_page_ends_over_the_bar_and_keeps_to_its_side() {
        let within = |[x, y, w, h]: [f32; 4]| x >= L as f32 && x + w <= R as f32 + 1.0 && y >= TOP as f32 && y + h <= BAR as f32;
        assert!(within(shelf_rect(1, SHELF - 1, 0)) && within(shelf_rect(4, 0, scroll_of(4))) && within(grid_rect(COLUMNS * GRID_ROWS - 1)));
        assert!(within(song_rect(LIST_ROWS - 1)) && within(row_of_settings(1 + crate::prefs::ROWS - 1)) && within(hit_rect(KINDS.len() - 1, SHOWN - 1)));
        assert!((0..CELLS).all(|at| within(letter_rect(at)) && letter_rect(at)[1] + letter_rect(at)[3] <= FOUND_TOP as f32));
        assert!(within(PLAY) && within(MIX) && MIX[0] + MIX[2] < ROWS_LEFT as f32 && PLAY[0] + PLAY[2] + 10.0 < MIX[0] + 5.0);
        assert!(TOP + 12 + NOW_SIDE as i32 <= BAR && TOP + 46 + (NEXT_SHOWN as i32 + 1) * NEXT_STEP <= BAR && BAR + BAR_TALL <= HINTS_TOP);
        let last = kind_rect(&crate::browse::ORDER, *crate::browse::ORDER.last().unwrap());
        assert!(last[1] + last[3] + 50.0 <= BAR as f32 && last[0] + last[2] < SIDE as f32);
        // The volume, between the song and the two switches at the bar's end.
        let fonts = Fonts::load().expect("a font");
        let keyboard = Hints::keyboard("P".into(), ["PgUp".into(), "PgDn".into()], ["[".into(), "]".into()]);
        for keys in [controls_view::keys(true, &Hints::pad()), controls_view::keys(false, &keyboard)] {
            let end = VOLUME_AT + controls_view::volume_width(&fonts, &keys, 70);
            assert!(end + 8.0 <= switch_at(0)[0] - 25.0, "{end}");
        }
    }
}
