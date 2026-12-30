//! Tries YouTube Music as the station's source without the game: lists, search, a song, the next one, and what
//! it takes.   tubecheck <folder> lists | tubecheck <folder> play <words> <out.wav> [long]
//!             tubecheck <folder> links <copied link>...     each added as the card does it, listed and opened
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use ytm_radio::audio::{RATE, wav};
use ytm_radio::desktop::Desktop;
use ytm_radio::library::{Library, Source};
use ytm_radio::model::Entry;
use ytm_radio::tube::Tube;
use ytm_radio::ytmusic;

static STOP: AtomicBool = AtomicBool::new(false);

fn main() {
    let asked: Vec<String> = std::env::args().skip(1).collect();
    let folder = PathBuf::from(&asked[0]);
    let _ = std::fs::create_dir_all(&folder);
    let log = |line: &str| println!("   . {line}");
    let side = Arc::new(Desktop::new(folder.join(ytmusic::NOTE), 100, log));
    let tube = Arc::new(Tube::new(folder.clone(), side.clone(), log));
    if asked[1] == "links" {
        let library = Arc::new(Library::of_tube(tube.clone(), log));
        let running = library.clone();
        std::thread::spawn(move || running.run(&STOP));
        while !library.get(&Source::Playlists).done {
            std::thread::sleep(Duration::from_millis(20));
        }
        let shown = || library.get(&Source::Playlists).rows.clone();
        println!("{} playlists before", shown().len());
        for link in &asked[2..] {
            let (began, before) = (Instant::now(), shown());
            let mut said = tube.add_link(Some(link));
            while said.starts_with("Adding") && began.elapsed() < Duration::from_secs(30) {
                std::thread::sleep(Duration::from_millis(20));
                said = tube.take_news().unwrap_or(said);
            }
            println!("{link}\n   {said} ({:.1} s)", began.elapsed().as_secs_f64());
            if said.starts_with("Playlist added") {
                std::thread::sleep(Duration::from_millis(200));
                let rows = shown();
                println!("   {} playlists now, the first: {:?}", rows.len(), rows[0]);
                assert!(!before.iter().any(|row| row.uri == rows[0].uri) || rows.len() == before.len());
                match tube.tracks(&rows[0].uri) {
                    Ok(songs) => println!("   in it {} songs: {:?}", songs.len(), songs.first().map(|song| (&song.title, &song.by, song.seconds, !song.image.is_empty()))),
                    Err(error) => println!("   FAILED {error}"),
                }
                // Picked, as far as that goes without a player: nothing is started and nothing sounds.
                tube.play(&rows[0].uri, None, &rows[0].title, Vec::new(), Some(rows[0].clone()));
                let picked = Instant::now();
                while tube.now().uri.is_empty() && picked.elapsed() < Duration::from_secs(20) {
                    std::thread::sleep(Duration::from_millis(20));
                }
                std::thread::sleep(Duration::from_millis(500));
                println!("   picked: {} by {}, then {:?}", tube.now().title, tube.now().by, tube.view().queue.iter().take(2).map(|song| &song.title).collect::<Vec<_>>());
            }
        }
        return;
    }
    if asked[1] == "lists" {
        let library = Arc::new(Library::of_tube(tube.clone(), log));
        let (running, began) = (library.clone(), Instant::now());
        std::thread::spawn(move || running.run(&STOP));
        for source in [Source::Playlists, Source::Shows, Source::Albums] {
            while !library.get(&source).done {
                std::thread::sleep(Duration::from_millis(20));
            }
            let rows = library.get(&source).rows.clone();
            println!("{source:?}: {} after {:.1} s; {:?}", rows.len(), began.elapsed().as_secs_f64(), rows.first());
            if let Some(row) = rows.first() {
                let began = Instant::now();
                match tube.tracks(&row.uri) {
                    Ok(songs) => println!("   in it {} in {:.1} s: {:?}", songs.len(), began.elapsed().as_secs_f64(), songs.first()),
                    Err(error) => println!("   FAILED {error}"),
                }
            }
        }
        let began = Instant::now();
        let found = tube.search("tame impala currents").expect("an answer");
        println!("search in {:.1} s", began.elapsed().as_secs_f64());
        for kind in &found.kinds {
            println!("   {}: {:?}", kind.len(), kind.first().map(|hit| (&hit.entry.title, &hit.entry.by, &hit.entry.uri, hit.entry.seconds)));
        }
        return;
    }
    if let Some(level) = std::env::var("LEVEL").ok().and_then(|level| level.parse().ok()) {
        ytm_radio::limit::choose(level);
    }
    side.want(true);
    let (running, capturing, playing) = (side.clone(), side.clone(), tube.clone());
    let threads = [std::thread::spawn(move || running.run(&STOP)), std::thread::spawn(move || capturing.capture(&STOP)), std::thread::spawn(move || playing.run(&STOP))];
    let mut sound: Vec<i16> = Vec::new();
    let began = Instant::now();
    // A playlist's own uri plays that; anything else is searched for.
    let song = if asked[2].contains(":playlist:") {
        Entry { title: "a playlist".into(), uri: asked[2].clone(), ..Default::default() }
    } else {
        tube.search(&asked[2]).expect("an answer").kinds[0][0].entry.clone()
    };
    println!("{:.1} s: picked {} by {}", began.elapsed().as_secs_f64(), song.title, song.by);
    // LISTS: the listener's own lists are being fetched when the song is picked.
    if std::env::var("LISTS").is_ok() {
        let asking = tube.clone();
        std::thread::spawn(move || println!("the lists: {:?}", asking.playlists().map(|rows| rows.len())));
        std::thread::sleep(Duration::from_millis(2500));
    }
    let picked = Instant::now();
    tube.play(&song.uri, None, &song.title, Vec::new(), None);
    let mut heard = None;
    let mut skipped: Option<Instant> = None;
    let mut out = [0i16; 960];
    let mut done = 0;
    // With `long` at the end one song is left alone, and how it stands and how loud it is is said every ten seconds.
    let long = asked.get(4).is_some_and(|word| word == "long");
    let (mut said, mut peak) = (0, 0);
    // With `tour` it is skipped, paused and left again and again, and every second is said how loud it is.
    let tour = asked.get(4).is_some_and(|word| word == "tour");
    let mut away = 0;
    // MOST: this many seconds in place of the usual.
    let most: Option<u64> = std::env::var("MOST").ok().and_then(|most| most.parse().ok());
    while picked.elapsed() < Duration::from_secs(if let Some(most) = most { most } else if tour { 400 } else if long { 170 } else { 60 }) {
        if picked.elapsed().as_secs() >= away {
            side.fill(&mut out, true);
        } else {
            out.fill(0);
        }
        sound.extend_from_slice(&out);
        let loud = out.iter().any(|sample| sample.unsigned_abs() > 200);
        if loud && heard.is_none() {
            heard = Some(picked.elapsed());
            println!("{:.1} s after the pick it is heard in the game: {:?}", picked.elapsed().as_secs_f64(), tube.now());
        }
        let at = picked.elapsed().as_secs();
        if long {
            peak = out.iter().map(|sample| sample.unsigned_abs()).max().unwrap_or(0).max(peak);
            if at / 10 > said {
                said = at / 10;
                let now = tube.now();
                println!("{at} s: {} {:.0} of {:.0} s, by {}, peak {peak}, takes {:?}", now.title, now.seconds, now.length, now.by, ytm_radio::limit::takes());
                peak = 0;
            }
            done = 9;
        }
        if tour {
            peak = out.iter().map(|sample| sample.unsigned_abs()).max().unwrap_or(0).max(peak);
            if at > said {
                said = at;
                let now = tube.now();
                println!("{at:>4} s  peak {peak:>5}  {:>6.1} of {:>4.0}  {}{}{}", now.seconds, now.length, if peak < 60 && !now.paused { "SILENT " } else { "" }, if now.paused { "paused " } else { "" }, now.title);
                peak = 0;
                // A step every twenty seconds: next, next, pause and on again, next, back.
                if std::env::var("BACK").is_ok() {
                    // To the song's start again and again, as "previous" does; now and then on to the next.
                    if at % 25 == 0 {
                        println!("-- {}", if at % 100 == 0 { "next" } else { "back to its start" });
                        tube.skip(at % 100 == 0);
                    }
                    continue;
                }
                match (at % 20, at / 20 % 5) {
                    (0, 1 | 2 | 4) => { if at >= away { println!("-- next"); tube.skip(true); } }
                    (0, 3) | (16, 3) => println!("-- paused: {}", tube.toggle_pause()),
                    (0, 0) => { let long = if at % 200 == 0 { 45 } else { 9 }; println!("-- listened to elsewhere for {long} s"); away = at + long; }
                    _ => {}
                }
            }
            done = 9;
        }
        if at >= 25 && done == 0 {
            done = 1;
            println!("paused: {}", tube.toggle_pause());
        } else if at >= 28 && done == 1 {
            done = 2;
            println!("paused: {}  {:?}", tube.toggle_pause(), tube.now());
        } else if at >= 33 && done == 2 {
            done = 3;
            println!("next up: {:?}", tube.view().queue.iter().take(3).map(|song| &song.title).collect::<Vec<_>>());
            tube.skip(true);
            skipped = Some(Instant::now());
        } else if at >= 45 && done == 3 {
            done = 4;
            println!("after the skip ({:.0} s ago): {:?}", skipped.unwrap().elapsed().as_secs_f64(), tube.now());
            let to = tube.now().length - tube.now().seconds - 5.0;
            println!("to its end: {}", tube.seek_by(to));
        }
        std::thread::sleep(Duration::from_millis(9));
        while (sound.len() / 2) as f64 / RATE as f64 > picked.elapsed().as_secs_f64() {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    println!("at the end: {:?}", tube.now());
    let _ = std::fs::write(&asked[3], wav(&sound));
    STOP.store(true, Ordering::SeqCst);
    for thread in threads {
        let _ = thread.join();
    }
    println!("closed");
}
