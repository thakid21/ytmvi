//! YouTube Music Premium radio station state machine: native radio menu panel, live settings,
//! vehicle radio acoustics, automatic on-foot Clef headphones handoff, Driving widget, and phone app.

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use crate::audio::RATE;
use crate::browse::{self, Asked, Browser, Key, SETTINGS};
use crate::check::At;
use crate::checker::{Checker, Station};
use crate::config::Config;
use crate::covers::Covers;
use crate::cues::{self, Cue};
use crate::glass::Did;
use crate::grid;
use crate::keys::{self, Keyboard};
use crate::larp::sprite::Picture;
use crate::library::{Library, Source};
use crate::model::{App, Now};
use crate::paint::clock;
use crate::phone::Phone;
use crate::plugin::{FIRST, LINE, OTHER_RADIOS, RADIO, STATION_GAIN, STATION_TUNED};
use crate::prefs::{self, Prefs};
use crate::screen::{self, HEIGHT, Hints, Look, Screen, WIDTH};
use crate::sound::Sound;
use crate::stay::{self, Act, Stay};
use crate::{folder, larp, listen, subtitles, vicehook, ytmusic};

const UPDATE_EVERY: Duration = Duration::from_millis(100);
const MENU_STANDS: Duration = Duration::from_millis(500);
const OFF_AFTER: Duration = Duration::from_millis(400);
const SAID_FOR: Duration = Duration::from_millis(2200);
const LINE_SHORTEST: f64 = 300.0;
const LINE_LONGEST: f64 = 30_000.0;
const TUNE_FILE: &str = "tune.txt";
const TITLE_LETTERS: usize = 40;
/// Single YouTube Music Premium account row above the 10 live settings rows (11 rows total).
const ACCOUNT_ROWS: usize = 1;

pub const NO_HEADPHONES: &str = "Buy headphones first";
pub const NO_RADIO: &str = "No radio here: buy headphones";
pub const PUTTING_ON: &str = "Putting your headphones on";
pub const PUT_THEM_ON: &str = "Put your headphones on first";
pub const NOT_TUNED: &str = "Your headphones could not be tuned";

pub struct Car {
    hash: u32,
    sound: Arc<Sound>,
    library: Arc<Library>,
    covers: Arc<Covers>,
    browser: Browser,
    screen: Option<Screen>,
    pictures: [Option<(Picture, u32)>; screen::PANELS],
    widget: Option<(Picture, u32)>,
    shown: bool,
    subtitles: bool,
    can_say: bool,
    tuned: bool,
    on_at: Option<Instant>,
    in_car: bool,
    was_in_car: bool,
    widget_shown: bool,
    updated_at: Option<Instant>,
    named: Option<(String, bool, u8, App)>,
    menu_since: Option<Instant>,
    seen: Option<(String, bool)>,
    said_until: Option<Instant>,
    cues: (String, Vec<Cue>),
    lyrics: crate::lyrics::Lyrics,
    awaited: bool,
    line: Option<usize>,
    handle: u32,
    demo: Option<(Now, Instant)>,
    landed: bool,
    stood_in: bool,
    toast: Option<(String, Instant)>,
    prefs: Prefs,
    prefs_file: std::path::PathBuf,
    phone: Option<Phone>,
    stay: Stay,
    ways: Option<crate::hold::Ways>,
    telling: bool,
    putting_on: Option<(larp::ears::PuttingOn, Asked)>,
    checker: Checker,
    menu_line: (String, bool),
}

impl Car {
    #[allow(clippy::too_many_arguments)]
    pub fn new(hash: u32, sound: Arc<Sound>, library: Arc<Library>, covers: Arc<Covers>, can_say: bool, demo: bool, prefs: Prefs, prefs_file: std::path::PathBuf) -> Car {
        let mut screen = Screen::new(covers.clone());
        if let Some(screen) = &mut screen {
            screen.paint_apart(|run| crate::plugin::work(run));
        }
        if screen.is_none() {
            vicehook::log("YouTube Music: no system font found; native radio panel disabled");
        }
        // Pre-warm Home mixes, playlists (which also queues Liked Songs + private playlists), albums, podcasts, recent.
        for source in [Source::Playlists, Source::Home, Source::Albums, Source::Shows, Source::Recent] {
            library.get(&source);
        }
        let browser = Browser::on(browse::HOME, ACCOUNT_ROWS + prefs::ROWS);
        STATION_GAIN.store(prefs.gain().to_bits(), Ordering::SeqCst);
        OTHER_RADIOS.store(prefs.keep_car_radio, Ordering::SeqCst);
        crate::limit::choose(prefs.player);
        Car {
            hash,
            sound,
            library,
            covers,
            browser,
            screen,
            pictures: [None; screen::PANELS],
            widget: None,
            shown: false,
            subtitles: prefs.episodes() || prefs.songs(),
            can_say,
            tuned: false,
            on_at: None,
            in_car: false,
            was_in_car: false,
            widget_shown: false,
            updated_at: None,
            named: None,
            menu_since: None,
            seen: None,
            said_until: None,
            cues: Default::default(),
            lyrics: crate::lyrics::Lyrics::new(folder::data().join("lyrics"), vicehook::log),
            awaited: false,
            line: None,
            handle: 0,
            demo: demo.then(|| (crate::demo::first(), Instant::now())),
            landed: false,
            stood_in: false,
            toast: None,
            prefs,
            prefs_file,
            phone: None,
            stay: Stay::default(),
            ways: None,
            telling: false,
            putting_on: None,
            checker: Checker::default(),
            menu_line: Default::default(),
        }
    }

    fn side(&self) -> Arc<crate::model::View> {
        self.sound.tube().view()
    }

    fn browser_on(&self, tab: usize) -> Browser {
        let mut browser = Browser::on(tab, ACCOUNT_ROWS + prefs::ROWS);
        browser.only(self.browser.kinds);
        browser
    }

    fn ask_tube(&self, asked: &Asked) -> Option<String> {
        let tube = self.sound.tube();
        match asked {
            Asked::Chip(crate::modes::SHUFFLE) | Asked::Shuffle => Some(tube.flip_shuffle()),
            Asked::Chip(_) => Some(tube.step_repeat()),
            Asked::Device(_) => Some("Playing in this vehicle / headphones".to_string()),
            Asked::Pause if tube.now().uri.is_empty() => Some("Pick something to play".to_string()),
            Asked::Add => Some(tube.add_link(crate::clipboard::text().as_deref())),
            Asked::Play { .. } | Asked::Pause | Asked::Setting(_) | Asked::Nothing => None,
        }
    }

    fn station(&self, config: &Config) -> String {
        if config.station_name.is_empty() { ytmusic::STATION.to_string() } else { config.station_name.clone() }
    }

    fn now(&self) -> Now {
        match &self.demo {
            Some((now, since)) if !now.paused => Now { seconds: (now.seconds + since.elapsed().as_secs_f64()) % now.length.max(1.0), ..now.clone() },
            Some((now, _)) => now.clone(),
            None => self.sound.now(),
        }
    }

    pub fn frame(&mut self, keyboard: &Keyboard, config: &Config) {
        self.headphones(config);
        let now = self.now();
        let on_phone = self.on_phone(keyboard, config, &now);
        let acts = self.drive(keyboard, config, on_phone);
        self.tell_the_game(keyboard);
        let wheel_held = keyboard.menu() && !on_phone && !self.stay.is_inside();
        if self.updated_at.is_none_or(|at| at.elapsed() >= UPDATE_EVERY) {
            self.updated_at = Some(Instant::now());
            self.update(config, &now, wheel_held);
        }
        let shown = self.stay.is_shown();
        if shown != self.shown {
            self.shown = shown;
            vicehook::log(if shown { "YouTube Music: panel shown" } else { "YouTube Music: panel hidden" });
            if shown && !std::mem::replace(&mut self.landed, true) && self.demo.is_none() && !self.sound.tube().signed_in() {
                self.browser = self.browser_on(SETTINGS);
                self.browser.look();
                vicehook::log("YouTube Music: not signed in yet -> opening Settings tab for one-time Premium sign-in");
            }
        }
        self.browser.devices = self.side().devices.len();
        let said = self.act(acts, keyboard, config);
        let news = self.sound.tube().take_news().or_else(|| self.take_news(&now));
        if let Some(text) = said.or(news) {
            if shown && self.screen.is_some() {
                self.toast = Some((text, Instant::now() + SAID_FOR));
            } else {
                self.say_marked(&larp::subtitle::sung(&self.station(config), &cues::clean(&text)), &text, SAID_FOR);
            }
        }
        let opening = crate::rest::panel(shown, self.tuned, self.screen.as_mut(), &mut self.pictures, &self.covers);
        if shown {
            self.show(keyboard, config, &now);
        } else {
            self.toast = None;
        }
        crate::rest::opened(opening, self.screen.as_ref());
        self.show_widget(keyboard, on_phone, &now);
        self.lines(config, &self.now());
    }

    fn queue_it(&mut self) -> Option<String> {
        let browser = &self.browser;
        match crate::queue::song_on(browser, &self.library) {
            Some(song) => {
                vicehook::log(&format!("YouTube Music: queue: adding {}", song.title));
                Some(self.sound.tube().add(&song))
            }
            None if let Some(said) = self.remove_link() => Some(said),
            None if browser.detail.is_none() && !browser.on_now && browser.chip.is_none() && browser.device.is_none() && browser.tab != SETTINGS => {
                Some("Open it and hold on a song to queue that one".to_string())
            }
            None => None,
        }
    }

    fn remove_link(&self) -> Option<String> {
        let browser = &self.browser;
        let on_a_cover = browser.detail.is_none() && !browser.on_now && !browser.tabs && browser.chip.is_none() && browser.device.is_none();
        let cards = if on_a_cover { browser.cards(&self.library) } else { Vec::new() };
        self.sound.tube().remove_link(&cards.get(browser.at())?.uri)
    }

    fn update(&mut self, config: &Config, now: &Now, wheel_held: bool) {
        crate::search::configure(config.search_pause, self.demo.is_some());
        if config.debug
            && let Ok(asked) = std::fs::read_to_string(folder::data().join(TUNE_FILE))
        {
            let _ = std::fs::remove_file(folder::data().join(TUNE_FILE));
            if asked.trim() == "inplace" {
                larp::sprite::replace_in_place(true);
            }
            if asked.trim() == "ytm" || asked.trim() == "youtube" {
                vicehook::log(&format!("debug: tuning car to YouTube Music: {}", larp::tune_in(self.hash)));
                self.browser = self.browser_on(browse::HOME);
            }
        }
        let (tuned, in_car, on) = {
            let Ok(guard) = RADIO.lock() else {
                return;
            };
            let Some(radio) = guard.as_ref() else {
                return;
            };
            let (in_car, on) = radio.plays(self.hash);
            (radio.tuned() == Some(self.hash), in_car, on)
        };
        let was_on = self.is_on();
        let left_car = self.was_in_car && !in_car;
        self.in_car = in_car;
        self.was_in_car = in_car;
        if on {
            self.on_at = Some(Instant::now());
        }
        if was_on != self.is_on() {
            vicehook::log(if on { "YouTube Music: radio active on this station" } else { "YouTube Music: radio off or tuned elsewhere" });
        }
        // Seamless vehicle-to-headphones handoff when stepping out on foot with Auto headphones enabled.
        if left_car && self.prefs.auto_headphones && self.tuned && !now.uri.is_empty() && !now.paused && self.putting_on.is_none() && larp::ride() == larp::Ride::OnFoot {
            self.handoff_to_headphones();
        }
        STATION_TUNED.store(tuned, Ordering::SeqCst);
        if tuned != self.tuned {
            self.tuned = tuned;
            vicehook::log(if tuned { "YouTube Music: tuned in" } else { "YouTube Music: tuned out" });
        }
        self.menu_since = if wheel_held { self.menu_since.or_else(|| Some(Instant::now())) } else { None };
        let menu = self.menu_since.map_or(0, |since| if since.elapsed() < MENU_STANDS { 1 } else { 2 });
        let named = Some((now.uri.clone(), now.paused, menu, now.app));
        if self.named == named {
            return;
        }
        let first = first_line(now);
        let second = if self.screen.is_some() { " ".to_string() } else { now.by.clone() };
        let written = RADIO.lock().ok().and_then(|r| r.as_ref().map(|radio| radio.show_song(self.hash, &cues::clean(&first), &second))).unwrap_or(false);
        if self.menu_line != (first.clone(), written) {
            vicehook::log(&format!("menu: station line {first:?}, written: {written}"));
            self.menu_line = (first, written);
        }
        if written {
            self.named = named;
        }
    }

    /// Automatic handoff from vehicle radio to owned Clef headphones when stepping out on foot.
    fn handoff_to_headphones(&mut self) {
        use larp::ears::{self, Ears};
        if larp::carried_on() {
            let _ = larp::tune_headphones(self.hash);
            return;
        }
        match ears::look() {
            Ears::On => {
                let _ = larp::tune_headphones(self.hash);
            }
            Ears::Off => {
                if let Some(putting) = ears::put_on() {
                    vicehook::log("YouTube Music: exited vehicle -> auto-equipping headphones on foot");
                    self.putting_on = Some((putting, Asked::Nothing));
                }
            }
            Ears::Without => {}
        }
    }

    fn is_on(&self) -> bool {
        self.on_at.is_some_and(|at| at.elapsed() < OFF_AFTER)
    }

    fn show_widget(&mut self, keyboard: &Keyboard, on_phone: bool, now: &Now) {
        let wanted = self.prefs.widget && self.tuned && self.in_car && self.is_on() && !self.shown && !on_phone && !keyboard.is_down(keys::LEFT) && larp::hud_may_show();
        #[cfg(feature = "robot")]
        let wanted = wanted && !crate::perf::hides_widget();
        self.widget_shown = false;
        if let Some(screen) = self.screen.as_mut().filter(|_| wanted) {
            let sprites = screen.widget(now, Look::of(&self.prefs), Instant::now());
            if !sprites.is_empty() {
                give(&screen.layers[screen::WIDGET], &mut self.widget);
            }
            if let Some((picture, _)) = self.widget.filter(|_| !sprites.is_empty()) {
                self.widget_shown = true;
                let [left, foot] = larp::hud::place("radio", sprites[0].area[3]).unwrap_or(screen::WIDGET_ELSEWHERE);
                let [across, down] = shape();
                for sprite in sprites {
                    let [x, y, w, h] = sprite.area;
                    let (x, y) = (left + x, foot + y);
                    larp::sprite::draw(picture, [x / WIDTH * across, 0.5 + (y / HEIGHT - 0.5) * down, w / WIDTH * across, h / HEIGHT * down], sprite.color, sprite.part);
                }
            }
        }
        larp::hud::settle();
        crate::rest::widget(self.widget_shown, self.screen.as_mut(), &mut self.widget);
    }

    #[cfg(feature = "robot")]
    pub fn on_screen(&self) -> &'static str {
        match (self.shown, self.stay.is_inside(), self.widget_shown, self.tuned && self.is_on()) {
            (true, true, ..) => "panel",
            (true, false, ..) => "bar",
            (_, _, true, _) => "widget",
            (_, _, _, true) => "playing",
            _ => "off",
        }
    }

    fn idle_words(&self, now: &Now) -> String {
        first_line(now)
    }

    fn show(&mut self, keyboard: &Keyboard, config: &Config, now: &Now) {
        let side = self.side();
        let idle = self.idle_words(now);
        let Some(screen) = &mut self.screen else {
            return;
        };
        let pad = keyboard.pad() || self.stood_in;
        let mut hints = if pad {
            Hints::pad()
        } else {
            let pair = |first: u32, second: u32| [keys::label(first), keys::label(second)];
            Hints::keyboard(keys::label(config.play_pause), pair(config.previous, config.next), pair(config.volume_down, config.volume_up))
        };
        hints.said = self.toast.as_ref().filter(|(_, until)| Instant::now() < *until).map(|(text, _)| text.clone()).unwrap_or_default();
        screen.player = side;
        screen.stay = self.stay.foot(pad, self.prefs.stay());
        let now = &Now { shuffle: screen.player.modes.map_or(now.shuffle, |modes| modes.shuffle), ..now.clone() };
        let mut lines = if self.browser.tab == SETTINGS {
            let account = [ytmusic::account_row(self.sound.tube().signed_in(), &hints.take)];
            screen::lines(&account, &self.prefs)
        } else {
            Vec::new()
        };
        if let Some(line) = lines.get_mut(ACCOUNT_ROWS + prefs::PLAYER_ROW)
            && let Some((core, memory)) = crate::limit::takes()
        {
            line.about = format!("Now: {:.1}% CPU, {memory} MB RAM. {}", f64::from(core) / 10.0, line.about);
        }
        if self.browser.tab == SETTINGS {
            let station = Station { sound: &self.sound, library: &self.library, tuned: self.tuned, demo: self.demo.is_some() };
            screen.checks = self.checker.lines(&station, &hints.take, self.browser.check == At::Page, Instant::now());
        }
        let look = Look::of(&self.prefs);
        let mut sprites = if self.stay.is_inside() { screen.panel(&self.browser, &self.library, now, &hints, &lines, look) } else { Vec::new() };
        if pad && !sprites.is_empty() {
            sprites.extend(screen.over_the_stations());
        }
        if sprites.is_empty() {
            sprites = screen.bar(now, pad, &hints, &idle, look);
        }
        for (number, (layer, held)) in screen.layers.iter().zip(&mut self.pictures).enumerate() {
            if sprites.iter().any(|sprite| sprite.layer == number) {
                let started = Instant::now();
                if give(layer, held) && config.debug {
                    vicehook::log(&format!("YouTube Music: {} ({}x{}) uploaded in {:.1} ms", layer.name, layer.canvas.width, layer.canvas.height, started.elapsed().as_secs_f64() * 1000.0));
                }
            }
        }
        let [across, down] = shape();
        let strength = self.stay.strength(Instant::now());
        for sprite in sprites {
            let Some((picture, _)) = self.pictures[sprite.layer] else {
                continue;
            };
            let ([x, y, w, h], [r, g, b, a]) = (sprite.area, sprite.color);
            larp::sprite::draw(picture, [0.5 + (x / WIDTH - 0.5) * across, 0.5 + (y / HEIGHT - 0.5) * down, w / WIDTH * across, h / HEIGHT * down], [r, g, b, (f32::from(a) * strength) as u8], sprite.part);
        }
    }

    pub fn staying(&self) -> bool {
        self.stay.takes_the_menus_button()
    }

    pub fn leave_phone(&mut self) {
        if let Some(phone) = &mut self.phone {
            phone.leave();
        }
    }

    pub fn on_the_phone(&self) -> bool {
        self.phone.as_ref().is_some_and(Phone::is_open)
    }

    fn on_phone(&mut self, keyboard: &Keyboard, config: &Config, now: &Now) -> bool {
        if !self.prefs.phone {
            if let Some(phone) = &mut self.phone {
                phone.disable();
            }
            return false;
        }
        let side = self.side();
        let phone = self.phone.get_or_insert_with(|| Phone::new(self.covers.clone()));
        phone.set_player(side);
        let asked = phone.frame(keyboard, config, &self.library, now, Look::of(&self.prefs), self.tuned);
        for did in asked {
            let said = match did {
                Did::Asked(asked) => self.ask(asked, config),
                Did::Skip(forward) => {
                    if self.demo.is_none() {
                        self.sound.skip(forward);
                    }
                    Some((if forward { "Next" } else { "Previous" }).to_string())
                }
                Did::Queue(song) => Some(self.sound.tube().add(&song)),
                Did::Nothing | Did::Leave => None,
            };
            if let (Some(said), Some(phone)) = (said, &mut self.phone) {
                vicehook::log(&format!("YouTube Music: phone: {said}"));
                phone.say(said);
            }
        }
        self.on_the_phone()
    }

    fn press(&mut self, key: Key, config: &Config) -> Option<String> {
        let opening = self.browser.device.is_none();
        let asked = grid::press(&mut self.browser, key, &self.library);
        if opening && self.browser.device.is_some() {
            self.browser.device = Some(self.side().devices.iter().position(|device| device.active).unwrap_or(0));
        }
        self.ask(asked, config)
    }

    fn listen(&self) -> Result<Option<larp::ears::PuttingOn>, &'static str> {
        use larp::ears::{self, Ears};
        let (ride, carried) = (larp::ride(), larp::carried_on());
        let through = listen::through(ride, carried, self.tuned, self.sound.now().heard);
        vicehook::log(&format!("YouTube Music: audio output: {through:?}; {}; headphones on: {carried}", larp::ride_told()));
        if through == listen::Through::Already || (through == listen::Through::Vehicle && (larp::tune_vehicle(self.hash) || self.tuned)) {
            return Ok(None);
        }
        match if carried { Ears::On } else { ears::look() } {
            Ears::On => larp::tune_headphones(self.hash).then_some(None).ok_or(NOT_TUNED),
            Ears::Off if self.prefs.auto_headphones => ears::put_on().map(Some).ok_or(PUT_THEM_ON),
            Ears::Off => Err(PUT_THEM_ON),
            Ears::Without => Err(if ride == larp::Ride::OnFoot { NO_HEADPHONES } else { NO_RADIO }),
        }
    }

    fn headphones(&mut self, config: &Config) {
        let Some(on) = self.putting_on.as_mut().and_then(|(putting, _)| putting.done()) else {
            return;
        };
        let asked = self.putting_on.take().map(|(_, asked)| asked);
        if on {
            let _ = larp::tune_headphones(self.hash);
        }
        let said = match (on, asked) {
            (true, Some(Asked::Nothing)) => Some("Headphones tuned to YouTube Music".to_string()),
            (true, Some(asked)) => self.ask(asked, config),
            (true, None) => None,
            (false, _) => Some(PUT_THEM_ON.to_string()),
        };
        let Some(said) = said else {
            return;
        };
        vicehook::log(&format!("YouTube Music: headphones: {said}"));
        if self.on_the_phone()
            && let Some(phone) = &mut self.phone
        {
            phone.say(said);
        } else {
            self.say(&said);
        }
    }

    fn ask(&mut self, asked: Asked, _config: &Config) -> Option<String> {
        if let Some(said) = self.ask_tube(&asked) {
            return Some(said);
        }
        if let Asked::Setting(row) = asked {
            return self.set(row);
        }
        if self.demo.is_some() {
            let now = self.now();
            let (playing, since) = self.demo.as_mut()?;
            let (next, said) = match asked {
                Asked::Play { uri, title, .. } => (Now { shuffle: now.shuffle, ..crate::demo::playing(&uri)? }, format!("Playing {title}")),
                Asked::Shuffle => {
                    let on = !now.shuffle;
                    (Now { shuffle: on, ..now }, format!("Shuffle {}", if on { "on" } else { "off" }))
                }
                Asked::Pause => {
                    let next = Now { paused: !now.paused, ..now };
                    let said = format!("{}  -  {}", if next.paused { "Paused" } else { "Playing" }, place(&next));
                    (next, said)
                }
                _ => return None,
            };
            (*playing, *since) = (next, Instant::now());
            return Some(said);
        }
        let now = self.sound.now();
        let hears = self.tuned && can_hear();
        let plays = match asked {
            Asked::Play { .. } => true,
            Asked::Pause => now.paused || !hears,
            _ => false,
        };
        if plays {
            if let Some((_, waiting)) = &mut self.putting_on {
                *waiting = asked;
                return Some(PUTTING_ON.to_string());
            }
            match self.listen() {
                Ok(None) => {}
                Ok(Some(putting)) => {
                    self.putting_on = Some((putting, asked));
                    return Some(PUTTING_ON.to_string());
                }
                Err(why) => return Some(why.to_string()),
            }
        }
        match asked {
            Asked::Play { uri, context, title } => {
                vicehook::log(&format!("YouTube Music: picked {title} ({uri}){}", context.as_ref().map(|c| format!(" in {c}")).unwrap_or_default()));
                let whole = context.clone().unwrap_or_else(|| uri.clone());
                let head = self
                    .browser
                    .detail
                    .as_ref()
                    .map(|detail| detail.head.clone())
                    .filter(|head| head.uri == whole)
                    .or_else(|| self.library.named(&whole))
                    .filter(|_| context.is_some() || !uri.contains(":track:"));
                let known = if head.is_some() || context.is_some() {
                    let source = if browse::kind_of(&whole) == browse::Kind::Show { Source::Episodes(whole.clone()) } else { Source::Tracks(whole.clone()) };
                    let listing = self.library.get(&source);
                    if !listing.rows.is_empty() { listing.rows.clone() } else { Vec::new() }
                } else {
                    Vec::new()
                };
                self.sound.tube().play(&uri, context.as_deref(), &title, known, head);
                self.stay.picked(Instant::now());
                Some(format!("Playing {title}"))
            }
            Asked::Pause => {
                if plays && !now.paused {
                    return Some(format!("Playing  -  {}", place(&now)));
                }
                let paused = self.sound.toggle_pause() && !plays;
                Some(format!("{}  -  {}", if paused { "Paused" } else { "Playing" }, place(&self.sound.now())))
            }
            _ => None,
        }
    }

    /// Live Settings row pressed: row 0 signs into YouTube Music Premium; rows 1..=10 apply immediately.
    fn set(&mut self, row: usize) -> Option<String> {
        if row < ACCOUNT_ROWS {
            self.library.forget();
            return Some(self.sound.tube().sign_in());
        }
        let said = self.prefs.step(row - ACCOUNT_ROWS)?;
        STATION_GAIN.store(self.prefs.gain().to_bits(), Ordering::SeqCst);
        OTHER_RADIOS.store(self.prefs.keep_car_radio, Ordering::SeqCst);
        crate::limit::choose(self.prefs.player);
        if !self.prefs.phone
            && let Some(phone) = &mut self.phone
        {
            phone.disable();
        }
        if !self.prefs.save(&self.prefs_file) {
            vicehook::log(&format!("YouTube Music: could not save settings to {}", self.prefs_file.display()));
        }
        vicehook::log(&format!("YouTube Music: settings: {said}"));
        self.subtitles = self.prefs.episodes() || self.prefs.songs();
        self.cues.0.clear();
        if !self.subtitles && self.said_until.is_none() {
            self.take_off();
            self.line = None;
        }
        Some(said)
    }

    fn tell_the_game(&mut self, keyboard: &Keyboard) {
        let (told, pad) = (self.stay.told(), keyboard.pad());
        if told == Default::default() {
            if std::mem::take(&mut self.telling) {
                crate::hold::ask(told, pad);
            }
            return;
        }
        if self.ways.is_none() {
            let ways = crate::hold::install();
            vicehook::log(&format!("YouTube Music: panel input hold: {ways:?}"));
            self.ways = Some(ways);
        }
        self.telling = true;
        if self.ways.is_some_and(|ways| ways.serve(pad)) && (!pad || keyboard.pad_is_our_own()) {
            crate::hold::ask(told, pad);
        } else if told.menu || told.hidden & crate::hold::LEFT != 0 {
            crate::hold::ask(Default::default(), pad);
            vicehook::keep_keys_from_game(&stay::KEYS);
            crate::guard::ask(&stay::KEYS, false);
        }
    }

    fn drive(&mut self, keyboard: &Keyboard, config: &Config, on_phone: bool) -> Vec<Act> {
        let now = Instant::now();
        let mut fresh: Vec<u32> = keyboard.fresh().to_vec();
        if self.stay.is_inside() && !keyboard.pad() {
            let before = fresh.len();
            fresh.retain(|key| !self.types(*key, config));
            if fresh.len() != before {
                self.stay.typed(now);
            }
        }
        let stands_in = |key: u32| config.debug && fresh.contains(&key);
        if config.debug && !fresh.is_empty() {
            self.stood_in = fresh.iter().all(|key| [keys::SPACE, 0x46].contains(key));
        }
        let toggle = self.screen.is_some() && self.tuned && fresh.contains(&config.panel);
        let input = stay::Input {
            held: keyboard.menu(),
            fresh: &fresh,
            pad: keyboard.pad(),
            down: &|key| keyboard.is_down(key),
            x: fresh.contains(&keys::PAD_X) || stands_in(keys::SPACE),
            y: fresh.contains(&keys::PAD_Y) || stands_in(0x46),
            toggle,
        };
        let facts = stay::Facts { tuned: self.tuned && self.is_on() && self.screen.is_some(), in_car: !self.stay.asks_for_the_car(toggle) || can_hear(), on_phone, lasts: self.prefs.stay() };
        self.stay.frame(&mut self.browser, &self.library, &input, facts, now)
    }

    fn act(&mut self, acts: Vec<Act>, keyboard: &Keyboard, config: &Config) -> Option<String> {
        if !self.tuned {
            let asked = keyboard.fresh().contains(&config.tune_in) && FIRST.load(Ordering::SeqCst) == self.hash;
            if (asked || keyboard.fresh().contains(&config.play_pause)) && listen::plays_untuned(larp::ride(), larp::carried_on()) {
                return self.ask(Asked::Pause, config);
            }
            return (asked && !larp::tune_in(self.hash)).then(|| format!("{}: get in a vehicle with a radio, or put headphones on, first", self.station(config)));
        }
        let sound = self.sound.clone();
        let skip = |forward: bool| {
            sound.skip(forward);
            (if forward { "Next" } else { "Previous" }).to_string()
        };
        let volume = |up: bool| format!("Volume {}", sound.step_volume(up));
        let seek = |on: bool| {
            if sound.seek_by(if on { config.seek_seconds } else { -config.seek_seconds }) {
                format!("{}{} s  -  {}", if on { '+' } else { '-' }, config.seek_seconds, time(&sound.now()))
            } else {
                "Nothing playing to seek in".to_string()
            }
        };
        let mut said = None;
        for act in acts {
            let told = match act {
                Act::Take => self.press(Key::Take, config),
                Act::Queue => self.queue_it(),
                Act::Pause => self.ask(Asked::Pause, config),
                Act::Track(next) => Some(skip(next)),
                Act::Volume(up) => Some(volume(up)),
                Act::Seek(on) => Some(seek(on)),
                Act::Shown | Act::Entered | Act::Moved | Act::HandedBack | Act::Gone(_) => None,
            };
            vicehook::log(&format!("YouTube Music: panel: {act:?}: on {:?}", grid::stop(&self.browser, &self.library)));
            said = told.or(said);
        }
        let typing = self.stay.is_inside() && self.browser.typing();
        for key in keyboard.fresh() {
            let key = *key;
            if key == config.previous || key == config.next {
                said = Some(skip(key == config.next));
            } else if key == config.volume_down || key == config.volume_up {
                said = Some(volume(key == config.volume_up));
            } else if key == config.play_pause && !typing {
                said = self.ask(Asked::Pause, config);
            } else if key == config.back || key == config.forward {
                said = Some(seek(key == config.forward));
            }
        }
        said
    }

    fn take_news(&mut self, now: &Now) -> Option<String> {
        let state = Some((now.uri.clone(), self.tuned));
        let before = std::mem::replace(&mut self.seen, state.clone())?;
        if !self.tuned || Some(&before) == state.as_ref() || now.uri.is_empty() {
            return None;
        }
        let (uri, tuned) = before;
        if !tuned {
            return Some(place(now));
        }
        (uri != now.uri && !self.widget_shown).then(|| place(now))
    }

    fn say(&mut self, text: &str) {
        self.say_marked(&cues::clean(text), text, SAID_FOR);
    }

    fn say_marked(&mut self, marked: &str, plain: &str, time: Duration) {
        if !self.can_say {
            vicehook::notify(plain);
            return;
        }
        self.take_off();
        self.handle = larp::subtitle::show(marked, time.as_millis() as u32);
        LINE.store(self.handle, Ordering::SeqCst);
        self.said_until = Some(Instant::now() + time);
    }

    fn lines(&mut self, config: &Config, now: &Now) {
        if self.said_until.is_some_and(|until| Instant::now() < until) {
            return;
        }
        if self.said_until.take().is_some() {
            self.take_off();
        }
        if !self.subtitles || (self.shown && self.screen.is_some()) {
            self.take_off();
            return;
        }
        if self.cues.0 != now.uri {
            let file = if now.episode && self.prefs.episodes() { subtitles::file(&config.subtitles_folder, &now.by, &now.title) } else { None };
            let lines = if self.demo.is_some() { crate::demo::cues(now) } else { file.as_deref().map(cues::load).unwrap_or_default() };
            self.cues = (now.uri.clone(), lines);
            self.awaited = self.demo.is_none() && !now.episode && !now.uri.is_empty() && self.prefs.songs();
            self.take_off();
        }
        if self.awaited
            && let Some(lines) = self.lyrics.of(&now.uri, &now.title, &now.by, now.length)
        {
            self.cues.1 = lines.as_ref().clone();
            self.awaited = false;
        }
        if !(self.tuned && now.heard && !now.paused) || self.cues.1.is_empty() {
            self.take_off();
            return;
        }
        let behind = f64::from(larp::buffered(self.hash)) / RATE as f64 + config.subtitle_delay / 1000.0;
        let at = ((now.seconds - behind).max(0.0) * 1000.0) as u64;
        let due = cues::at(&self.cues.1, at);
        if due == self.line {
            return;
        }
        self.take_off();
        if let Some(cue) = due.and_then(|due| self.cues.1.get(due)) {
            let shown = ((cue.end - at) as f64).clamp(LINE_SHORTEST, LINE_LONGEST);
            let named = !config.speaker.is_empty() && (config.speaker_always || larp::subtitle::speaker_names());
            self.handle = if !now.episode {
                larp::subtitle::show_sung(&self.station(config), &cue.text, shown as u32)
            } else if named {
                larp::subtitle::show_spoken(&config.speaker, &config.speaker_color, &cue.text, shown as u32)
            } else {
                larp::subtitle::show(&cue.text, shown as u32)
            };
            LINE.store(self.handle, Ordering::SeqCst);
        }
        self.line = due;
    }

    fn take_off(&mut self) {
        if self.handle != 0 {
            larp::subtitle::clear(&mut self.handle);
            LINE.store(0, Ordering::SeqCst);
        }
        self.line = None;
    }

    fn types(&mut self, key: u32, config: &Config) -> bool {
        let has_a_job = [config.previous, config.next, config.volume_down, config.volume_up, config.back, config.forward, config.panel, config.tune_in].contains(&key);
        if !self.browser.typing() || has_a_job || [keys::ENTER, stay::BACKSPACE].contains(&key) {
            return false;
        }
        crate::search::typed(key).is_some_and(|typed| self.browser.search.key(typed, &self.library))
    }
}

fn give(layer: &screen::Layer, held: &mut Option<(Picture, u32)>) -> bool {
    if held.is_some_and(|(_, version)| version == layer.version) || layer.canvas.rested() {
        return false;
    }
    let picture = Picture::set(layer.name, layer.canvas.width, layer.canvas.height, &layer.canvas.pixels);
    if let Some(picture) = picture {
        *held = Some((picture, layer.version));
    }
    picture.is_some()
}

fn shape() -> [f32; 2] {
    let shape = keys::game_shape() / (WIDTH / HEIGHT);
    if shape >= 1.0 { [1.0 / shape, 1.0] } else { [1.0, shape] }
}

fn can_hear() -> bool {
    listen::hears(larp::ride(), larp::carried_on())
}

fn first_line(now: &Now) -> String {
    if now.uri.is_empty() {
        "Pick something to play".to_string()
    } else {
        now.title.chars().take(TITLE_LETTERS).collect()
    }
}

fn place(now: &Now) -> String {
    if now.by.is_empty() { now.title.clone() } else { format!("{}  -  {}", now.by, now.title) }
}

fn time(now: &Now) -> String {
    format!("{} / {}", clock(now.seconds), clock(now.length))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn radio_menu_line_trims_long_titles() {
        let song = Now { uri: "yt:track:1".into(), title: "A song with a name that goes on and on and on for ever".into(), ..Now::default() };
        assert_eq!(first_line(&song), "A song with a name that goes on and on a");
        assert_eq!(first_line(&Now::default()), "Pick something to play");
        assert_eq!(time(&Now { seconds: 62.0, length: 467.0, ..Now::default() }), "1:02 / 7:47");
    }
}
