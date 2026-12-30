//! The panel's pictures let go while the panel is put away, and had back when it is shown again.

use super::{Layer, PANELS, PIECES, Screen, paint_pieces};

impl Screen {
    /// Lets go of what the panel is painted on, and of the covers no page needs: gives the bytes let go.
    pub fn rest(&mut self) -> usize {
        let held = self.held();
        self.layers[..PANELS].iter_mut().for_each(|layer| layer.canvas.rest());
        // The page is painted anew when it is next shown: its canvas comes back with that painting.
        self.painted_for.clear();
        self.shown.clear();
        // One that is being painted is let go when it comes.
        self.stale = self.painting();
        self.bar_for.clear();
        let (before, after) = self.covers.rest();
        held + (before - after)
    }

    /// Before the panel is shown after a rest: the pieces are painted again.
    pub fn wake(&mut self) {
        let Layer { canvas, version, .. } = &mut self.layers[PIECES];
        if canvas.rested() {
            canvas.clear();
            paint_pieces(canvas, &self.fonts);
            *version += 1;
        }
    }

    /// Bytes of canvas held now.
    pub fn held(&self) -> usize {
        self.layers[..PANELS].iter().map(|layer| layer.canvas.pixels.len()).sum()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::{Hints, Look, PAGE, PANEL, PARTS};
    use super::*;
    use crate::browse::{Browser, PLAYLISTS};
    use crate::covers::Covers;
    use crate::library::Library;

    #[test]
    fn a_panel_let_go_holds_no_canvas_and_is_painted_again_just_as_it_was() {
        let folder = std::env::temp_dir().join(format!("radio-screen-rest-{}", std::process::id()));
        let library = Library::with(&crate::demo::lists());
        let mut screen = Screen::new(Arc::new(Covers::new(folder.clone()))).expect("a font");
        let browser = Browser::on(PLAYLISTS, 9);
        let (now, hints, look) = (crate::demo::first(), Hints::pad(), Look { ground: 205, accent: [30, 215, 96, 255] });
        let sprites = screen.panel(&browser, &library, &now, &hints, &[], look);
        let whole = (PANEL[0] * PANEL[1] * 4 + PARTS[0] * PARTS[1] * 4) as usize;
        assert_eq!(screen.held(), whole);
        let before = (screen.layers[PAGE].canvas.clone(), screen.layers[PIECES].canvas.clone(), screen.layers[PAGE].version, screen.layers[PIECES].version);
        assert!(before.0.pixels.iter().any(|byte| *byte != 0));

        assert!(screen.rest() >= whole);
        assert_eq!(screen.held(), 0);
        // Let go twice, nothing more happens.
        assert_eq!(screen.rest(), 0);

        screen.wake();
        let again = screen.panel(&browser, &library, &now, &hints, &[], look);
        assert_eq!(again, sprites);
        assert!(screen.layers[PAGE].canvas == before.0 && screen.layers[PIECES].canvas == before.1);
        // Both count as new paintings: whoever holds the game's pictures hands them over again.
        assert!(screen.layers[PAGE].version > before.2 && screen.layers[PIECES].version > before.3);
        assert_eq!(screen.held(), whole);
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_page_painted_apart_is_the_same_page_and_the_one_before_it_stays_until_it_is_there() {
        let folder = std::env::temp_dir().join(format!("radio-screen-apart-{}", std::process::id()));
        let library = Library::with(&crate::demo::lists());
        let covers = Arc::new(Covers::new(folder.clone()));
        let (mut here, mut apart) = (Screen::new(covers.clone()).expect("a font"), Screen::new(covers).expect("a font"));
        apart.paint_apart(|run| drop(std::thread::spawn(run)));
        let (now, hints, look) = (crate::demo::first(), Hints::pad(), Look { ground: 205, accent: [30, 215, 96, 255] });
        let mut before = Vec::new();
        for tab in [PLAYLISTS, crate::browse::HOME, crate::browse::SEARCH, crate::browse::SETTINGS] {
            let browser = Browser::on(tab, 9);
            let sprites = here.panel(&browser, &library, &now, &hints, &[], look);
            let version = apart.layers[PAGE].version;
            assert_eq!(apart.panel(&browser, &library, &now, &hints, &[], look), before, "the page before");
            assert_eq!(apart.layers[PAGE].version, version);
            let began = std::time::Instant::now();
            while apart.layers[PAGE].version == version && began.elapsed().as_secs() < 5 {
                std::thread::sleep(std::time::Duration::from_millis(1));
                before = apart.panel(&browser, &library, &now, &hints, &[], look);
            }
            assert_eq!(before, sprites);
            assert!(apart.layers[PAGE].canvas == here.layers[PAGE].canvas, "kind {tab}");
        }
        // Put away while one is painted: that one is not taken for the next.
        apart.panel(&Browser::on(PLAYLISTS, 9), &library, &now, &hints, &[], look);
        apart.rest();
        apart.wake();
        let browser = Browser::on(crate::browse::HOME, 9);
        here.panel(&browser, &library, &now, &hints, &[], look);
        let version = apart.layers[PAGE].version;
        let began = std::time::Instant::now();
        while apart.layers[PAGE].version == version && began.elapsed().as_secs() < 5 {
            std::thread::sleep(std::time::Duration::from_millis(1));
            apart.panel(&browser, &library, &now, &hints, &[], look);
        }
        assert!(apart.layers[PAGE].canvas == here.layers[PAGE].canvas);
        let _ = std::fs::remove_dir_all(&folder);
    }
}
