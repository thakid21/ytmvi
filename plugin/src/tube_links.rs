//! Playlists of YouTube and YouTube Music the listener adds by their link, copied in the browser or the app
//! beforehand, as `free` does it for Spotify. No login: what everybody may open can be added. An album's link
//! is one too (the service shares an album as a playlist) and is kept as the album. A part of `tube`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde_json::{Value, json};

use super::{AGENT, Tube, cards, first, only, pictures, words};
use crate::model::Entry;

/// Special URI for the "+ Add playlist" card in the Playlists grid.
pub const ADD: &str = "add:playlist";

pub fn add_card() -> Entry {
    Entry { title: "+ Add playlist".into(), by: "Copy its link first".into(), uri: ADD.into(), ..Entry::default() }
}

const FILE: &str = "my-youtube-playlists.txt";
const HOSTS: [&str; 4] = ["music.youtube.com", "www.youtube.com", "m.youtube.com", "youtube.com"];
const SHORT_HOST: &str = "youtu.be";
/// The page of the whole service, asked why a list is not there: its music side does not say.
const WHOLE_SITE: &str = "https://www.youtube.com";
const WHOLE_VERSION: &str = "2.20261215.01.00";

pub const COPY_FIRST: &str = "Copy a playlist's link in YouTube first (Share, Copy link), then press this again";
const ONE_SONG: &str = "That link is of one song or video: open the playlist and copy its link";
const OWN: &str = "That list is only yours: copy the link of a public or unlisted playlist";
const MIX: &str = "That is an automatic mix, not a playlist: copy a playlist's link";
const PRIVATE: &str = "That playlist is private: make it unlisted or public, then try again";
const GONE: &str = "That playlist does not exist, or it is private";
const NOT_MUSIC: &str = "YouTube Music cannot open that playlist: try another one";
const EMPTY: &str = "Nothing in that playlist can be played";
const NO_ANSWER: &str = "YouTube Music did not answer: try again";
const HERE: &str = "That playlist is here already";
/// Now and then the service's first answer for a list lacks what the second has: it is asked again after this.
const ONCE_MORE: Duration = Duration::from_millis(700);

/// The id of the list in the link that was copied; else what to tell the listener.
pub fn list_of(copied: &str) -> Result<String, &'static str> {
    let copied = copied.trim();
    let bare = ["https://", "http://"].iter().find_map(|scheme| copied.get(..scheme.len()).filter(|start| start.eq_ignore_ascii_case(scheme)).map(|_| &copied[scheme.len()..])).unwrap_or(copied);
    let (host, rest) = bare.split_at(bare.find(['/', '?', '#']).unwrap_or(bare.len()));
    let rest = rest.split('#').next().unwrap_or_default();
    let (path, query) = rest.split_once('?').unwrap_or((rest, ""));
    let host = host.to_ascii_lowercase();
    let short = host == SHORT_HOST;
    if copied.contains(char::is_whitespace) || !(short || HOSTS.contains(&host.as_str())) {
        return Err(COPY_FIRST);
    }
    if !short && !["/watch", "/playlist"].contains(&path.trim_end_matches('/')) {
        return Err(if path.starts_with("/shorts/") { ONE_SONG } else { COPY_FIRST });
    }
    let list = query.split('&').find_map(|part| part.strip_prefix("list=")).filter(|list| !list.is_empty());
    match list {
        None if short || path.starts_with("/watch") => Err(ONE_SONG),
        None => Err(COPY_FIRST),
        // Watch later and the liked ones: everybody has their own under the same name.
        Some("WL" | "LL" | "LM") => Err(OWN),
        Some(list) if list.len() <= 80 && plain(list) => Ok(list.to_string()),
        Some(_) => Err(COPY_FIRST),
    }
}

fn plain(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
}

/// What was added, the last one first.
pub(super) struct Links {
    file: PathBuf,
    rows: Mutex<Vec<Entry>>,
    /// Some when what was added is no more what the library shows: with what was taken away since.
    changed: Mutex<Option<Vec<String>>>,
}

fn held<T>(what: &Mutex<T>) -> MutexGuard<'_, T> {
    what.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Links {
    pub fn new(folder: &Path) -> Links {
        let file = folder.join(FILE);
        let rows = std::fs::read_to_string(&file).unwrap_or_default().lines().filter_map(kept).collect();
        Links { file, rows: Mutex::new(rows), changed: Mutex::default() }
    }

    fn has(&self, uri: &str) -> bool {
        held(&self.rows).iter().any(|row| row.uri == uri)
    }

    fn keep(&self, rows: &[Entry], gone: Option<&str>, log: fn(&str)) {
        let bare = |text: &str| text.replace(['\t', '\n', '\r'], " ");
        let text: String = rows.iter().map(|row| format!("{}\t{}\t{}\t{}\t{}\n", row.uri, bare(&row.title), bare(&row.by), row.image, row.thumb)).collect();
        if let Err(error) = std::fs::write(&self.file, text) {
            log(&format!("YouTube Music: {} could not be written: {error}", self.file.display()));
        }
        held(&self.changed).get_or_insert_default().extend(gone.map(str::to_string));
    }
}

/// A line of the file.
fn kept(line: &str) -> Option<Entry> {
    let mut parts = line.split('\t');
    let uri = parts.next()?;
    let id = uri.strip_prefix("yt:playlist:VL").or_else(|| uri.strip_prefix("yt:album:MPRE"))?;
    let mut next = || parts.next().unwrap_or_default().to_string();
    let entry = Entry { uri: uri.into(), title: next(), by: next(), image: next(), thumb: next(), ..Entry::default() };
    (plain(id) && !entry.title.is_empty()).then_some(entry)
}

/// A list's page as a card, under `uri`; what to tell the listener when it holds nothing to play.
fn card(got: &Value, uri: &str) -> Option<Result<Entry, &'static str>> {
    let head = first(got, "musicResponsiveHeaderRenderer")?;
    let title = words(&head["title"]);
    if title.is_empty() {
        return None;
    }
    // An album says who it is by over its title; a playlist beside a small picture of them.
    let by = Some(words(&head["straplineTextOne"])).filter(|by| !by.is_empty()).or_else(|| head["facepile"]["avatarStackViewModel"]["text"]["content"].as_str().map(str::to_string)).unwrap_or_default();
    let (image, thumb) = pictures(&head["thumbnail"]);
    let songs = only(cards(got), ":track:");
    Some(if songs.is_empty() { Err(EMPTY) } else { Ok(Entry { title, by, uri: uri.to_string(), image, thumb, ..Entry::default() }) })
}

/// The album whose songs these are: the page of an album shared as a playlist has no name on it.
fn album_of(got: &Value) -> Option<String> {
    match got {
        Value::Object(fields) => fields.get("browseId").and_then(Value::as_str).filter(|id| id.starts_with("MPRE") && plain(id)).map(str::to_string).or_else(|| fields.values().find_map(album_of)),
        Value::Array(items) => items.iter().find_map(album_of),
        _ => None,
    }
}

/// Why a list cannot be opened, by what the whole service's page says of it.
fn why(list: &str, page: Option<&Value>) -> &'static str {
    // Those with this name are made by hand for everybody; the others are made while they play.
    if list.starts_with("RD") && !list.starts_with("RDCLAK") {
        return MIX;
    }
    let said = page.and_then(|page| page.get("alerts")).map(|alerts| alerts.to_string().to_ascii_lowercase()).unwrap_or_default();
    if said.contains("is private") {
        PRIVATE
    } else if page.is_some_and(|page| page.get("contents").is_some()) {
        NOT_MUSIC
    } else {
        GONE
    }
}

impl Tube {
    /// Adds the playlist whose link was copied. What came of it is told as news.
    pub fn add_link(self: &Arc<Tube>, copied: Option<&str>) -> String {
        let list = match copied.map_or(Err(COPY_FIRST), list_of) {
            Ok(list) => list,
            Err(said) => return said.to_string(),
        };
        if self.links.has(&format!("yt:playlist:VL{list}")) {
            return HERE.to_string();
        }
        let tube = self.clone();
        let run = move || {
            let said = match tube.open_link(&list) {
                Ok(entry) => tube.take_link(entry),
                Err(said) => said.to_string(),
            };
            (tube.log)(&format!("YouTube Music: a playlist by its link: {said}"));
            tube.inner().news.push(said);
        };
        match std::thread::Builder::new().name("youtube link".into()).spawn(run) {
            Ok(_) => "Adding the playlist...".to_string(),
            Err(_) => NO_ANSWER.to_string(),
        }
    }

    fn take_link(&self, entry: Entry) -> String {
        let mut rows = held(&self.links.rows);
        // The same one may have been on its way twice.
        if rows.iter().any(|row| row.uri == entry.uri) {
            return HERE.to_string();
        }
        let said = format!("Playlist added: {}", entry.title);
        rows.insert(0, entry);
        self.links.keep(&rows, None, self.log);
        said
    }

    /// The list with this id as a card; else what to tell the listener.
    pub fn open_link(&self, list: &str) -> Result<Entry, &'static str> {
        match self.look_at_link(list) {
            Err(GONE | NOT_MUSIC) => {
                std::thread::sleep(ONCE_MORE);
                self.look_at_link(list)
            }
            got => got,
        }
    }

    fn look_at_link(&self, list: &str) -> Result<Entry, &'static str> {
        let id = format!("VL{list}");
        let got = match self.ask("browse", json!({ "browseId": id })) {
            Ok(got) => got,
            Err(error) if error.contains("status: 400") || error.contains("status: 404") => {
                if self.signed_in() && !self.plays() {
                    self.ask_own(&id).unwrap_or(Value::Null)
                } else {
                    Value::Null
                }
            }
            Err(error) => {
                (self.log)(&format!("YouTube Music: a playlist could not be added: {error}"));
                return Err(NO_ANSWER);
            }
        };
        if let Some(card) = card(&got, &format!("yt:playlist:{id}")) {
            return card;
        }
        // Private playlist owned by the signed-in account: retry via authenticated session when idle.
        if self.signed_in() && !self.plays()
            && let Ok(own_got) = self.ask_own(&id)
            && let Some(card) = card(&own_got, &format!("yt:playlist:{id}"))
        {
            return card;
        }
        if let Some(album) = album_of(&got).filter(|_| list.starts_with("OLAK")) {
            let page = self.ask("browse", json!({ "browseId": album })).map_err(|_| NO_ANSWER)?;
            return card(&page, &format!("yt:album:{album}")).unwrap_or(Err(NOT_MUSIC));
        }
        Err(why(list, self.ask_whole(&id).as_ref()))
    }

    /// The same page of the whole service.
    fn ask_whole(&self, id: &str) -> Option<Value> {
        let body = json!({ "context": { "client": { "clientName": "WEB", "clientVersion": WHOLE_VERSION, "hl": "en" } }, "browseId": id });
        let request = self.agent.post(format!("{WHOLE_SITE}/youtubei/v1/browse?prettyPrint=false")).header("Content-Type", "application/json").header("User-Agent", AGENT).header("Cookie", "SOCS=CAI");
        let text = request.send(body.to_string()).ok()?.body_mut().with_config().limit(12 * 1024 * 1024).read_to_string().ok()?;
        serde_json::from_str(&text).ok()
    }

    /// Takes one that was added away again.
    pub fn remove_link(&self, uri: &str) -> Option<String> {
        let mut rows = held(&self.links.rows);
        let at = rows.iter().position(|row| row.uri == uri)?;
        let gone = rows.remove(at);
        self.links.keep(&rows, Some(uri), self.log);
        Some(format!("Removed: {}", gone.title))
    }

    /// The playlists `rows` with those that were added before them, each once.
    pub fn with_links(&self, rows: Vec<Entry>) -> Vec<Entry> {
        let mut all = held(&self.links.rows).clone();
        all.extend(rows.into_iter().filter(|row| !self.links.has(&row.uri)));
        all
    }

    /// Something was added or taken away since this was last asked: gives what was taken away.
    pub fn take_links_changed(&self) -> Option<Vec<String>> {
        held(&self.links.changed).take()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desktop::Desktop;

    fn tube(name: &str) -> (PathBuf, Arc<Tube>) {
        let folder = std::env::temp_dir().join(format!("tube-links-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        (folder.clone(), again(&folder))
    }

    fn again(folder: &Path) -> Arc<Tube> {
        Arc::new(Tube::new(folder.to_path_buf(), Arc::new(Desktop::new(folder.join("note.txt"), 100, |_| {})), |_| {}))
    }

    fn list(id: &str) -> Entry {
        Entry { title: format!("List {id}"), by: "ada".into(), uri: format!("yt:playlist:VL{id}"), image: "https://x/1".into(), ..Entry::default() }
    }

    #[test]
    fn a_link_is_read_in_each_of_its_forms() {
        let id = "PLMC9KNkIncKtPzgY-5rmhvj7fax8fdxoj";
        for copied in [
            format!("https://music.youtube.com/playlist?list={id}"),
            format!("https://music.youtube.com/playlist?list={id}&si=AbC_12"),
            format!("  https://www.youtube.com/playlist?list={id}\r\n"),
            format!("https://m.youtube.com/playlist?app=desktop&list={id}#top"),
            format!("https://youtube.com/playlist?list={id}"),
            format!("HTTP://WWW.YouTube.com/playlist/?list={id}"),
            format!("www.youtube.com/watch?v=dQw4w9WgXcQ&list={id}&index=3&t=12s"),
            format!("https://music.youtube.com/watch?v=dQw4w9WgXcQ&list={id}"),
            format!("https://youtu.be/dQw4w9WgXcQ?si=xyz&list={id}"),
            format!("https://youtu.be/dQw4w9WgXcQ?list={id}"),
        ] {
            assert_eq!(list_of(&copied).as_deref(), Ok(id), "{copied}");
        }
        assert_eq!(list_of("https://music.youtube.com/playlist?list=RDCLAK5uy_kmPRjHDECIcuVwnKsx2Ng7fyNgFKWNJFs").as_deref(), Ok("RDCLAK5uy_kmPRjHDECIcuVwnKsx2Ng7fyNgFKWNJFs"));
    }

    #[test]
    fn anything_else_is_refused_with_what_to_do() {
        for copied in ["", "a song", "https://music.youtube.com", "https://music.youtube.com/", "https://www.youtube.com/@someone", "https://www.youtube.com/playlist", "https://www.youtube.com/playlist?list=", "https://www.youtube.com/playlist?list=a/../b", "https://open.spotify.com/playlist/37i9dQZF1DXcBWIGoYBM5M", "https://example.com/playlist?list=PL1234567890", "https://www.youtube.com.example.com/playlist?list=PL1234567890", "https://www.youtube.com@example.com/playlist?list=PL1234567890", "https://example.com/?u=https://www.youtube.com/playlist?list=PL1234567890", "see https://www.youtube.com/playlist?list=PL1234567890", "https://www.youtube.com/playlist?playlist=PL1234567890"] {
            assert_eq!(list_of(copied), Err(COPY_FIRST), "{copied}");
        }
        for copied in ["https://www.youtube.com/watch?v=dQw4w9WgXcQ", "https://youtu.be/dQw4w9WgXcQ", "https://www.youtube.com/shorts/iV1wqjd-Dho"] {
            assert_eq!(list_of(copied), Err(ONE_SONG), "{copied}");
        }
        for own in ["WL", "LL", "LM"] {
            assert_eq!(list_of(&format!("https://www.youtube.com/playlist?list={own}")), Err(OWN));
        }
        // Letters that take more than one byte where the scheme would be.
        assert_eq!(list_of("ééééééééé"), Err(COPY_FIRST));
        for said in [COPY_FIRST, ONE_SONG, OWN, MIX, PRIVATE, GONE, NOT_MUSIC, EMPTY, NO_ANSWER, HERE] {
            assert!(said.len() <= 96, "too long for the panel's foot: {said}");
        }
    }

    #[test]
    fn why_a_list_is_not_there_is_said_as_the_service_says_it() {
        let alert = |text: &str| json!({ "alerts": [{ "alertRenderer": { "type": "ERROR", "text": { "runs": [{ "text": text }] } } }] });
        assert_eq!(why("RDAMVMdQw4w9WgXcQ", None), MIX);
        assert_eq!(why("RDCLAK5uy_x", Some(&alert("The playlist does not exist."))), GONE);
        assert_eq!(why("PL1", Some(&alert("This playlist is private."))), PRIVATE);
        assert_eq!((why("PL1", None), why("UU1", Some(&json!({ "contents": {} })))), (GONE, NOT_MUSIC));
    }

    #[test]
    fn a_page_gives_the_name_the_cover_and_who_made_it() {
        let text = |text: &str| json!({ "runs": [{ "text": text }] });
        let row = json!({ "musicResponsiveListItemRenderer": { "playlistItemData": { "videoId": "v1" }, "flexColumns": [{ "musicResponsiveListItemFlexColumnRenderer": { "text": text("One") } }], "menu": { "browseEndpoint": { "browseId": "MPREb_9" } } } });
        let head = json!({ "title": text("Night Drive"), "facepile": { "avatarStackViewModel": { "text": { "content": "ada" } } }, "thumbnail": { "thumbnails": [{ "url": "https://x/a=s192" }, { "url": "https://x/a=s1200" }] } });
        let page = json!({ "contents": [{ "musicResponsiveHeaderRenderer": head }, row] });
        let got = card(&page, "yt:playlist:VLPL1").unwrap().unwrap();
        assert_eq!((got.title.as_str(), got.by.as_str(), got.uri.as_str()), ("Night Drive", "ada", "yt:playlist:VLPL1"));
        assert_eq!(got.image, "https://x/a=w300-h300-l90-rj");
        assert_eq!(card(&json!({ "contents": [{ "musicResponsiveHeaderRenderer": head }] }), "x"), Some(Err(EMPTY)));
        assert_eq!((card(&json!({}), "x"), card(&json!({ "contents": [row] }), "x")), (None, None));
        assert_eq!((album_of(&page).as_deref(), album_of(&json!({}))), (Some("MPREb_9"), None));
    }

    #[test]
    fn what_was_added_is_there_once_and_the_next_time_and_can_be_taken_away() {
        let (folder, tube) = tube("kept");
        assert_eq!(tube.take_links_changed(), None);
        assert_eq!(tube.take_link(list("PL1")), "Playlist added: List PL1");
        assert_eq!(tube.take_link(Entry { title: "Two\tnames".into(), ..list("PL2") }), "Playlist added: Two\tnames");
        assert_eq!(tube.take_link(list("PL1")), HERE);
        // Pressed again with the same link, however it is written, nothing is asked.
        assert_eq!(tube.add_link(Some("https://youtu.be/dQw4w9WgXcQ?list=PL1&si=x")), HERE);
        assert_eq!((tube.add_link(None), tube.add_link(Some("words"))), (COPY_FIRST.to_string(), COPY_FIRST.to_string()));
        assert_eq!(tube.take_links_changed(), Some(Vec::new()));
        // The next launch: the last added first, and one the service shows as well is there once.
        let tube = again(&folder);
        let names = |tube: &Tube, rows: Vec<Entry>| tube.with_links(rows).into_iter().map(|row| row.title).collect::<Vec<_>>();
        assert_eq!(names(&tube, vec![list("PL1"), list("PL3")]), ["Two names", "List PL1", "List PL3"]);
        assert_eq!((tube.remove_link("yt:playlist:VLPL2").as_deref(), tube.remove_link("yt:playlist:VLPL3")), (Some("Removed: Two names"), None));
        assert_eq!(tube.take_links_changed(), Some(vec!["yt:playlist:VLPL2".to_string()]));
        assert_eq!(names(&again(&folder), Vec::new()), ["List PL1"]);
        // A spoilt file loses only its spoilt lines.
        std::fs::write(folder.join(FILE), "nonsense\nyt:playlist:VL../x\tA\nyt:track:1\tB\nyt:playlist:VLPL4\t\nyt:album:MPREb_1\tCurrents\tTame Impala\n").unwrap();
        assert_eq!(names(&again(&folder), Vec::new()), ["Currents"]);
        let _ = std::fs::remove_dir_all(folder);
    }
}
