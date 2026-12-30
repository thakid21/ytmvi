//! YouTube Music Premium library cache: playlists, Liked Songs, Home mixes, saved podcasts, albums,
//! recent items, and track listings, fetched on a background thread.

use std::collections::{HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use crate::model::Entry;
use crate::tube::Tube;

const FRESH_FOR: Duration = Duration::from_secs(600);
const RECENT_FRESH_FOR: Duration = Duration::from_secs(60);
const IDLE: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Source {
    Playlists,
    Shows,
    Albums,
    /// Personalized Home mixes & picks (`FEmusic_home`).
    Home,
    /// Recently played items remembered locally.
    Recent,
    /// Episodes of a podcast show.
    Episodes(String),
    /// Songs of a playlist, album, or Liked Songs (`yt:LM:collection`).
    Tracks(String),
}

#[derive(Debug, Clone, Default)]
pub struct Listing {
    pub rows: Vec<Entry>,
    pub done: bool,
    pub failed: Option<String>,
    fetched_at: Option<Instant>,
}

enum Job {
    Fetch(Source),
}

pub struct Library {
    lists: Mutex<HashMap<Source, Arc<Listing>>>,
    jobs: Mutex<VecDeque<Job>>,
    version: AtomicU32,
    tube: Option<Arc<Tube>>,
    log: fn(&str),
}

impl Library {
    pub fn of_tube(tube: Arc<Tube>, log: fn(&str)) -> Library {
        Library { tube: Some(tube), log, ..Library::with(&[]) }
    }

    /// Static library for demo mode and unit tests.
    pub fn with(lists: &[(Source, Vec<Entry>)]) -> Library {
        let library = Library {
            lists: Mutex::default(),
            jobs: Mutex::default(),
            version: AtomicU32::new(0),
            tube: None,
            log: |_| {},
        };
        for (source, rows) in lists {
            library.set(source, Listing { rows: rows.clone(), done: true, failed: None, fetched_at: Some(Instant::now()) });
        }
        library
    }

    pub fn tube(&self) -> Option<&Arc<Tube>> {
        self.tube.as_ref()
    }

    pub fn connected(&self) -> bool {
        true
    }

    pub fn user(&self) -> Option<String> {
        None
    }

    pub fn version(&self) -> u32 {
        self.version.load(Ordering::Relaxed)
    }

    pub fn answered(&self) -> Option<bool> {
        let lists = self.lists();
        let own = [Source::Playlists, Source::Shows, Source::Albums, Source::Home];
        let asked = own.iter().filter_map(|source| lists.get(source)).filter(|listing| listing.done && listing.fetched_at.is_some());
        asked.max_by_key(|listing| listing.fetched_at).map(|listing| listing.failed.is_none())
    }

    pub fn recent(&self) -> Arc<Listing> {
        self.get(&Source::Recent)
    }

    pub fn lacks_recent(&self) -> bool {
        false
    }

    pub fn takes_links(&self) -> bool {
        self.tube.is_some()
    }

    pub fn liked_songs(&self) -> Option<String> {
        if let Some(tube) = &self.tube {
            return tube.liked_songs();
        }
        self.lists().keys().find_map(|source| match source {
            Source::Tracks(of) if of.ends_with(":collection") => Some(of.clone()),
            _ => None,
        })
    }

    pub fn get(&self, source: &Source) -> Arc<Listing> {
        let known = self.lists().get(source).cloned();
        let fresh_for = if *source == Source::Recent { RECENT_FRESH_FOR } else { FRESH_FOR };
        if known.as_ref().and_then(|listing| listing.fetched_at).is_none_or(|at| at.elapsed() >= fresh_for) {
            let mut jobs = self.jobs();
            if !jobs.iter().any(|job| matches!(job, Job::Fetch(wanted) if wanted == source)) {
                jobs.push_back(Job::Fetch(source.clone()));
            }
        }
        known.unwrap_or_default()
    }

    pub fn forget(&self) {
        self.lists().clear();
        self.version.fetch_add(1, Ordering::Relaxed);
    }

    pub fn named(&self, uri: &str) -> Option<Entry> {
        self.lists().values().flat_map(|listing| &listing.rows).find(|row| row.uri == uri).cloned()
    }

    pub fn why_not(&self) -> (&'static str, &'static str) {
        ("Sign in to YouTube Music Premium", "Open Settings in the radio menu and press Sign in once")
    }

    pub fn run(&self, stop: &AtomicBool) {
        while !stop.load(Ordering::SeqCst) {
            let Some(tube) = &self.tube else {
                std::thread::sleep(IDLE * 4);
                continue;
            };
            if let Some(gone) = tube.take_links_changed() {
                self.show_links(tube, &gone);
            }
            let next = self.jobs().pop_front();
            match next {
                Some(Job::Fetch(source)) => self.fetch_tube(tube, &source),
                None => std::thread::sleep(IDLE),
            }
        }
    }

    fn fetch_tube(&self, tube: &Tube, source: &Source) {
        let before = self.lists().get(source).cloned().unwrap_or_default();
        let own = tube.signed_in();
        let fetched = match source {
            Source::Playlists => tube.playlists(),
            Source::Shows => tube.shows(),
            Source::Albums => tube.albums(),
            Source::Home => tube.home_mixes(),
            Source::Recent => Ok(tube.recent()),
            Source::Episodes(of) | Source::Tracks(of) => {
                // Show disk/memory cached tracks immediately while refreshing or streaming more pages.
                if before.rows.is_empty()
                    && let Some(cached) = tube.cached_tracks(of)
                {
                    self.set(source, Listing { rows: cached, done: false, failed: None, fetched_at: Some(Instant::now()) });
                }
                tube.tracks_stream(of, |rows| {
                    self.set(source, Listing { rows: rows.to_vec(), done: false, failed: None, fetched_at: Some(Instant::now()) });
                })
            }
        };
        if own && !tube.signed_in() {
            self.jobs().push_front(Job::Fetch(source.clone()));
            return;
        }
        let (rows, failed) = match fetched {
            Ok(rows) => (rows, None),
            Err(error) => {
                (self.log)(&format!("YouTube Music: a list did not come: {error}"));
                let fallback = self.lists().get(source).map(|l| l.rows.clone()).filter(|r| !r.is_empty()).unwrap_or_else(|| before.rows.clone());
                (fallback, Some(error))
            }
        };
        let rows = if *source == Source::Playlists { tube.with_links(rows) } else { rows };
        self.set(source, Listing { rows, done: true, failed, fetched_at: Some(Instant::now()) });
    }

    fn show_links(&self, tube: &Tube, gone: &[String]) {
        let known = self.lists().get(&Source::Playlists).cloned();
        if let Some(listing) = known.filter(|listing| listing.done) {
            let mut listing = listing.as_ref().clone();
            listing.rows.retain(|row| !gone.contains(&row.uri));
            listing.rows = tube.with_links(listing.rows);
            self.set(&Source::Playlists, listing);
        }
    }

    pub(crate) fn set(&self, source: &Source, listing: Listing) {
        let mut lists = self.lists();
        lists.insert(source.clone(), Arc::new(listing));
        let rows = lists.values().flat_map(|listing| &listing.rows);
        let bytes = rows.clone().map(|row| size_of::<Entry>() + row.title.len() + row.by.len() + row.uri.len() + row.image.len() + row.thumb.len()).sum();
        crate::mem::hold(crate::mem::Holder::Library, bytes, rows.count());
        drop(lists);
        self.version.fetch_add(1, Ordering::Relaxed);
    }

    fn lists(&self) -> MutexGuard<'_, HashMap<Source, Arc<Listing>>> {
        self.lists.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn jobs(&self) -> MutexGuard<'_, VecDeque<Job>> {
        self.jobs.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_playlist_added_by_its_link_is_shown_at_once_and_gone_when_it_is_taken_away() {
        let folder = std::env::temp_dir().join(format!("ytm-library-links-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("my-youtube-playlists.txt"), "yt:playlist:VLPL1\tMine\n").unwrap();
        let tube = Arc::new(Tube::new(folder.clone(), Arc::new(crate::desktop::Desktop::new(folder.join("note.txt"), 100, |_| {})), |_| {}));
        let library = Library::of_tube(tube.clone(), |_| {});
        assert!(library.takes_links() && !Library::with(&[]).takes_links());
        let titles = || library.lists().get(&Source::Playlists).map(|listing| listing.rows.iter().map(|row| row.title.clone()).collect::<Vec<_>>());
        library.show_links(&tube, &[]);
        assert_eq!(titles(), None);
        let row = |id: &str, title: &str| Entry { uri: format!("yt:playlist:VL{id}"), title: title.into(), ..Entry::default() };
        library.set(&Source::Playlists, Listing { rows: vec![row("PL1", "Theirs"), row("PL2", "Hits")], done: true, ..Listing::default() });
        library.show_links(&tube, &[]);
        assert_eq!(titles().unwrap(), ["Mine", "Hits"]);
        assert!(tube.remove_link("yt:playlist:VLPL1").is_some());
        library.show_links(&tube, &tube.take_links_changed().unwrap());
        assert_eq!(titles().unwrap(), ["Hits"]);
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn answered_tracks_latest_completed_library_fetch() {
        let library = Library::with(&[]);
        assert_eq!(library.answered(), None);
        let start = Instant::now();
        let came = |after: u64, failed: Option<&str>, done: bool| Listing { rows: Vec::new(), done, failed: failed.map(str::to_string), fetched_at: Some(start + Duration::from_secs(after)) };
        library.set(&Source::Playlists, came(1, None, false));
        assert_eq!(library.answered(), None);
        library.set(&Source::Playlists, came(1, None, true));
        assert_eq!(library.answered(), Some(true));
        library.set(&Source::Albums, came(2, Some("no answer"), true));
        assert_eq!(library.answered(), Some(false));
        library.set(&Source::Home, came(3, None, true));
        assert_eq!(library.answered(), Some(true));
    }
}
