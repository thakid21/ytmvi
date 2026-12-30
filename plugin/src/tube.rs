//! YouTube Music as a source that is browsed and picked from in the game, as Spotify is.
//!
//! - Browsing (home, search, playlists, albums, podcasts, their songs) is plain requests of ours to the
//!   addresses the service's own page asks: no browser runs for it.
//! - Playing is the service's own player for others' pages (`tube_page`) in a browser of its own, unseen, started
//!   with the first song and closed again when nobody has listened for a while: it holds no memory until then or
//!   after. Its advertisements play. Signed in or not: a page with a control link is stopped by the service
//!   after 40 to 60 s of a song, so no song is ever played in one.
//! - What plays next, shuffle and repeat are kept here, so the page has nothing to do but play one song.
//! - Signing in is the listener's, in an ordinary window of that browser. Nothing here reads the login: with
//!   one, the listener's own lists are asked for by the service's page itself, over the browser's control link.
//!   That page and the player share the folder with the login, so there is one of them at a time: the lists
//!   are fetched before the first song, and what came is kept for while one plays.
//! - The sound is taken as before (`desktop`), and the browser ends with the game, however the game ends.

use std::collections::{HashMap, HashSet};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::{Value, json};
use tungstenite::{Message, WebSocket};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::ProcessStatus::K32EmptyWorkingSet;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SET_QUOTA};

use crate::desktop::Desktop;
use crate::model::{App, Device, Entry, Job, LIKED, Needs, Now, View};
use crate::modes::{Modes, Repeat};
use crate::search::{Found, Hit, OF_A_KIND, What};
use crate::ytmusic;

#[path = "tube_links.rs"]
mod links;
#[path = "tube_page.rs"]
mod given;
pub use links::{ADD, COPY_FIRST, add_card};

const SITE: &str = "https://music.youtube.com";
const VERSION: &str = "1.20261215.01.00";
const AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/159.0.0.0 Safari/537.36";
const TIMEOUT: Duration = Duration::from_secs(20);
/// The radio is behind the page by this much, in seconds.
const BEHIND: f64 = 0.2;
/// Nobody listened for this long: the song is held until somebody does.
const LEFT_AFTER: Duration = Duration::from_millis(1500);
const TICK: Duration = Duration::from_millis(60);
/// How often the page is asked how far it is.
const LOOK_EVERY: Duration = Duration::from_millis(1000);
/// While a song plays along: a press is still answered within this.
const CALM_TICK: Duration = Duration::from_millis(120);
const START_WAIT: Duration = Duration::from_secs(20);
/// A song that plays by its clock, and of which nothing was heard for this long, is started again where it is.
const MUTE_AFTER: Duration = Duration::from_secs(6);
/// And not again before this: some songs do hold their breath.
/// Nothing at all is heard for this long, whatever the page says (an advert that does not end, a player that stands
/// still): the browser is started anew. The second time in a row the next song is taken.
const LOST_AFTER: Duration = Duration::from_secs(40);
/// A player that stands although it was not told to is started again this often.
const NUDGE_EVERY: Duration = Duration::from_secs(5);
const MUTE_AGAIN: Duration = Duration::from_secs(30);
/// So long after a song began what the page no longer needs is let go of.
const SLIM_AFTER: Duration = Duration::from_secs(8);
/// A song that has not begun by then has an advert before it.
const ADVERT_AFTER: Duration = Duration::from_secs(5);
/// Asks a search for songs only.
const SONGS: &str = "EgWKAQIIAWoKEAkQBRAKEAMQBA==";
/// The page's window is hidden so long after a song was given to it, once that plays.
const HIDDEN_AFTER: Duration = Duration::from_secs(6);
/// What the browser takes is read this often while the Settings page shows it.
const METER_EVERY: Duration = Duration::from_secs(2);
/// Up to 6,000 songs per playlist (60 pages × 100 tracks — covers YouTube Music's 5,000 Liked Songs cap).
const PAGES_MOST: usize = 60;
const CACHE_DIR: &str = "cache";
const RECENT_MOST: usize = 14;
const RECENT: &str = "ytmusic-recent.json";
/// Lies there once a listener signed in: only then is the browser started for their lists.
const SIGNED_IN: &str = "ytmusic-signed-in";
/// The liked songs, named with `:collection` so the panel draws the Liked Songs cover.
const LIKED_URI: &str = "yt:LM:collection";
/// The page that fetches lists is closed when nothing was asked of it for this long.
const LISTS_LEFT: Duration = Duration::from_secs(15);
/// So many of the listener's playlists are looked into beforehand: a private one cannot be while a song plays.
const AHEAD_MOST: usize = 60;
const NOT_NOW: &str = "This list comes when no song plays";
/// What the page's own volume is until its sound is ours: heard by Windows, not by the listener.
const HUSHED: u32 = 1;

/// The first process of the unseen browser while it runs; 0 otherwise.
static RUNS: AtomicU32 = AtomicU32::new(0);

/// Whether process `pid` is the unseen browser of this game.
pub fn is_ours(pid: u32) -> bool {
    pid != 0 && RUNS.load(Ordering::SeqCst) == pid
}

/// Everything the browser can do without, and nothing that touches what is played: no graphics card, one
/// process for pages, no extensions, no services of its own in the background.
const LIGHT: &[&str] = &[
    "--app=about:blank",
    "--no-first-run",
    "--no-default-browser-check",
    "--window-size=500,400",
    "--window-position=-32000,-32000",
    "--remote-debugging-port=0",
    "--autoplay-policy=no-user-gesture-required",
    "--disable-gpu",
    "--in-process-gpu",
    "--disable-software-rasterizer",
    "--disable-breakpad",
    "--disable-extensions",
    "--disable-sync",
    "--disable-background-networking",
    "--disable-component-update",
    "--disable-default-apps",
    "--renderer-process-limit=1",
    "--disable-background-timer-throttling",
    "--disable-renderer-backgrounding",
    "--disable-backgrounding-occluded-windows",
    "--disable-features=msEdgeSidebarV2,msUndersideButton,msHubApps,Translate,OptimizationHints,MediaRouter,SpareRendererForSitePerProcess,BackForwardCache,CalculateNativeWinOcclusion,msEntityExtraction,msEntityExtractionProactive,StorageServiceOutOfProcess",
];

/// Smaller footprint for the player window (which hosts only our local IFrame page, no CDP port).
const SMALL: &[&str] = &["--window-size=220,240", "--disable-site-isolation-trials", "--js-flags=--optimize-for-size"];

/// Pictures and letters nobody sees while fetching lists: the game draws its own.
const NOT_LOADED: [&str; 5] = ["*://i.ytimg.com/*", "*://*.googleusercontent.com/*", "*://yt3.ggpht.com/*", "*://fonts.gstatic.com/*", "*://fonts.googleapis.com/*"];

#[derive(Default)]
struct Inner {
    /// What plays one after the other, and which of it plays.
    list: Vec<Entry>,
    at: usize,
    /// The same list as it was before it was shuffled.
    straight: Vec<Entry>,
    /// Queued by hand: plays before the rest of the list.
    queued: Vec<Entry>,
    playing: Option<Entry>,
    /// Where it is, as the page said, for a browser that is started again.
    seconds: f64,
    length: f64,
    /// To be given to the page: a song, from this second on.
    load: Option<f64>,
    /// Goes up with every pick: what an older one still fetches is dropped.
    pick: u32,
    shuffle: bool,
    repeat: Repeat,
    /// The listener paused while no browser ran.
    paused: bool,
    waiting: bool,
    /// The song version played in place of a music video: the video's uri, and what the page has instead.
    instead: Option<(String, String)>,
    /// The page plays an advert before the song.
    advert: bool,
    /// When `seconds` was so, while it plays; None while it stands.
    moving: Option<Instant>,
    /// To be moved to there.
    seek: Option<f64>,
    view: Arc<View>,
    news: Vec<String>,
    signed_in: bool,
}

impl Inner {
    /// Where the song is now, as the radio gives it: what was taken is on its way for a moment.
    fn place(&self) -> f64 {
        self.moving.map_or(self.seconds, |since| (self.seconds + since.elapsed().as_secs_f64() - BEHIND).max(0.0))
    }
}

/// Partial pagination state saved when playback interrupts a large authenticated playlist fetch.
struct Partial {
    songs: Vec<Entry>,
    seen: HashSet<String>,
    seen_tokens: HashSet<String>,
    next: More,
    used_own: bool,
    head: (String, String, String),
}

/// Continuation token kind returned by YouTube Music's `youtubei/v1/browse` API.
#[derive(Debug, Clone, PartialEq, Eq)]
enum More {
    /// Modern `continuationItemRenderer` (`continuationCommand.token`) sent in JSON body.
    Command(String),
    /// Legacy/VLLM `musicPlaylistShelfRenderer` / `musicPlaylistShelfContinuation` `nextContinuationData.continuation`.
    Next(String),
}

impl More {
    fn token(&self) -> &str {
        match self {
            More::Command(token) | More::Next(token) => token,
        }
    }
}

pub struct Tube {
    inner: Mutex<Inner>,
    /// Questions for the page, put by the threads that fetch lists.
    page: Mutex<Option<Page>>,
    /// A list wants the page although nothing plays.
    wanted: AtomicBool,
    /// The listener's own lists as they last came, by what was asked for.
    kept: Mutex<HashMap<String, Vec<Entry>>>,
    /// Interrupted multi-page fetches waiting to resume once playback stops.
    pending: Mutex<HashMap<String, Partial>>,
    /// The playlists still to be looked into beforehand.
    ahead: Mutex<Vec<String>>,
    folder: PathBuf,
    side: Arc<Desktop>,
    /// The playlists added by their link.
    links: links::Links,
    agent: ureq::Agent,
    log: fn(&str),
}

impl Tube {
    /// `folder` is the plugin's own; `side` looks after the browser's sound.
    pub fn new(folder: PathBuf, side: Arc<Desktop>, log: fn(&str)) -> Tube {
        let signed_in = folder.join(SIGNED_IN).is_file();
        let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
        let agent = ureq::Agent::config_builder().max_idle_connections(1).max_idle_connections_per_host(1).input_buffer_size(32 * 1024).output_buffer_size(16 * 1024).timeout_global(Some(TIMEOUT)).tls_config(tls).build().into();
        let tube = Tube { inner: Mutex::new(Inner { signed_in, ..Inner::default() }), page: Mutex::new(None), wanted: AtomicBool::new(false), kept: Mutex::default(), pending: Mutex::default(), ahead: Mutex::default(), links: links::Links::new(&folder), folder, side, agent, log };
        tube.changed(&mut tube.inner());
        tube
    }

    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn profile(&self) -> PathBuf {
        self.folder.join(ytmusic::FOLDER)
    }

    pub fn signed_in(&self) -> bool {
        self.inner().signed_in
    }

    pub fn liked_songs(&self) -> Option<String> {
        self.signed_in().then(|| LIKED_URI.to_string())
    }

    pub fn view(&self) -> Arc<View> {
        self.inner().view.clone()
    }

    pub fn take_news(&self) -> Option<String> {
        self.inner().news.pop()
    }

    /// Puts together what the panel shows of the player's side.
    fn changed(&self, inner: &mut Inner) {
        let next: Vec<Entry> = inner.queued.iter().chain(inner.list.iter().skip(inner.at + 1)).take(12).cloned().collect();
        let car = Device { id: "car".into(), name: "This car".into(), kind: "Speaker".into(), active: true, restricted: false, ours: true };
        let modes = Modes { shuffle: inner.shuffle, repeat: inner.repeat, can_shuffle: true, can_repeat: true };
        inner.view = Arc::new(View { version: inner.view.version.wrapping_add(1), modes: Some(modes), needs: Needs::Nothing, queue: next, queue_known: true, devices: vec![car], devices_known: true, elsewhere: None });
    }

    /// What plays: the page's own word on where it is, with the song as it was picked.
    pub fn now(&self) -> Now {
        let page = self.side.now();
        let inner = self.inner();
        let Some(song) = &inner.playing else {
            return Now { paused: true, volume: page.volume, heard: page.heard, ready: true, app: App::NotUsed, ..Now::default() };
        };
        let length = if inner.length > 1.0 { inner.length } else { song.seconds };
        Now {
            uri: song.uri.clone(),
            title: song.title.clone(),
            // An advert before the song stands at 0:00: said, or it looks as if nothing plays.
            by: if inner.advert { "Starting: an advert may come first".to_string() } else { song.by.clone() },
            episode: false,
            seconds: inner.place().min(length.max(1.0)),
            length,
            paused: inner.paused,
            shuffle: inner.shuffle,
            volume: page.volume,
            cover: song.image.clone(),
            heard: page.heard,
            ready: true,
            album: String::new(),
            app: App::NotUsed,
        }
    }

    /// Plays `uri` out of `context` (a playlist, an album, a show), or alone with songs like it to follow.
    /// Fetched on a thread of its own; `known` is what is there of the context's songs already.
    pub fn play(self: &Arc<Tube>, uri: &str, context: Option<&str>, title: &str, known: Vec<Entry>, head: Option<Entry>) {
        let pick = {
            let mut inner = self.inner();
            inner.pick += 1;
            inner.paused = false;
            inner.pick
        };
        if let Some(head) = head.filter(|head| head.uri.starts_with("yt:")) {
            self.remember(head);
        }
        let (tube, uri, context, title) = (self.clone(), uri.to_string(), context.map(str::to_string), title.to_string());
        let run = move || {
            let song = uri.contains(":track:");
            let whole = if song { context } else { Some(uri.clone()) };
            // A song already in view begins at once; the rest of its list follows.
            if let Some(entry) = known.iter().find(|entry| song && entry.uri == uri) {
                tube.take_list(pick, vec![entry.clone()], 0, true);
            } else if song {
                tube.take_list(pick, vec![Entry { title: title.clone(), uri: uri.clone(), ..Entry::default() }], 0, true);
            }
            let got = match &whole {
                Some(_) if !known.is_empty() => Ok(known),
                Some(whole) => tube.tracks(whole),
                None => tube.like(&uri),
            };
            match got {
                Ok(list) if !list.is_empty() => {
                    let at = if song { list.iter().position(|entry| entry.uri == uri) } else { Some(0) };
                    tube.take_list(pick, list, at.unwrap_or(0), !song);
                }
                Ok(_) => tube.failed(&title, "nothing in it can be played"),
                Err(error) => tube.failed(&title, &error),
            }
        };
        if let Err(error) = std::thread::Builder::new().name("youtube pick".into()).spawn(run) {
            self.failed("", &error.to_string());
        }
    }

    fn failed(&self, title: &str, error: &str) {
        (self.log)(&format!("YouTube Music: {title} could not be fetched: {error}"));
        self.inner().news.push("No answer: look at your connection and try again".into());
    }

    /// `begin`: what it begins with is to be started; else that plays already and only what follows is new.
    fn take_list(&self, pick: u32, list: Vec<Entry>, at: usize, begin: bool) {
        let mut inner = self.inner();
        if inner.pick != pick {
            return;
        }
        inner.straight = list.clone();
        (inner.list, inner.at) = (list, at);
        if inner.shuffle {
            let first = if begin && at == 0 && inner.list.len() > 1 { random(inner.list.len()) } else { at };
            inner.at = first;
            shuffle(&mut inner);
        }
        let entry = inner.list.get(inner.at).cloned();
        if begin {
            self.begin(&mut inner, entry);
        } else {
            // Its cover and length may only be known now.
            inner.playing = entry.or(inner.playing.take());
        }
        self.changed(&mut inner);
    }

    fn begin(&self, inner: &mut Inner, entry: Option<Entry>) {
        if let Some(entry) = entry {
            (inner.seconds, inner.length, inner.load, inner.paused, inner.waiting) = (0.0, entry.seconds, Some(0.0), false, true);
            (inner.moving, inner.seek) = (None, None);
            inner.playing = Some(entry);
        }
    }

    /// On to the next, or back. `ended`: the song came to its end by itself.
    fn step(&self, forward: bool, ended: bool) {
        let mut inner = self.inner();
        if inner.playing.is_none() {
            return;
        }
        if ended && inner.repeat == Repeat::One {
            let same = inner.playing.clone();
            return self.begin(&mut inner, same);
        }
        if forward && !inner.queued.is_empty() {
            let next = inner.queued.remove(0);
            self.begin(&mut inner, Some(next));
            return self.changed(&mut inner);
        }
        let count = inner.list.len();
        let to = match forward {
            true if inner.at + 1 < count => Some(inner.at + 1),
            true if inner.repeat == Repeat::All && count > 0 => Some(0),
            true => None,
            false => Some(inner.at.saturating_sub(1)),
        };
        match to {
            Some(at) => {
                inner.at = at;
                let entry = inner.list.get(at).cloned();
                self.begin(&mut inner, entry);
            }
            None => {
                // The list is over: it stands paused at its last song.
                (inner.paused, inner.waiting) = (true, false);
            }
        }
        self.changed(&mut inner);
    }

    pub fn skip(&self, forward: bool) {
        // Back within a song that has played for a while is to its start, as in any player.
        let mut inner = self.inner();
        // While a song is only starting, the page still says where the one before it stood: that is no word of this one.
        if !forward && !inner.waiting && inner.place() > 4.0 {
            let same = inner.playing.clone();
            return self.begin(&mut inner, same);
        }
        drop(inner);
        self.step(forward, false);
    }

    /// Pauses or carries on. Gives whether it is paused now.
    pub fn toggle_pause(&self) -> bool {
        // The thread that looks after the page sees to it; without a browser, `run` starts one.
        let mut inner = self.inner();
        if inner.playing.is_none() {
            return true;
        }
        (inner.seconds, inner.moving) = (inner.place(), None);
        inner.paused = !inner.paused;
        inner.paused
    }

    /// False when nothing plays that could be moved in.
    pub fn seek_by(&self, seconds: f64) -> bool {
        let mut inner = self.inner();
        if inner.playing.is_none() || inner.length < 1.0 {
            return false;
        }
        let to = (inner.place() + seconds).clamp(0.0, inner.length - 1.0);
        (inner.seconds, inner.seek) = (to, Some(to));
        inner.moving = inner.moving.map(|_| Instant::now());
        true
    }

    pub fn flip_shuffle(&self) -> String {
        let mut inner = self.inner();
        inner.shuffle = !inner.shuffle;
        if inner.shuffle {
            shuffle(&mut inner);
        } else {
            let playing = inner.list.get(inner.at).map(|entry| entry.uri.clone());
            inner.list = inner.straight.clone();
            inner.at = inner.list.iter().position(|entry| Some(&entry.uri) == playing.as_ref()).unwrap_or(0);
        }
        self.changed(&mut inner);
        format!("Shuffle {}", if inner.shuffle { "on" } else { "off" })
    }

    pub fn step_repeat(&self) -> String {
        let mut inner = self.inner();
        inner.repeat = inner.repeat.next();
        self.changed(&mut inner);
        inner.repeat.said().to_string()
    }

    /// `song` plays after what plays.
    pub fn add(&self, song: &Entry) -> String {
        if !song.uri.contains(":track:") {
            return "Open it and hold on a song to queue that one".to_string();
        }
        let mut inner = self.inner();
        if inner.playing.is_none() {
            self.begin(&mut inner, Some(song.clone()));
            return format!("Playing {}", song.title);
        }
        inner.queued.push(song.clone());
        self.changed(&mut inner);
        format!("Added to the queue: {}", song.title)
    }

    // ---- What is browsed.

    fn body(more: Value) -> Value {
        let mut body = json!({ "context": { "client": { "clientName": "WEB_REMIX", "clientVersion": VERSION, "hl": "en" } } });
        if let (Some(body), Value::Object(more)) = (body.as_object_mut(), more) {
            body.extend(more);
        }
        body
    }

    /// Asks as anybody would who is not signed in.
    fn ask(&self, what: &str, more: Value) -> Result<Value, String> {
        let request = self.agent.post(format!("{SITE}/youtubei/v1/{what}?prettyPrint=false")).header("Content-Type", "application/json").header("User-Agent", AGENT).header("Origin", SITE).header("Cookie", "SOCS=CAI");
        let mut response = request.send(Tube::body(more).to_string()).map_err(|error| format!("{what}: {error}"))?;
        let text = response.body_mut().with_config().limit(12 * 1024 * 1024).read_to_string().map_err(|error| format!("{what}: {error}"))?;
        serde_json::from_str(&text).map_err(|error| format!("{what}: {error}"))
    }

    /// Asks as the listener: the page does it, with the login only it has.
    fn ask_own(&self, id: &str) -> Result<Value, String> {
        let script = OWN_LIST.replace("__ID__", &serde_json::to_string(id).unwrap_or_else(|_| "\"\"".into()));
        self.ask_own_script(&script)
    }

    /// Authenticated continuation request for Liked Songs (`VLLM`) and private playlists.
    fn ask_own_continuation(&self, more: &More) -> Result<Value, String> {
        let template = match more {
            More::Command(_) => OWN_CONT,
            More::Next(_) => OWN_NEXT,
        };
        let script = template.replace("__TOKEN__", &serde_json::to_string(more.token()).unwrap_or_else(|_| "\"\"".into()));
        self.ask_own_script(&script)
    }

    /// Anonymous continuation request for public playlists.
    fn ask_continuation(&self, more: &More) -> Result<Value, String> {
        match more {
            More::Command(token) => self.ask("browse", json!({ "continuation": token })),
            More::Next(token) => {
                let encoded = url_encode(token);
                let url = format!("{SITE}/youtubei/v1/browse?ctoken={encoded}&continuation={encoded}&type=next&prettyPrint=false");
                let request = self.agent.post(&url).header("Content-Type", "application/json").header("User-Agent", AGENT).header("Origin", SITE).header("Cookie", "SOCS=CAI");
                let mut response = request.send(Tube::body(json!({ "continuation": token })).to_string()).map_err(|error| format!("browse(next): {error}"))?;
                let text = response.body_mut().with_config().limit(12 * 1024 * 1024).read_to_string().map_err(|error| format!("browse(next): {error}"))?;
                serde_json::from_str(&text).map_err(|error| format!("browse(next): {error}"))
            }
        }
    }

    fn ask_own_script(&self, script: &str) -> Result<Value, String> {
        self.wanted.store(true, Ordering::SeqCst);
        let since = Instant::now();
        while since.elapsed() < START_WAIT {
            if let Some(page) = self.page().as_mut()
                && page.at_home
            {
                let said = page.run(script)?;
                page.began = Instant::now();
                return serde_json::from_str(said.as_str().unwrap_or("null")).map_err(|error| error.to_string());
            }
            if self.plays() {
                break;
            }
            std::thread::sleep(TICK);
        }
        self.wanted.store(false, Ordering::SeqCst);
        Err(if self.plays() { NOT_NOW } else { "its page did not open" }.into())
    }

    /// The player is there, or about to be: the page that fetches lists cannot be meanwhile.
    fn plays(&self) -> bool {
        self.page().as_ref().is_some_and(|page| page.given.is_some()) || self.inner().load.is_some() && self.side.hearing().0
    }

    /// One of the listener's own lists: as it is now, or as it last came while a song plays.
    fn own(&self, key: &str, fetch: impl FnOnce() -> Result<Vec<Entry>, String>) -> Result<Vec<Entry>, String> {
        let kept = || self.kept.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if self.plays()
            && let Some(rows) = kept().get(key)
        {
            return Ok(rows.clone());
        }
        match fetch() {
            Ok(rows) => {
                kept().insert(key.to_string(), rows.clone());
                Ok(rows)
            }
            Err(error) => kept().get(key).cloned().ok_or(error),
        }
    }

    fn ahead(&self) -> MutexGuard<'_, Vec<String>> {
        self.ahead.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn page(&self) -> MutexGuard<'_, Option<Page>> {
        self.page.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Canonical cache key: unifies `yt:playlist:VLLM` and `yt:LM:collection` (Liked Songs).
    fn cache_key(uri: &str) -> &str {
        if uri == "yt:playlist:VLLM" { LIKED_URI } else { uri }
    }

    fn cache_file(&self, key: &str) -> PathBuf {
        let hash = key.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
        self.folder.join(CACHE_DIR).join(format!("{hash:016x}.tsv"))
    }

    /// Reads a cached playlist from disk in <2 ms (lightweight TSV, ~150 bytes/track).
    pub fn cached_tracks(&self, uri: &str) -> Option<Vec<Entry>> {
        let key = Self::cache_key(uri);
        if let Some(rows) = self.kept.lock().unwrap_or_else(|p| p.into_inner()).get(key).cloned() {
            return Some(rows);
        }
        let text = std::fs::read_to_string(self.cache_file(key)).ok()?;
        let rows = read_cache(&text);
        if rows.is_empty() {
            return None;
        }
        self.kept.lock().unwrap_or_else(|p| p.into_inner()).insert(key.to_string(), rows.clone());
        Some(rows)
    }

    fn save_cache(&self, key: &str, rows: &[Entry]) {
        if rows.is_empty() {
            return;
        }
        let dir = self.folder.join(CACHE_DIR);
        if std::fs::create_dir_all(&dir).is_err() {
            return;
        }
        let file = self.cache_file(key);
        let tmp = file.with_extension("tmp");
        if std::fs::write(&tmp, write_cache(rows)).is_ok() {
            let _ = std::fs::rename(&tmp, &file);
        }
    }

    pub fn playlists(&self) -> Result<Vec<Entry>, String> {
        if self.signed_in() {
            let all = self.own("playlists", || {
                let rows: Vec<Entry> = only(cards(&self.ask_own("FEmusic_liked_playlists")?), ":playlist:")
                    .into_iter()
                    .filter(|entry| entry.uri != "yt:playlist:VLLM")
                    .collect();
                Ok(rows)
            })?;
            // From the last to the first: they are taken from the end, so LIKED_URI runs first.
            let fresh = |uri: &String| {
                let key = Self::cache_key(uri);
                !self.kept.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).contains_key(key)
                    || self.pending.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).contains_key(key)
            };
            *self.ahead() = all.iter().take(AHEAD_MOST).map(|entry| entry.uri.clone()).rev().chain([LIKED_URI.to_string()]).filter(fresh).collect();
            return Ok(all);
        }
        let mut all = only(cards(&self.ask("browse", json!({ "browseId": "FEmusic_home" }))?), ":playlist:");
        for entry in only(cards(&self.ask("browse", json!({ "browseId": "FEmusic_charts" }))?), ":playlist:") {
            if !all.iter().any(|known| known.uri == entry.uri) {
                all.push(entry);
            }
        }
        Ok(all)
    }

    pub fn albums(&self) -> Result<Vec<Entry>, String> {
        let albums = |got: Value| only(cards(&got), ":album:").into_iter().take(60).collect();
        if self.signed_in() {
            return self.own("albums", || self.ask_own("FEmusic_liked_albums").map(albums));
        }
        self.ask("browse", json!({ "browseId": "FEmusic_new_releases_albums" })).map(albums)
    }

    pub fn shows(&self) -> Result<Vec<Entry>, String> {
        let shows = |got: Value| only(cards(&got), ":show:").into_iter().take(60).collect();
        if self.signed_in() {
            return self.own("shows", || self.ask_own("FEmusic_library_non_music_audio_list").map(shows));
        }
        self.ask("browse", json!({ "browseId": "FEmusic_non_music_audio" })).map(shows)
    }

    /// Personalized Home mixes & picks (`FEmusic_home`): authenticated when signed in, public otherwise.
    pub fn home_mixes(&self) -> Result<Vec<Entry>, String> {
        let pick = |got: Value| {
            let mut seen = Vec::new();
            for entry in cards(&got) {
                if (entry.uri.contains(":playlist:") || entry.uri.contains(":album:"))
                    && !seen.iter().any(|known: &Entry| known.uri == entry.uri)
                {
                    seen.push(entry);
                    if seen.len() >= 18 {
                        break;
                    }
                }
            }
            seen
        };
        if self.signed_in() {
            return self.own("home_mixes", || self.ask_own("FEmusic_home").map(pick));
        }
        self.ask("browse", json!({ "browseId": "FEmusic_home" })).map(pick)
    }

    /// The songs of a playlist or an album, the episodes of a show.
    pub fn tracks(&self, uri: &str) -> Result<Vec<Entry>, String> {
        self.tracks_stream(uri, |_| {})
    }

    /// Streams tracks page-by-page (100 songs per page, up to 6,000 songs) without blocking playback:
    /// - Returns disk/memory cached songs immediately when a song is playing.
    /// - Emits every page via `on_page` as soon as it arrives so the UI updates live (`100+`, `200+`, ...).
    /// - Yields immediately between pages if playback starts, saving progress to resume when idle.
    pub fn tracks_stream(&self, uri: &str, mut on_page: impl FnMut(&[Entry])) -> Result<Vec<Entry>, String> {
        let key = Self::cache_key(uri).to_string();
        let own = self.signed_in();
        let cached = self.cached_tracks(&key);
        let cached_len = cached.as_ref().map_or(0, Vec::len);
        if own && self.plays() {
            if let Some(rows) = cached {
                return Ok(rows);
            }
        }
        match self.fetch(&key, own, cached_len, &mut on_page) {
            Ok((rows, complete)) => {
                if !complete && rows.len() < cached_len {
                    if let Some(old) = cached {
                        return Ok(old);
                    }
                }
                self.kept.lock().unwrap_or_else(|p| p.into_inner()).insert(key.clone(), rows.clone());
                self.save_cache(&key, &rows);
                Ok(rows)
            }
            Err(error) => cached.ok_or(error),
        }
    }

    fn fetch(&self, uri: &str, own: bool, cached_len: usize, on_page: &mut impl FnMut(&[Entry])) -> Result<(Vec<Entry>, bool), String> {
        let id = if uri == LIKED_URI { "VLLM" } else { uri.rsplit(':').next().unwrap_or_default() };
        let paginate = uri == LIKED_URI || id == "VLLM" || uri.contains(":playlist:");

        // Resume an interrupted large-playlist fetch if one is pending.
        let resumed = self.pending.lock().unwrap_or_else(|p| p.into_inner()).remove(uri);
        let (mut songs, mut seen, mut seen_tokens, mut next_more, used_own, head, mut pages) = if let Some(part) = resumed {
            let pages = (part.songs.len() / 100).max(1);
            if cached_len == 0 || part.songs.len() >= cached_len {
                on_page(&part.songs);
            }
            (part.songs, part.seen, part.seen_tokens, Some(part.next), part.used_own, part.head, pages)
        } else {
            let mut used_own = uri == LIKED_URI || id == "VLLM";
            let mut got = if used_own {
                self.ask_own(id)?
            } else {
                match self.ask("browse", json!({ "browseId": id })) {
                    Ok(got) => got,
                    Err(_error) if own => {
                        used_own = true;
                        self.ask_own(id)?
                    }
                    Err(error) => return Err(error),
                }
            };
            let mut first_page = only(cards(&got), ":track:");
            if first_page.is_empty() && own && !used_own {
                used_own = true;
                got = self.ask_own(id)?;
                first_page = only(cards(&got), ":track:");
            }
            let (image, thumb) = first(&got, "musicResponsiveHeaderRenderer").map(|h| pictures(&h["thumbnail"])).unwrap_or_default();
            let by = first(&got, "musicResponsiveHeaderRenderer").map(|h| words(&h["straplineTextOne"])).unwrap_or_default();
            let head = (image, thumb, by);
            let mut songs = Vec::with_capacity(first_page.len());
            let mut seen = HashSet::with_capacity(first_page.len());
            append_unique(&mut songs, &mut seen, first_page, &head);
            let next_more = if paginate { more_of(&got) } else { None };
            if next_more.is_some() && (cached_len == 0 || songs.len() >= cached_len) {
                on_page(&songs);
            }
            (songs, seen, HashSet::new(), next_more, used_own, head, 1usize)
        };

        while pages < PAGES_MOST {
            let Some(more) = next_more.take() else {
                break;
            };
            if !seen_tokens.insert(more.token().to_string()) {
                break;
            }
            // Yield immediately if the user just started playing a song (browser profile needed for audio).
            if used_own && self.plays() {
                (self.log)(&format!("YouTube Music: {uri}: paused pagination at {} tracks ({pages} pages) for playback; will resume when idle", songs.len()));
                self.pending.lock().unwrap_or_else(|p| p.into_inner()).insert(uri.to_string(), Partial { songs: songs.clone(), seen, seen_tokens, next: more, used_own, head });
                let mut ahead = self.ahead();
                if !ahead.iter().any(|u| u == uri) {
                    ahead.push(uri.to_string());
                }
                return Ok((songs, false));
            }
            let fetched = if used_own {
                self.ask_own_continuation(&more)
            } else {
                self.ask_continuation(&more)
            };
            let next_json = match fetched {
                Ok(json) => json,
                Err(error) => {
                    (self.log)(&format!("YouTube Music: {uri}: page {} stopped ({error}); keeping {} tracks", pages + 1, songs.len()));
                    if used_own && error == NOT_NOW {
                        self.pending.lock().unwrap_or_else(|p| p.into_inner()).insert(uri.to_string(), Partial { songs: songs.clone(), seen, seen_tokens, next: more, used_own, head });
                        let mut ahead = self.ahead();
                        if !ahead.iter().any(|u| u == uri) {
                            ahead.push(uri.to_string());
                        }
                        return Ok((songs, false));
                    }
                    break;
                }
            };
            let page_tracks = only(cards(&next_json), ":track:");
            if page_tracks.is_empty() {
                break;
            }
            let before = songs.len();
            append_unique(&mut songs, &mut seen, page_tracks, &head);
            if songs.len() == before {
                break;
            }
            pages += 1;
            if cached_len == 0 || songs.len() >= cached_len {
                on_page(&songs);
            }
            // Persist checkpoint every 5 pages (500 tracks) so huge lists are never lost on exit.
            if pages % 5 == 0 && songs.len() >= cached_len {
                self.kept.lock().unwrap_or_else(|p| p.into_inner()).insert(uri.to_string(), songs.clone());
                self.save_cache(uri, &songs);
            }
            next_more = more_of(&next_json);
        }
        if pages > 1 {
            (self.log)(&format!("YouTube Music: {uri}: loaded {} tracks across {pages} pages", songs.len()));
        }
        Ok((songs, true))
    }

    /// The song `uri` and what the service would play after it.
    fn like(&self, uri: &str) -> Result<Vec<Entry>, String> {
        let id = uri.rsplit(':').next().unwrap_or_default();
        Ok(only(cards(&self.ask("next", json!({ "videoId": id, "playlistId": format!("RDAMVM{id}"), "isAudioOnly": true }))?), ":track:"))
    }

    pub fn search(&self, asked: &str) -> Result<Found, String> {
        let kinds = [(SONGS, What::Song, ":track:"), ("EgWKAQIYAWoKEAkQChAFEAMQBA==", What::Album, ":album:"), ("EgeKAQQoAEABagoQAxAEEAoQCRAF", What::Playlist, ":playlist:"), ("EgWKAQJQAWoIEBAQERADEBU=", What::Show, ":show:")];
        // Each kind is a question of its own: all four at once.
        let answers = std::thread::scope(|scope| kinds.map(|(params, ..)| scope.spawn(move || self.ask("search", json!({ "query": asked, "params": params })))).map(|thread| thread.join().unwrap_or_else(|_| Err("the search broke off".into()))));
        if let Some(Err(error)) = answers.iter().find(|_| answers.iter().all(Result::is_err)) {
            return Err(error.clone());
        }
        let mut found = Found::default();
        for (at, (answer, (_, what, kind))) in answers.into_iter().zip(kinds).enumerate() {
            let entries = answer.map(|got| only(cards(&got), kind)).unwrap_or_default();
            found.kinds[at] = entries.into_iter().take(OF_A_KIND).map(|entry| Hit { what, entry, inside: None }).collect();
        }
        Ok(found)
    }

    /// What was played from lately, kept on this PC.
    pub fn recent(&self) -> Vec<Entry> {
        let read = || serde_json::from_str::<Value>(&std::fs::read_to_string(self.folder.join(RECENT)).ok()?).ok();
        let text = |item: &Value, name: &str| item[name].as_str().unwrap_or_default().to_string();
        read().and_then(|kept| kept.as_array().map(|kept| kept.iter().map(|item| Entry { title: text(item, "title"), by: text(item, "by"), uri: text(item, "uri"), image: text(item, "image"), thumb: text(item, "thumb"), ..Entry::default() }).collect())).unwrap_or_default()
    }

    fn remember(&self, head: Entry) {
        let mut kept = self.recent();
        kept.retain(|entry| entry.uri != head.uri);
        kept.insert(0, head);
        kept.truncate(RECENT_MOST);
        let kept: Vec<Value> = kept.iter().map(|entry| json!({ "title": entry.title, "by": entry.by, "uri": entry.uri, "image": entry.image, "thumb": entry.thumb })).collect();
        let _ = std::fs::write(self.folder.join(RECENT), Value::Array(kept).to_string());
    }

    // ---- The unseen browser.

    /// Opens an ordinary window to sign in with: the unseen browser gives way to it.
    pub fn sign_in(self: &Arc<Tube>) -> String {
        if ytmusic::browser().is_none() {
            return ytmusic::NO_BROWSER.to_string();
        }
        let tube = self.clone();
        let _ = std::thread::Builder::new().name("youtube sign in".into()).spawn(move || {
            {
                let mut inner = tube.inner();
                (inner.load, inner.playing, inner.waiting) = (None, None, false);
                // Whether they did is seen when the page next opens.
                inner.signed_in = true;
            }
            let _ = std::fs::write(tube.folder.join(SIGNED_IN), "");
            tube.kept.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clear();
            tube.pending.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clear();
            let _ = std::fs::remove_dir_all(tube.folder.join(CACHE_DIR));
            tube.page().take();
            std::thread::sleep(Duration::from_millis(1500));
            (tube.log)(&format!("YouTube Music: the window to sign in: {:?}", ytmusic::show(&tube.profile())));
        });
        "Sign in in the window that opens, close it, come back".to_string()
    }

    /// Looks after the browser until `stop`: starts it for a song, tells it what to play, goes on at a
    /// song's end, and closes it when nobody listens. On a thread of its own.
    pub fn run(&self, stop: &AtomicBool) {
        let mut idle_since: Option<Instant> = None;
        let mut looked_at = Instant::now();
        let mut hushed = true;
        let mut refused_until: Option<Instant> = None;
        let mut slim_at: Option<Instant> = None;
        let mut plays = true;
        let mut left_at: Option<Instant> = None;
        let (mut mute_since, mut mended_at): (Option<Instant>, Option<Instant>) = (None, None);
        let (mut lost_since, mut lost, mut nudged_at): (Option<Instant>, u32, Option<Instant>) = (None, 0, None);
        let (mut meter, mut metered_at) = (crate::limit::Meter::default(), Instant::now());
        while !stop.load(Ordering::SeqCst) {
            std::thread::sleep(if self.side.calm() { CALM_TICK } else { TICK });
            let runs = self.page().is_some();
            RUNS.store(self.page().as_ref().map_or(0, |page| page.pid), Ordering::SeqCst);
            let (load, song) = {
                let inner = self.inner();
                (inner.load, inner.playing.clone())
            };
            if metered_at.elapsed() >= METER_EVERY && crate::limit::watched() {
                metered_at = Instant::now();
                match self.page().as_ref().map(|page| page.pid) {
                    Some(pid) => meter.read(&ytmusic::tree(pid, &crate::desktop::processes())),
                    None => meter.over(),
                }
            }
            let listened = self.side.hearing().0;
            if !runs {
                if load.is_none() && song.is_some() && listened && !self.inner().paused {
                    let mut inner = self.inner();
                    (inner.load, inner.waiting) = (Some(inner.seconds), true);
                    continue;
                }
                let due = load.is_some() && listened || self.wanted.load(Ordering::SeqCst);
                if !due || refused_until.is_some_and(|until| Instant::now() < until) {
                    continue;
                }
                let lists = load.is_none() && self.signed_in();
                if !lists && load.is_none() {
                    self.wanted.store(false, Ordering::SeqCst);
                    continue;
                }
                match Page::start(&self.profile(), lists, stop) {
                    Ok(page) => {
                        (self.log)(&format!("YouTube Music: its {} was started, unseen (process {})", if lists { "page for your lists" } else { "player" }, page.pid));
                        RUNS.store(page.pid, Ordering::SeqCst);
                        self.side.stir();
                        *self.page() = Some(page);
                        (hushed, idle_since) = (true, None);
                    }
                    Err(error) => {
                        (self.log)(&format!("YouTube Music: its player did not start: {error}"));
                        self.inner().news.push("The player did not start: try again".into());
                        refused_until = Some(Instant::now() + Duration::from_secs(10));
                    }
                }
                continue;
            }
            if self.page().as_ref().is_some_and(|page| page.given.is_none()) {
                idle_since = None;
                if load.is_some() && listened {
                    (self.log)("YouTube Music: a song is picked: the page for your lists gives way to the player");
                    self.close();
                    continue;
                }
                if self.wanted.swap(false, Ordering::SeqCst) {
                    let signed_in = self.page().as_mut().is_some_and(|page| page.home().unwrap_or(true));
                    if !signed_in {
                        (self.log)("YouTube Music: nobody is signed in: the public lists are shown");
                        let _ = std::fs::remove_file(self.folder.join(SIGNED_IN));
                        self.inner().signed_in = false;
                        self.close();
                    }
                    continue;
                }
                // One at a time, so that a song that is picked waits for one at the most.
                let next = self.ahead().pop();
                if let Some(uri) = next {
                    if let Err(error) = self.tracks(&uri) {
                        (self.log)(&format!("YouTube Music: a playlist was not looked into beforehand: {error}"));
                    }
                    if self.ahead().is_empty() {
                        (self.log)(&format!("YouTube Music: {} of your lists are kept for while a song plays", self.kept.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).len()));
                    }
                } else if self.page().as_ref().is_some_and(|page| page.began.elapsed() > LISTS_LEFT) {
                    self.close();
                }
                continue;
            }
            if let (Some(from), Some(song)) = (load, &song) {
                let mut id = song.uri.rsplit(':').next().unwrap_or_default().to_string();
                let known = self.inner().instead.as_ref().filter(|(uri, _)| *uri == song.uri).map(|(_, id)| id.clone());
                id = known.unwrap_or_else(|| self.song_version(song).unwrap_or(id));
                self.inner().instead = Some((song.uri.clone(), id.clone()));
                self.side.stir();
                let told = self.page().as_mut().map(|page| page.load(&id, from, if hushed { HUSHED } else { 100 }));
                match told {
                    Some(Ok(())) => {
                        let mut inner = self.inner();
                        // Another pick may have come meanwhile.
                        if inner.playing.as_ref().is_some_and(|now| now.uri == song.uri) {
                            inner.load = None;
                        }
                        looked_at = Instant::now();
                        slim_at = Some(Instant::now() + SLIM_AFTER);
                        plays = true;
                        drop(inner);
                        continue;
                    }
                    Some(Err(error)) => {
                        (self.log)(&format!("YouTube Music: its player did not take the song: {error}"));
                        self.close();
                        refused_until = Some(Instant::now() + Duration::from_secs(3));
                        continue;
                    }
                    None => continue,
                }
            }
            // Its sound goes to the radio by now: from here on at its full level.
            if hushed && self.side.holding() {
                hushed = self.page().as_mut().is_none_or(|page| page.volume(100).is_err());
            }
            if slim_at.is_some_and(|at| Instant::now() >= at) && !self.inner().waiting {
                // A page of our own is steered without a link, so this costs it nothing: again and again.
                slim_at = self.page().as_ref().is_some_and(|page| page.given.is_some()).then(|| Instant::now() + crate::limit::level().trim);
                if let Some(page) = self.page().as_mut() {
                    page.slim();
                }
            }
            left_at = if listened { None } else { left_at.or_else(|| Some(Instant::now())) };
            let seek = self.inner().seek.take();
            if let (Some(to), Some(page)) = (seek, self.page().as_mut()) {
                page.seek(to);
            }
            // It plays while somebody listens and its sound is the radio's, and never on the speakers.
            let wanted = !self.inner().paused && if plays { left_at.is_none_or(|at| at.elapsed() < LEFT_AFTER) } else { listened && self.side.holding() };
            if song.is_some() && wanted != plays {
                plays = wanted;
                self.side.stir();
                if let Some(page) = self.page().as_mut() {
                    page.play(plays);
                }
                let mut inner = self.inner();
                (inner.seconds, inner.moving) = (inner.place(), None);
                looked_at = Instant::now();
            }
            let near_the_end = { let inner = self.inner(); inner.length > 1.0 && inner.length - inner.place() < 3.0 };
            if looked_at.elapsed() >= if near_the_end || hushed { LOOK_EVERY / 4 } else { LOOK_EVERY } {
                looked_at = Instant::now();
                let stands = self.page().as_mut().map(Page::stands);
                match stands {
                    Some(Ok(stands)) => {
                        self.follow(&stands, song.as_ref());
                        // YouTube's player stops by itself now and then ("Are you still there?"): on it goes.
                        if plays && stands.state == 2 && !stands.advert && !self.inner().paused && nudged_at.is_none_or(|at| at.elapsed() >= NUDGE_EVERY) {
                            nudged_at = Some(Instant::now());
                            (self.log)(&format!("YouTube Music: its player stood still by itself at {:.0} s: told to go on", stands.seconds));
                            if let Some(page) = self.page().as_mut() {
                                page.play(true);
                            }
                        }
                    }
                    Some(Err(error)) => {
                        (self.log)(&format!("YouTube Music: its player went: {error}"));
                        self.close();
                        continue;
                    }
                    None => continue,
                }
            }
            // It plays, somebody listens, and nothing but silence comes: the page's player hangs.
            let (asks, sounds) = self.side.hearing();
            if sounds {
                lost = 0;
            }
            lost_since = if asks && !sounds && plays && song.is_some() && !self.inner().paused { lost_since.or_else(|| Some(Instant::now())) } else { None };
            if lost_since.is_some_and(|since| since.elapsed() >= LOST_AFTER) {
                lost_since = None;
                let pid = self.page().as_ref().map_or(0, |page| page.pid);
                let (silent, told) = self.side.told_sound(pid);
                if silent {
                    lost += 1;
                    (self.log)(&format!("YouTube Music: nothing was heard for {} s (advert: {}, starting: {}): its player is started anew: {told}", LOST_AFTER.as_secs(), self.inner().advert, self.inner().waiting));
                    if lost > 1 {
                        lost = 0;
                        self.step(true, false);
                    }
                    self.close();
                    continue;
                }
            }
            let mute = asks && !sounds && plays && {
                let inner = self.inner();
                inner.moving.is_some() && inner.load.is_none() && !inner.waiting && !inner.advert && !inner.paused && inner.place() > 3.0 && inner.length - inner.place() > 12.0
            };
            mute_since = if mute { mute_since.or_else(|| Some(Instant::now())) } else { None };
            if mute_since.is_some_and(|since| since.elapsed() >= MUTE_AFTER) && mended_at.is_none_or(|at| Instant::now() >= at + MUTE_AGAIN) {
                (mute_since, mended_at) = (None, Some(Instant::now()));
                let pid = self.page().as_ref().map_or(0, |page| page.pid);
                let (silent, told) = self.side.told_sound(pid);
                (self.log)(&format!("YouTube Music: nothing is heard: {told}"));
                if !silent {
                    // The game is muted in Windows, most likely: said once in a long while, and the song is left alone.
                    mended_at = Some(Instant::now() + 9 * MUTE_AGAIN);
                    continue;
                }
                let mut inner = self.inner();
                (self.log)(&format!("YouTube Music: it plays and nothing is heard: started again at {:.0} s", inner.place()));
                (inner.load, inner.waiting) = (Some(inner.place()), true);
                continue;
            }
            let idle = !listened || self.now().paused;
            idle_since = if idle { idle_since.or_else(|| Some(Instant::now())) } else { None };
            if idle_since.is_some_and(|since| since.elapsed() >= crate::limit::level().close) {
                (self.log)("YouTube Music: nobody listens: its player is closed, and its memory given back");
                self.close();
                idle_since = None;
            }
        }
        self.close();
    }

    fn close(&self) {
        self.page().take();
        RUNS.store(0, Ordering::SeqCst);
        let mut inner = self.inner();
        (inner.seconds, inner.moving, inner.waiting, inner.advert) = (inner.place(), None, false, false);
    }

    /// The service's own song version of a music video: the same music, without a picture that costs half the
    /// browser's memory and work. None when there is no certain one.
    fn song_version(&self, song: &Entry) -> Option<String> {
        let answer = self.ask("search", json!({ "query": format!("{} {}", song.title, song.by), "params": SONGS })).ok()?;
        let found = only(cards(&answer), ":track:");
        if found.iter().any(|other| other.uri == song.uri) {
            return None;
        }
        let same = found.into_iter().find(|other| same_song(song, other))?;
        (self.log)(&format!("YouTube Music: the song version of {} is played", song.title));
        same.uri.rsplit(':').next().map(str::to_string)
    }

    /// Takes in how the page stands, and goes on when the song is over.
    fn follow(&self, stands: &Stands, song: Option<&Entry>) {
        let instead = self.inner().instead.clone().filter(|(uri, _)| song.is_some_and(|song| song.uri == *uri)).map(|(_, id)| id);
        let id = instead.as_deref().or_else(|| song.and_then(|song| song.uri.rsplit(':').next())).unwrap_or_default();
        self.inner().advert = stands.advert;
        if stands.advert {
            return;
        }
        let ended = {
            let mut inner = self.inner();
            if inner.load.is_some() || song.is_none() || inner.playing.as_ref().map(|now| &now.uri) != song.map(|song| &song.uri) {
                return;
            }
            let same = stands.id == id;
            if same && stands.seconds > 0.0 {
                (inner.seconds, inner.length) = (stands.seconds, stands.length);
                inner.moving = (stands.state == 1 && !inner.paused).then(Instant::now);
                inner.waiting = false;
            }
            // The page's own list must not go on by itself, so ours does a moment before it would.
            let over = same && (stands.state == 0 || stands.length > 1.0 && stands.length - stands.seconds < 0.5);
            let went_on = !same && !stands.id.is_empty() && !inner.waiting;
            if stands.refused && inner.waiting {
                (self.log)(&format!("YouTube Music: {} cannot be played here", song.map(|song| song.title.as_str()).unwrap_or_default()));
            }
            (over || went_on || stands.refused && inner.waiting) && !inner.paused
        };
        if ended {
            self.step(true, true);
        }
    }
}

/// The page's own way to ask for a list of the listener's: with their login, which stays in the page.
const OWN_LIST: &str = r#"(async () => {
  const cookie = name => (document.cookie.split('; ').find(c => c.startsWith(name + '=')) || '').slice(name.length + 1);
  const at = Math.floor(Date.now() / 1000), key = cookie('SAPISID') || cookie('__Secure-3PAPISID');
  const sum = await crypto.subtle.digest('SHA-1', new TextEncoder().encode(at + ' ' + key + ' ' + location.origin));
  const hash = [...new Uint8Array(sum)].map(b => b.toString(16).padStart(2, '0')).join('');
  const answer = await fetch('/youtubei/v1/browse?prettyPrint=false', { method: 'POST', credentials: 'include',
    headers: { 'Content-Type': 'application/json', 'Authorization': 'SAPISIDHASH ' + at + '_' + hash, 'X-Origin': location.origin, 'X-Goog-AuthUser': String(ytcfg.get('SESSION_INDEX') || 0) },
    body: JSON.stringify({ context: ytcfg.get('INNERTUBE_CONTEXT'), browseId: __ID__ }) });
  return await answer.text();
})()"#;

/// Authenticated continuation page (`continuationItemRenderer` token in JSON body).
const OWN_CONT: &str = r#"(async () => {
  const cookie = name => (document.cookie.split('; ').find(c => c.startsWith(name + '=')) || '').slice(name.length + 1);
  const at = Math.floor(Date.now() / 1000), key = cookie('SAPISID') || cookie('__Secure-3PAPISID');
  const sum = await crypto.subtle.digest('SHA-1', new TextEncoder().encode(at + ' ' + key + ' ' + location.origin));
  const hash = [...new Uint8Array(sum)].map(b => b.toString(16).padStart(2, '0')).join('');
  const answer = await fetch('/youtubei/v1/browse?prettyPrint=false', { method: 'POST', credentials: 'include',
    headers: { 'Content-Type': 'application/json', 'Authorization': 'SAPISIDHASH ' + at + '_' + hash, 'X-Origin': location.origin, 'X-Goog-AuthUser': String(ytcfg.get('SESSION_INDEX') || 0) },
    body: JSON.stringify({ context: ytcfg.get('INNERTUBE_CONTEXT'), continuation: __TOKEN__ }) });
  return await answer.text();
})()"#;

/// Authenticated continuation page (`nextContinuationData` token via query params + body, used by VLLM / Liked Songs).
const OWN_NEXT: &str = r#"(async () => {
  const cookie = name => (document.cookie.split('; ').find(c => c.startsWith(name + '=')) || '').slice(name.length + 1);
  const at = Math.floor(Date.now() / 1000), key = cookie('SAPISID') || cookie('__Secure-3PAPISID');
  const sum = await crypto.subtle.digest('SHA-1', new TextEncoder().encode(at + ' ' + key + ' ' + location.origin));
  const hash = [...new Uint8Array(sum)].map(b => b.toString(16).padStart(2, '0')).join('');
  const tok = __TOKEN__, q = encodeURIComponent(tok);
  const answer = await fetch('/youtubei/v1/browse?ctoken=' + q + '&continuation=' + q + '&type=next&prettyPrint=false', { method: 'POST', credentials: 'include',
    headers: { 'Content-Type': 'application/json', 'Authorization': 'SAPISIDHASH ' + at + '_' + hash, 'X-Origin': location.origin, 'X-Goog-AuthUser': String(ytcfg.get('SESSION_INDEX') || 0) },
    body: JSON.stringify({ context: ytcfg.get('INNERTUBE_CONTEXT'), continuation: tok }) });
  return await answer.text();
})()"#;

/// How the page stands.
#[derive(Debug, Default)]
pub struct Stands {
    pub id: String,
    pub state: i64,
    pub seconds: f64,
    pub length: f64,
    pub advert: bool,
    pub refused: bool,
}

/// The browser and the link to its one page. Dropping it ends the browser.
pub struct Page {
    child: Child,
    _job: Option<Job>,
    pub pid: u32,
    /// The link to a signed-in listener's page, where their lists are asked for. Nothing is played there.
    socket: Option<WebSocket<TcpStream>>,
    number: u64,
    /// The service's page is open in it.
    at_home: bool,
    /// The page with YouTube's player for others' pages; None in a browser that only fetches lists.
    given: Option<given::Given>,
    /// Since when it plays its song; or when a list was last asked of it.
    began: Instant,
    /// Its window is shown, far off the screen: a page has to be to begin, and then costs twice the work.
    shown: bool,
    /// Who was in front before it came up.
    front: ytmusic::Front,
    profile: PathBuf,
}

impl Page {
    /// The browser with the player, or (`lists`) the one with the service's page to ask the listener's lists of.
    pub fn start(profile: &Path, lists: bool, stop: &AtomicBool) -> Result<Page, String> {
        let browser = ytmusic::browser().ok_or(ytmusic::NO_BROWSER)?;
        std::fs::create_dir_all(profile).map_err(|error| error.to_string())?;
        // The window to sign in with has the folder: it is asked to close, for two browsers cannot share it.
        let since = Instant::now();
        while ytmusic::first_process(profile).is_some() {
            if since.elapsed() > Duration::from_secs(6) {
                return Err("the YouTube Music window is still open: close it".into());
            }
            ytmusic::close(profile);
            std::thread::sleep(Duration::from_millis(300));
        }
        let port_file = profile.join("DevToolsActivePort");
        let _ = std::fs::remove_file(&port_file);
        let folder = profile.display().to_string().replace('/', "\\");
        let mut switches: Vec<String> = LIGHT.iter().map(ToString::to_string).collect();
        let mut given = None;
        if !lists {
            // Only our page, steered by its own talk with us: no CDP debugging port -> zero 40-60s cutoffs.
            let ours = given::Given::new(&format!("{:08x}{:08x}", random(usize::MAX), random(usize::MAX))).map_err(|error| error.to_string())?;
            switches.retain(|switch| !["--app=", "--remote-debugging-port", "--window-size"].iter().any(|kind| switch.starts_with(kind)));
            switches.extend(SMALL.iter().map(ToString::to_string));
            switches.push(format!("--app={}", ours.address));
            given = Some(ours);
        }
        let front = ytmusic::Front::hold();
        let child = Command::new(browser).arg(format!("--user-data-dir={folder}")).args(&switches).spawn().map_err(|error| {
            front.free();
            error.to_string()
        })?;
        let job = Job::holding(&child);
        let pid = child.id();
        let mut started = Started(Some(child));
        let since = Instant::now();
        if let Some(ours) = given {
            while ours.how()?.is_none() {
                ytmusic::hide(pid);
                front.back(pid);
                if since.elapsed() > START_WAIT || stop.load(Ordering::SeqCst) {
                    front.free();
                    return Err("the service's player did not come up".into());
                }
                std::thread::sleep(Duration::from_millis(40));
            }
            ytmusic::aside(pid);
            front.back(pid);
            front.free();
            let child = started.0.take().ok_or("it is gone")?;
            return Ok(Page { child, _job: job, pid, socket: None, number: 0, at_home: false, given: Some(ours), began: Instant::now(), shown: true, front, profile: profile.to_path_buf() });
        }
        let port: u16 = loop {
            ytmusic::hide(pid);
            if let Some(port) = std::fs::read_to_string(&port_file).ok().and_then(|text| text.lines().next()?.trim().parse().ok()) {
                break port;
            }
            if since.elapsed() > START_WAIT || stop.load(Ordering::SeqCst) {
                return Err("it gave no link".into());
            }
            std::thread::sleep(Duration::from_millis(40));
        };
        let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(5))).build().into();
        let address = loop {
            ytmusic::hide(pid);
            let list = agent.get(format!("http://127.0.0.1:{port}/json")).call().ok().and_then(|mut answer| answer.body_mut().read_to_string().ok()).and_then(|text| serde_json::from_str::<Value>(&text).ok());
            if let Some(address) = list.as_ref().and_then(Value::as_array).and_then(|pages| pages.iter().find(|page| page["type"] == "page")).and_then(|page| page["webSocketDebuggerUrl"].as_str()) {
                break address.to_string();
            }
            if since.elapsed() > START_WAIT {
                return Err("it has no page".into());
            }
            std::thread::sleep(Duration::from_millis(60));
        };
        let stream = TcpStream::connect(("127.0.0.1", port)).map_err(|error| error.to_string())?;
        let _ = stream.set_read_timeout(Some(TIMEOUT));
        let _ = stream.set_nodelay(true);
        let (socket, _) = tungstenite::client(address, stream).map_err(|error| error.to_string())?;
        ytmusic::hide(pid);
        front.back(pid);
        front.free();
        let child = started.0.take().ok_or("it is gone")?;
        let mut page = Page { child, _job: job, pid, socket: Some(socket), number: 0, at_home: false, given: None, began: since, shown: false, front, profile: profile.to_path_buf() };
        page.call("Network.enable", json!({ "maxTotalBufferSize": 0, "maxResourceBufferSize": 0 }))?;
        page.call("Network.setBlockedURLs", json!({ "urls": NOT_LOADED }))?;
        // A page that is not seen does not begin to play: this one is told that it is.
        page.call("Emulation.setFocusEmulationEnabled", json!({ "enabled": true }))?;
        Ok(page)
    }

    fn call(&mut self, method: &str, with: Value) -> Result<Value, String> {
        self.number += 1;
        let socket = self.socket.as_mut().ok_or("this page has no link")?;
        socket.send(Message::text(json!({ "id": self.number, "method": method, "params": with }).to_string())).map_err(|error| error.to_string())?;
        loop {
            let said = socket.read().map_err(|error| error.to_string())?;
            let Message::Text(text) = said else {
                continue;
            };
            // What the page tells unasked is passed over without being read.
            if !text.starts_with("{\"id\"") {
                continue;
            }
            let said: Value = serde_json::from_str(&text).map_err(|error| error.to_string())?;
            if said["id"].as_u64() == Some(self.number) {
                return if said["error"].is_null() { Ok(said["result"].clone()) } else { Err(said["error"]["message"].to_string()) };
            }
        }
    }

    pub fn run(&mut self, script: &str) -> Result<Value, String> {
        let said = self.call("Runtime.evaluate", json!({ "expression": script, "awaitPromise": true, "returnByValue": true, "userGesture": true }))?;
        if said["exceptionDetails"].is_null() { Ok(said["result"]["value"].clone()) } else { Err(format!("the page: {}", said["exceptionDetails"]["exception"]["description"].as_str().unwrap_or("an error").lines().next().unwrap_or_default())) }
    }

    fn go(&mut self, address: &str, until: &str) -> Result<(), String> {
        self.call("Page.navigate", json!({ "url": address }))?;
        let since = Instant::now();
        while since.elapsed() < START_WAIT {
            std::thread::sleep(Duration::from_millis(80));
            if self.run(until).is_ok_and(|there| there == Value::Bool(true)) {
                self.at_home = true;
                return Ok(());
            }
        }
        Err("its page did not open".into())
    }

    /// Opens the service's page, if it is not open. Gives whether somebody is signed in there.
    fn home(&mut self) -> Result<bool, String> {
        if !self.at_home {
            self.go(SITE, "location.host == 'music.youtube.com' && !!window.ytcfg && !!ytcfg.get('INNERTUBE_CONTEXT')")?;
        }
        Ok(self.run("!!ytcfg.get('LOGGED_IN')")? == Value::Bool(true))
    }

    /// Plays the song `id` from second `from` on.
    pub fn load(&mut self, id: &str, from: f64, volume: u32) -> Result<(), String> {
        if !id.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte)) {
            return Err("that is no song".into());
        }
        let given = self.given.as_ref().ok_or("this page plays nothing")?;
        if !self.shown {
            ytmusic::aside(self.pid);
            self.shown = true;
        }
        given.load(id, from, volume);
        self.began = Instant::now();
        Ok(())
    }

    fn seek(&mut self, to: f64) {
        if let Some(given) = &self.given {
            given.tell(json!({ "do": "seek", "to": to }));
        }
    }

    fn play(&mut self, plays: bool) {
        if let Some(given) = &self.given {
            if plays && !self.shown {
                ytmusic::aside(self.pid);
                self.shown = true;
            }
            given.tell(json!({ "do": if plays { "play" } else { "pause" } }));
        }
    }

    pub fn volume(&mut self, volume: u32) -> Result<(), String> {
        self.given.as_ref().ok_or("this page plays nothing")?.tell(json!({ "do": "volume", "volume": volume }));
        Ok(())
    }

    /// Lets go of what the page used to come up: its own litter, then the memory its processes do not touch.
    fn slim(&mut self) {
        for pid in ytmusic::tree(self.pid, &crate::desktop::processes()) {
            unsafe {
                if let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SET_QUOTA, false, pid) {
                    let _ = K32EmptyWorkingSet(process);
                    let _ = CloseHandle(process);
                }
            }
        }
    }

    pub fn stands(&mut self) -> Result<Stands, String> {
        self.front.back(self.pid);
        let said: Value = match &self.given {
            Some(given) => {
                let mut how = given.how()?.unwrap_or_default();
                // This player does not say that it shows an advert: a song that is long in coming waits for one.
                // A song well begun plays on behind a hidden window, and nothing is drawn any more.
                if self.shown && how["state"] == 1 && how["at"].as_f64().unwrap_or(0.0) > 0.0 && self.began.elapsed() > HIDDEN_AFTER {
                    ytmusic::hide(self.pid);
                    self.shown = false;
                }
                how["ad"] = json!(how["ad"] == true || how["at"].as_f64().unwrap_or(0.0) <= 0.0 && how["state"] != 0 && how["no"] != true && self.began.elapsed() > ADVERT_AFTER);
                how
            }
            None => json!({}),
        };
        Ok(Stands { id: said["id"].as_str().unwrap_or_default().to_string(), state: said["state"].as_i64().unwrap_or(-1), seconds: said["at"].as_f64().unwrap_or(0.0), length: said["long"].as_f64().unwrap_or(0.0), advert: said["ad"] == true, refused: said["no"] == true })
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        RUNS.store(0, Ordering::SeqCst);
        // Asked first, so that a login is written down; ended for good when it does not go.
        if let Some(socket) = &mut self.socket {
            let _ = socket.get_mut().set_read_timeout(Some(Duration::from_secs(1)));
            let _ = self.call("Browser.close", json!({}));
        } else {
            ytmusic::close(&self.profile);
        }
        let since = Instant::now();
        while since.elapsed() < Duration::from_secs(2) {
            if !matches!(self.child.try_wait(), Ok(None)) {
                return;
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// A browser that is still starting: ended when that fails.
struct Started(Option<Child>);

impl Drop for Started {
    fn drop(&mut self) {
        if let Some(child) = &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

// ---- Reading what the service answers.

/// What plays goes to the front of its list, the rest behind it in no order.
fn shuffle(inner: &mut Inner) {
    if inner.list.is_empty() {
        return;
    }
    let at = inner.at.min(inner.list.len() - 1);
    inner.list.swap(0, at);
    inner.at = 0;
    for last in (2..inner.list.len()).rev() {
        let to = 1 + random(last);
        inner.list.swap(last, to);
    }
}

fn random(below: usize) -> usize {
    let mut bytes = [0u8; 4];
    let _ = getrandom::fill(&mut bytes);
    u32::from_le_bytes(bytes) as usize % below.max(1)
}

/// The same recording under two entries: one title but for a guest named in it, one artist, about one length. A
/// remix, a live version or an edition says so in its title, and is another.
fn same_song(one: &Entry, other: &Entry) -> bool {
    let title = |entry: &Entry| {
        let low = entry.title.to_lowercase();
        let end = ["(feat.", "(ft.", "[feat.", "(with ", "(official"].iter().filter_map(|mark| low.find(mark)).min().unwrap_or(low.len());
        low[..end].chars().filter(|letter| letter.is_alphanumeric()).collect::<String>()
    };
    let artist = |entry: &Entry| entry.by.to_lowercase().split([',', '&', '\u{2022}']).next().unwrap_or_default().trim().to_string();
    let length = one.seconds <= 0.0 || other.seconds <= 0.0 || (one.seconds - other.seconds).abs() <= 15.0;
    !title(one).is_empty() && title(one) == title(other) && !artist(one).is_empty() && artist(one) == artist(other) && length
}

fn only(entries: Vec<Entry>, kind: &str) -> Vec<Entry> {
    entries.into_iter().filter(|entry| entry.uri.contains(kind)).collect()
}

/// The first thing named `name`, however deep.
fn first<'a>(value: &'a Value, name: &str) -> Option<&'a Value> {
    match value {
        Value::Object(fields) => fields.get(name).or_else(|| fields.values().find_map(|value| first(value, name))),
        Value::Array(items) => items.iter().find_map(|value| first(value, name)),
        _ => None,
    }
}

/// Extracts the next track-list continuation token, supporting both modern `continuationItemRenderer`
/// and `nextContinuationData` inside playlist track shelves (never matching `sectionListRenderer`'s related footer).
fn more_of(value: &Value) -> Option<More> {
    if let Some(token) = first(value, "continuationItemRenderer").and_then(|cir| first(cir, "token")).and_then(Value::as_str).filter(|t| !t.is_empty()) {
        return Some(More::Command(token.to_string()));
    }
    for shelf in ["musicPlaylistShelfRenderer", "musicPlaylistShelfContinuation", "musicShelfContinuation"] {
        if let Some(token) = first(value, shelf)
            .and_then(|s| s.get("continuations"))
            .and_then(|c| first(c, "nextContinuationData"))
            .and_then(|d| d.get("continuation"))
            .and_then(Value::as_str)
            .filter(|t| !t.is_empty())
        {
            return Some(More::Next(token.to_string()));
        }
    }
    None
}

fn append_unique(songs: &mut Vec<Entry>, seen: &mut HashSet<String>, page: Vec<Entry>, head: &(String, String, String)) {
    for mut song in page {
        if !seen.insert(song.uri.clone()) {
            continue;
        }
        if song.image.is_empty() {
            (song.image, song.thumb) = (head.0.clone(), head.1.clone());
        }
        if song.by.is_empty() {
            song.by.clone_from(&head.2);
        }
        songs.push(song);
    }
}

fn url_encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

fn write_cache(rows: &[Entry]) -> String {
    let clean = |s: &str| s.replace(['\t', '\n', '\r'], " ");
    let mut out = String::with_capacity(rows.len() * 140);
    for row in rows {
        out.push_str(&clean(&row.uri));
        out.push('\t');
        out.push_str(&clean(&row.title));
        out.push('\t');
        out.push_str(&clean(&row.by));
        out.push('\t');
        out.push_str(&clean(&row.image));
        out.push('\t');
        out.push_str(&clean(&row.thumb));
        out.push('\t');
        out.push_str(&format!("{:.0}\n", row.seconds));
    }
    out
}

fn read_cache(text: &str) -> Vec<Entry> {
    text.lines()
        .filter_map(|line| {
            let mut p = line.split('\t');
            let uri = p.next()?.to_string();
            let title = p.next()?.to_string();
            if uri.is_empty() || title.is_empty() {
                return None;
            }
            let by = p.next().unwrap_or_default().to_string();
            let image = p.next().unwrap_or_default().to_string();
            let thumb = p.next().unwrap_or_default().to_string();
            let seconds = p.next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
            Some(Entry { uri, title, by, image, thumb, seconds, ..Entry::default() })
        })
        .collect()
}

fn words(text: &Value) -> String {
    text["runs"].as_array().map(|runs| runs.iter().filter_map(|run| run["text"].as_str()).collect()).unwrap_or_default()
}

/// A picture some 300 pixels a side, and a small one: the address says the size.
fn pictures(value: &Value) -> (String, String) {
    let Some(all) = first(value, "thumbnails").and_then(Value::as_array) else {
        return Default::default();
    };
    let Some(url) = all.last().and_then(|one| one["url"].as_str()) else {
        return Default::default();
    };
    match url.rsplit_once("=w").or_else(|| url.rsplit_once("=s").filter(|(_, side)| side.bytes().all(|byte| byte.is_ascii_digit()))) {
        Some((stem, _)) => (format!("{stem}=w300-h300-l90-rj"), format!("{stem}=w96-h96-l90-rj")),
        None => (url.to_string(), all.first().and_then(|one| one["url"].as_str()).unwrap_or(url).to_string()),
    }
}

/// "3:42", "1:02:07" in seconds; 0 for anything else.
fn seconds(text: &str) -> f64 {
    let parts: Option<Vec<u32>> = text.trim().split(':').map(|part| part.parse().ok()).collect();
    parts.filter(|parts| (2..=3).contains(&parts.len())).map_or(0.0, |parts| f64::from(parts.iter().fold(0, |sum, part| sum * 60 + part)))
}

fn uri_of(id: &str) -> Option<String> {
    let kind = if id.starts_with("VL") {
        "playlist"
    } else if id.starts_with("MPRE") {
        "album"
    } else if id.starts_with("MPSP") {
        "show"
    } else {
        return None;
    };
    Some(format!("yt:{kind}:{id}"))
}

/// Every playlist, album, show, song and episode in an answer, in its order.
pub fn cards(value: &Value) -> Vec<Entry> {
    let mut found = Vec::new();
    walk(value, &mut found);
    found
}

fn walk(value: &Value, found: &mut Vec<Entry>) {
    match value {
        Value::Array(items) => items.iter().for_each(|item| walk(item, found)),
        Value::Object(fields) => {
            for (name, value) in fields {
                let read = match name.as_str() {
                    "musicTwoRowItemRenderer" => two_rows(value),
                    "musicResponsiveListItemRenderer" => row(value),
                    "musicMultiRowListItemRenderer" => episode(value),
                    "playlistPanelVideoRenderer" => next_up(value),
                    _ => {
                        walk(value, found);
                        continue;
                    }
                };
                found.extend(read.filter(|entry| !entry.title.is_empty()));
            }
        }
        _ => {}
    }
}

/// "Album • Someone • 2026" without its first word, which the page already says.
fn who(text: &str) -> String {
    let parts: Vec<&str> = text.split(" \u{2022} ").map(str::trim).filter(|part| !["Album", "Single", "EP", "Playlist", "Podcast", "Song", "Video", "Episode"].contains(part)).collect();
    parts.first().map(|part| (*part).to_string()).unwrap_or_default()
}

fn two_rows(item: &Value) -> Option<Entry> {
    let end = &item["navigationEndpoint"];
    let uri = end["browseEndpoint"]["browseId"].as_str().and_then(uri_of).or_else(|| end["watchEndpoint"]["videoId"].as_str().map(|id| format!("yt:track:{id}")))?;
    let (image, thumb) = pictures(&item["thumbnailRenderer"]);
    let title = words(&item["title"]);
    Some(Entry { title: if uri == "yt:playlist:VLLM" { LIKED.into() } else { title }, by: who(&words(&item["subtitle"])), uri, image, thumb, ..Entry::default() })
}

fn row(item: &Value) -> Option<Entry> {
    let column = |at: usize| words(&item["flexColumns"][at]["musicResponsiveListItemFlexColumnRenderer"]["text"]);
    let video = item["playlistItemData"]["videoId"].as_str().or_else(|| first(&item["overlay"], "watchEndpoint").and_then(|end| end["videoId"].as_str()));
    let uri = item["navigationEndpoint"]["browseEndpoint"]["browseId"].as_str().and_then(uri_of).or_else(|| video.map(|id| format!("yt:track:{id}")))?;
    let (image, thumb) = pictures(&item["thumbnail"]);
    let second = column(1);
    let length = words(&item["fixedColumns"][0]["musicResponsiveListItemFixedColumnRenderer"]["text"]);
    let length = second.split(" \u{2022} ").map(seconds).fold(seconds(&length), f64::max);
    Some(Entry { title: column(0), by: who(&second), uri, image, thumb, seconds: length, ..Entry::default() })
}

fn episode(item: &Value) -> Option<Entry> {
    let id = first(&item["onTap"], "videoId").or_else(|| first(&item["overlay"], "videoId"))?.as_str()?;
    let (image, thumb) = pictures(&item["thumbnail"]);
    Some(Entry { title: words(&item["title"]), by: words(&item["subtitle"]), uri: format!("yt:track:{id}"), image, thumb, ..Entry::default() })
}

fn next_up(item: &Value) -> Option<Entry> {
    let (image, thumb) = pictures(&item["thumbnail"]);
    Some(Entry { title: words(&item["title"]), by: who(&words(&item["longBylineText"])), uri: format!("yt:track:{}", item["videoId"].as_str()?), image, thumb, seconds: seconds(&words(&item["lengthText"])), ..Entry::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tube() -> Tube {
        let folder = std::env::temp_dir().join(format!("tube-{}", std::process::id()));
        Tube::new(folder.clone(), Arc::new(Desktop::new(folder.join(ytmusic::NOTE), 100, |_| {})), |_| {})
    }

    fn song(number: usize) -> Entry {
        Entry { title: format!("Song {number}"), uri: format!("yt:track:{number}"), ..Entry::default() }
    }

    fn playing(tube: &Tube) -> String {
        tube.inner().playing.as_ref().map(|song| song.title.clone()).unwrap_or_default()
    }

    #[test]
    fn a_list_of_the_listeners_is_shown_as_it_last_came_while_a_song_plays() {
        let tube = tube();
        assert_eq!(tube.own("playlists", || Ok(vec![song(1)])).unwrap().len(), 1);
        // Nothing plays: it is asked for anew, and one that fails is shown as it was.
        assert_eq!(tube.own("playlists", || Ok(vec![song(1), song(2)])).unwrap().len(), 2);
        assert_eq!(tube.own("playlists", || Err("no".into())).unwrap().len(), 2);
        assert_eq!(tube.own("albums", || Err("no".into())), Err("no".to_string()));
        // A song is picked and listened to: nothing is asked for any more, but for what never came.
        tube.side.want(true);
        tube.side.fill(&mut [0; 960], true);
        tube.inner().load = Some(0.0);
        assert!(tube.plays());
        assert_eq!(tube.own("playlists", || panic!("asked for")).unwrap().len(), 2);
        assert_eq!(tube.ask_own("FEmusic_liked_albums"), Err(NOT_NOW.to_string()));
    }

    #[test]
    fn a_list_is_played_through_with_what_was_queued_first_and_the_modes_kept() {
        let tube = tube();
        tube.take_list(0, (0..3).map(song).collect(), 1, true);
        assert_eq!(playing(&tube), "Song 1");
        assert_eq!(tube.view().queue.len(), 1);
        assert!(tube.add(&song(9)).contains("Song 9"));
        tube.step(true, true);
        assert_eq!(playing(&tube), "Song 9");
        tube.step(true, true);
        assert_eq!(playing(&tube), "Song 2");
        // The end of the list: it stands there, unless it is to go round.
        tube.step(true, true);
        assert_eq!((playing(&tube).as_str(), tube.inner().paused), ("Song 2", true));
        tube.inner().repeat = Repeat::All;
        tube.step(true, true);
        assert_eq!(playing(&tube), "Song 0");
        tube.inner().repeat = Repeat::One;
        tube.step(true, true);
        assert_eq!(playing(&tube), "Song 0");
        tube.step(true, false);
        assert_eq!(playing(&tube), "Song 1");
    }

    #[test]
    fn back_is_to_the_songs_start_and_back_again_at_once_is_the_song_before() {
        let tube = tube();
        tube.take_list(0, (0..9).map(song).collect(), 5, true);
        tube.inner().waiting = false;
        tube.inner().seconds = 30.0;
        tube.skip(false);
        assert_eq!((playing(&tube).as_str(), tube.inner().load), ("Song 5", Some(0.0)));
        // The page has not begun it anew yet and says the old place.
        tube.inner().seconds = 30.0;
        tube.skip(false);
        assert_eq!(playing(&tube), "Song 4");
    }

    #[test]
    fn shuffled_every_song_is_still_there_once_and_the_order_comes_back() {
        let tube = tube();
        tube.take_list(0, (0..30).map(song).collect(), 4, true);
        tube.flip_shuffle();
        let mut uris: Vec<String> = tube.inner().list.iter().map(|song| song.uri.clone()).collect();
        assert_eq!((uris[0].as_str(), playing(&tube).as_str()), ("yt:track:4", "Song 4"));
        uris.sort_unstable();
        uris.dedup();
        assert_eq!(uris.len(), 30);
        tube.flip_shuffle();
        let inner = tube.inner();
        assert_eq!((inner.at, inner.list[5].title.as_str()), (4, "Song 5"));
    }

    #[test]
    fn the_song_that_was_picked_plays_and_its_list_follows() {
        let tube = Arc::new(tube());
        let list: Vec<Entry> = (0..20).map(|number| Entry { uri: format!("yt:track:{number}"), ..song(number) }).collect();
        for (number, shuffled) in [(7, false), (12, true)] {
            if shuffled {
                tube.flip_shuffle();
            }
            tube.play(&format!("yt:track:{number}"), Some("yt:playlist:1"), "", list.clone(), None);
            let there = || playing(&tube) == format!("Song {number}") && tube.inner().list.len() == 20;
            let began = Instant::now();
            while !there() && began.elapsed().as_secs() < 5 {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            assert!(there(), "shuffle {shuffled}: {} plays", playing(&tube));
            let inner = tube.inner();
            assert_eq!(inner.list[inner.at].title, format!("Song {number}"));
        }
    }

    #[test]
    fn a_pick_made_later_wins_over_one_still_being_fetched() {
        let tube = tube();
        tube.inner().pick = 2;
        tube.take_list(1, vec![song(1)], 0, true);
        assert_eq!(playing(&tube), "");
        tube.take_list(2, vec![song(2)], 0, true);
        assert_eq!(playing(&tube), "Song 2");
    }

    #[test]
    fn a_song_version_is_taken_only_when_it_is_the_same_recording() {
        let entry = |title: &str, by: &str, seconds: f64| Entry { title: title.into(), by: by.into(), seconds, ..Entry::default() };
        let video = entry("Gangsta's Paradise (feat. L.V.)", "Coolio", 257.0);
        assert!(same_song(&video, &entry("Gangsta\u{2019}s Paradise", "Coolio & L.V.", 242.0)));
        assert!(!same_song(&video, &entry("Gangsta's Paradise", "The Soul Jazz Era", 250.0)));
        assert!(!same_song(&video, &entry("Gangsta's Paradise (Live)", "Coolio", 257.0)));
        assert!(!same_song(&video, &entry("Gangsta's Paradise", "Coolio", 324.0)));
    }

    #[test]
    fn the_answers_are_read_as_what_they_are() {
        let text = |text: &str| json!({ "runs": [{ "text": text }] });
        let picture = json!({ "musicThumbnailRenderer": { "thumbnail": { "thumbnails": [{ "url": "https://x/abc=w60-h60-l90-rj" }] } } });
        let got = json!({ "contents": [
            { "musicTwoRowItemRenderer": { "title": text("Currents"), "subtitle": text("Album \u{2022} Tame Impala"), "thumbnailRenderer": picture, "navigationEndpoint": { "browseEndpoint": { "browseId": "MPREb_1" } } } },
            { "musicResponsiveListItemRenderer": { "playlistItemData": { "videoId": "v1" }, "thumbnail": picture, "flexColumns": [{ "musicResponsiveListItemFlexColumnRenderer": { "text": text("Let It Happen") } }, { "musicResponsiveListItemFlexColumnRenderer": { "text": text("Tame Impala \u{2022} Currents \u{2022} 7:48") } }] } },
            { "musicTwoRowItemRenderer": { "title": text("An artist"), "navigationEndpoint": { "browseEndpoint": { "browseId": "UC1" } } } },
        ] });
        let cards = cards(&got);
        assert_eq!(cards.len(), 2);
        assert_eq!((cards[0].uri.as_str(), cards[0].by.as_str(), cards[0].image.as_str()), ("yt:album:MPREb_1", "Tame Impala", "https://x/abc=w300-h300-l90-rj"));
        assert_eq!((cards[1].uri.as_str(), cards[1].by.as_str(), cards[1].seconds), ("yt:track:v1", "Tame Impala", 468.0));
        assert_eq!((seconds("1:02:07"), seconds("205M"), seconds("7")), (3727.0, 0.0, 0.0));
    }

    #[test]
    fn continuation_tokens_handle_modern_vllm_and_ignore_related_footer() {
        let modern = json!({
            "musicPlaylistShelfRenderer": {
                "contents": [
                    { "continuationItemRenderer": { "continuationEndpoint": { "continuationCommand": { "token": "tok_cmd" } } } }
                ]
            },
            "sectionListRenderer": {
                "continuations": [{ "nextContinuationData": { "continuation": "tok_related_footer" } }]
            }
        });
        assert_eq!(more_of(&modern), Some(More::Command("tok_cmd".into())));

        let vllm_shelf = json!({
            "musicPlaylistShelfRenderer": {
                "continuations": [{ "nextContinuationData": { "continuation": "tok_vllm_next" } }]
            }
        });
        assert_eq!(more_of(&vllm_shelf), Some(More::Next("tok_vllm_next".into())));

        let vllm_cont = json!({
            "continuationContents": {
                "musicPlaylistShelfContinuation": {
                    "continuations": [{ "nextContinuationData": { "continuation": "tok_page3" } }]
                }
            }
        });
        assert_eq!(more_of(&vllm_cont), Some(More::Next("tok_page3".into())));

        // sectionListRenderer's footer continuation must NOT be mistaken for more tracks.
        let related_only = json!({
            "sectionListRenderer": {
                "continuations": [{ "nextContinuationData": { "continuation": "tok_related_only" } }]
            }
        });
        assert_eq!(more_of(&related_only), None);
    }

    #[test]
    fn disk_cache_roundtrips_2000_liked_songs_fast_and_deduplicates() {
        let mut songs = Vec::new();
        let mut seen = HashSet::new();
        let batch: Vec<Entry> = (0..2000).map(|i| Entry {
            uri: format!("yt:track:id{i}"),
            title: format!("Song {i}"),
            by: format!("Artist {}", i % 50),
            image: format!("https://lh3.googleusercontent.com/art{i}=w300-h300-l90-rj"),
            thumb: format!("https://lh3.googleusercontent.com/art{i}=w96-h96-l90-rj"),
            seconds: 215.0,
            ..Entry::default()
        }).collect();
        let head = (String::new(), String::new(), String::new());
        append_unique(&mut songs, &mut seen, batch.clone(), &head);
        append_unique(&mut songs, &mut seen, batch[..100].to_vec(), &head);
        assert_eq!(songs.len(), 2000);
        let serialized = write_cache(&songs);
        let loaded = read_cache(&serialized);
        assert_eq!(loaded.len(), 2000);
        assert_eq!(loaded[0], songs[0]);
        assert_eq!(loaded[1999], songs[1999]);
        assert_eq!(Tube::cache_key("yt:playlist:VLLM"), LIKED_URI);
        assert_eq!(url_encode("4qmF+a/b=c"), "4qmF%2Ba%2Fb%3Dc");
    }
}
