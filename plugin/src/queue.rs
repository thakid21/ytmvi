//! Queue helper for YouTube Music tracks.

use crate::browse::Browser;
use crate::library::Library;
use crate::model::Entry;

/// YouTube Music queues individual tracks.
pub fn takes(uri: &str) -> bool {
    uri.starts_with("yt:track:")
}

/// The song or episode highlighted inside an opened playlist/album/podcast.
pub fn song_on(browser: &Browser, library: &Library) -> Option<Entry> {
    let detail = browser.detail.as_ref()?;
    if browser.on_now || browser.chip.is_some() || browser.device.is_some() || detail.button.is_some() {
        return None;
    }
    library.get(&detail.source).rows.get(detail.at).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::browse::Key;
    use crate::library::Source;

    #[test]
    fn only_a_song_the_listener_is_on_can_be_queued() {
        let songs = Source::Tracks("yt:playlist:0".into());
        let entry = |kind: &str, number: usize| Entry { title: format!("{kind} {number}"), uri: format!("yt:{kind}:{number}"), ..Entry::default() };
        let library = Library::with(&[(Source::Playlists, vec![entry("playlist", 0)]), (songs, (0..4).map(|number| entry("track", number)).collect())]);
        let mut browser = Browser::on(crate::browse::PLAYLISTS, 0);
        assert!(takes("yt:track:1") && !takes("yt:album:3") && !takes("yt:playlist:4"));
        assert_eq!(song_on(&browser, &library), None);
        browser.press(Key::Next, &library);
        assert_eq!(song_on(&browser, &library), None);
        browser.press(Key::Take, &library);
        assert_eq!(song_on(&browser, &library), None);
        for _ in 0..3 {
            browser.press(Key::Next, &library);
        }
        assert_eq!(song_on(&browser, &library).map(|song| song.uri), Some("yt:track:1".to_string()));
        browser.rest(&library);
        assert_eq!(song_on(&browser, &library), None);
    }
}
