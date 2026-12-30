//! Local YouTube IFrame Player API host page (`http://localhost:<port>/<key>`).
//!
//! Launches inside an isolated Edge/Chrome profile WITHOUT `--remote-debugging-port` so YouTube does
//! not terminate playback after 40-60 seconds, while still using the listener's signed-in YouTube
//! Music Premium session cookies for ad-free playback.

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// 200 by 200 is the smallest the YouTube IFrame player may be. `E` is the last error code.
const PAGE: &str = r#"<!doctype html><meta charset="utf-8"><meta name="referrer" content="strict-origin-when-cross-origin">
<title>YTMVI</title><body style="margin:0;background:#000"><div id="p"></div><script>
let P = null, E = null;
function onYouTubeIframeAPIReady() {
  new YT.Player('p', { width: 200, height: 200, playerVars: { autoplay: 1, playsinline: 1, origin: location.origin },
    events: { onReady: e => { P = e.target; talk(); }, onError: e => { E = e.data; } } });
}
const does = {
  load: d => { E = null; P.unMute(); P.setVolume(d.volume); P.loadVideoById({ videoId: d.id, startSeconds: d.from }); },
  play: () => P.playVideo(), pause: () => P.pauseVideo(), seek: d => P.seekTo(d.to, true), volume: d => P.setVolume(d.volume),
};
async function talk() {
  for (;;) {
    try {
      const v = P.getVideoData() || {};
      const how = { id: v.video_id || '', state: P.getPlayerState(), at: P.getCurrentTime() || 0, long: P.getDuration() || 0, no: E !== null };
      const answer = await fetch(location.pathname + '/next', { method: 'POST', body: JSON.stringify(how) });
      for (const d of await answer.json()) does[d.do](d);
    } catch (e) { await new Promise(r => setTimeout(r, 500)); }
  }
}
</script><script src="https://www.youtube.com/iframe_api"></script>"#;

const HOLD: Duration = Duration::from_millis(400);
const HOLD_LONG: Duration = Duration::from_secs(5);
const CLOSELY: f64 = 7.0;
const GONE: Duration = Duration::from_secs(12);

#[derive(Default)]
struct Talk {
    due: Vec<Value>,
    how: Option<(Value, Instant)>,
}

struct Shared {
    talk: Mutex<Talk>,
    bell: Condvar,
    over: AtomicBool,
}

fn hold(how: Option<&Value>) -> Duration {
    let number = |name: &str| how.and_then(|how| how[name].as_f64()).unwrap_or(0.0);
    let (at, long) = (number("at"), number("long"));
    if number("state") == 1.0 && at > CLOSELY && long - at > CLOSELY { HOLD_LONG } else { HOLD }
}

impl Shared {
    fn talk(&self) -> MutexGuard<'_, Talk> {
        self.talk.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn answer(&self, stream: &mut TcpStream, path: &str) -> std::io::Result<()> {
        stream.set_nonblocking(false)?;
        stream.set_read_timeout(Some(Duration::from_millis(800)))?;
        let (mut asked, mut piece) = (Vec::new(), [0; 2048]);
        let (line, body) = loop {
            let read = stream.read(&mut piece)?;
            asked.extend_from_slice(&piece[..read]);
            let text = String::from_utf8_lossy(&asked);
            if let Some((head, body)) = text.split_once("\r\n\r\n") {
                let long: usize = head.lines().find_map(|line| line.to_ascii_lowercase().strip_prefix("content-length:")?.trim().parse().ok()).unwrap_or(0);
                if body.len() >= long {
                    break (head.lines().next().unwrap_or_default().to_string(), body.to_string());
                }
            }
            if read == 0 || asked.len() > 16 * 1024 {
                return Ok(());
            }
        };
        let (kind, sort, said) = if line.starts_with(&format!("GET {path} ")) {
            ("200 OK", "text/html; charset=utf-8", PAGE.to_string())
        } else if line.starts_with(&format!("POST {path}/next ")) {
            let mut talk = self.talk();
            talk.how = serde_json::from_str(&body).ok().map(|how| (how, Instant::now()));
            let held = hold(talk.how.as_ref().map(|(how, _)| how));
            if talk.due.is_empty() {
                talk = self.bell.wait_timeout(talk, held).unwrap_or_else(|poisoned| poisoned.into_inner()).0;
            }
            ("200 OK", "application/json", Value::Array(std::mem::take(&mut talk.due)).to_string())
        } else {
            ("404 Not Found", "text/plain", String::new())
        };
        write!(stream, "HTTP/1.1 {kind}\r\nContent-Type: {sort}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{said}", said.len())
    }
}

/// Hosts the local YouTube IFrame player page and communicates with it over long-polling.
pub struct Given {
    pub address: String,
    shared: Arc<Shared>,
}

impl Given {
    pub fn new(key: &str) -> std::io::Result<Given> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let path = format!("/{key}");
        let address = format!("http://localhost:{}{path}", listener.local_addr()?.port());
        let shared = Arc::new(Shared { talk: Mutex::default(), bell: Condvar::new(), over: AtomicBool::new(false) });
        let ours = shared.clone();
        std::thread::Builder::new().stack_size(128 * 1024).spawn(move || {
            while !ours.over.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok(_) if ours.over.load(Ordering::SeqCst) => break,
                    Ok((mut stream, _)) => drop(ours.answer(&mut stream, &path)),
                    Err(_) => std::thread::sleep(Duration::from_millis(50)),
                }
            }
        })?;
        Ok(Given { address, shared })
    }

    pub fn tell(&self, what: Value) {
        self.shared.talk().due.push(what);
        self.shared.bell.notify_all();
    }

    pub fn load(&self, id: &str, from: f64, volume: u32) {
        self.tell(json!({ "do": "load", "id": id, "from": from, "volume": volume }));
    }

    pub fn how(&self) -> Result<Option<Value>, String> {
        match &self.shared.talk().how {
            Some((_, at)) if at.elapsed() > GONE => Err("its page fell silent".into()),
            how => Ok(how.as_ref().map(|(how, at)| {
                let mut how = how.clone();
                if let (Some(1), Some(from)) = (how["state"].as_i64(), how["at"].as_f64().filter(|from| *from > 0.0)) {
                    how["at"] = json!(from + at.elapsed().as_secs_f64());
                }
                how
            })),
        }
    }
}

impl Drop for Given {
    fn drop(&mut self) {
        self.shared.over.store(true, Ordering::SeqCst);
        self.shared.bell.notify_all();
        if let Some(port) = self.address.split(':').nth(2).and_then(|rest| rest.split('/').next()?.parse::<u16>().ok()) {
            let _ = TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(200));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_song_in_its_middle_is_left_alone_for_long() {
        let how = |state: i32, at: f64| hold(Some(&json!({ "state": state, "at": at, "long": 200.0 })));
        assert_eq!((how(1, 60.0), how(1, 2.0), how(1, 196.0), how(2, 60.0), hold(None)), (HOLD_LONG, HOLD, HOLD, HOLD, HOLD));
    }

    #[test]
    fn the_page_is_given_told_what_to_do_and_heard_and_nobody_else_is() {
        let given = Given::new("key").unwrap();
        let ask = |what: &str, body: &str| {
            let mut stream = TcpStream::connect(given.address.replace("http://localhost", "127.0.0.1").trim_end_matches("/key")).unwrap();
            write!(stream, "{what} HTTP/1.1\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
            let mut said = String::new();
            let _ = stream.read_to_string(&mut said);
            said
        };
        assert!(ask("GET /key", "").contains("youtube.com/iframe_api"));
        assert!(given.how().unwrap().is_none());
        given.load("abc", 3.0, 1);
        assert!(ask("POST /key/next", r#"{"id":"","state":-1}"#).contains(r#""id":"abc""#));
        assert!(ask("POST /key/next", r#"{"id":"abc","state":1}"#).ends_with("[]"));
        assert_eq!(given.how().unwrap().unwrap()["state"], 1);
        for other in ["GET /", "GET /other", "POST /next"] {
            assert!(ask(other, "{}").starts_with("HTTP/1.1 404"));
        }
    }
}
