//! Painting apart from the game's thread: while a canvas is noted (`note`), what is painted on it is only written
//! down, stroke by stroke; `Painter` then paints it on a thread of its own. A whole page of the panel takes several
//! milliseconds to paint, and the game waits for its script thread in every frame.

use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender, TryRecvError, channel};

use image::RgbaImage;

use crate::paint::{Canvas, Color, Face, Fonts};

/// One call of `Canvas`, with what it was given.
pub enum Stroke {
    Clear,
    Dot(i32, i32, Color, f32),
    Fill([i32; 4], Color),
    Round([i32; 4], f32, Color),
    Wash([i32; 4], f32, [u8; 3], u8),
    Erase([i32; 4]),
    Fade([i32; 4]),
    Ring([i32; 4], f32, f32, Color),
    Circle([f32; 3], Color),
    Play([f32; 3], Color),
    Pause([f32; 3], Color),
    Image(Arc<RgbaImage>, i32, i32, f32),
    Text(Fonts, Face, f32, [f32; 2], Color, String),
}

thread_local! {
    /// The canvas that is noted on this thread (where it lies), and its strokes so far.
    static NOTED: RefCell<Option<(usize, Vec<Stroke>)>> = const { RefCell::new(None) };
}

fn place(canvas: &Canvas) -> usize {
    std::ptr::from_ref(canvas) as usize
}

/// From here on `canvas` is not painted on, until `noted`.
pub fn note(canvas: &Canvas) {
    NOTED.set(Some((place(canvas), Vec::with_capacity(256))));
}

/// The strokes since `note`; None when nothing was noted.
pub fn noted() -> Option<Vec<Stroke>> {
    NOTED.take().map(|(_, strokes)| strokes)
}

/// Whether the stroke was written down: then it is not to be painted now.
pub fn takes(canvas: &Canvas, stroke: impl FnOnce() -> Stroke) -> bool {
    NOTED.with_borrow_mut(|noted| match noted {
        Some((at, strokes)) if *at == place(canvas) => {
            strokes.push(stroke());
            true
        }
        _ => false,
    })
}

fn paint(canvas: &mut Canvas, strokes: Vec<Stroke>) {
    for stroke in strokes {
        match stroke {
            Stroke::Clear => canvas.clear(),
            Stroke::Dot(x, y, color, coverage) => canvas.blend(x, y, color, coverage),
            Stroke::Fill(area, color) => canvas.fill(area, color),
            Stroke::Round(area, radius, color) => canvas.round(area, radius, color),
            Stroke::Wash(area, radius, color, alpha) => canvas.wash(area, radius, color, alpha),
            Stroke::Erase(area) => canvas.erase(area),
            Stroke::Fade(area) => canvas.fade(area),
            Stroke::Ring(area, radius, thick, color) => canvas.ring(area, radius, thick, color),
            Stroke::Circle([x, y, radius], color) => canvas.circle(x, y, radius, color),
            Stroke::Play([x, y, side], color) => canvas.play_sign(x, y, side, color),
            Stroke::Pause([x, y, side], color) => canvas.pause_sign(x, y, side, color),
            Stroke::Image(image, x, y, radius) => canvas.image(&image, x, y, radius),
            Stroke::Text(fonts, face, size, [x, baseline], color, text) => drop(canvas.text(&fonts, face, size, x, baseline, color, &text)),
        }
    }
}

/// Paints one canvas at a time on its own thread, which ends with it.
pub struct Painter {
    give: Sender<(Canvas, Vec<Stroke>)>,
    take: Receiver<Canvas>,
    busy: bool,
}

impl Painter {
    /// `work` starts the thread.
    pub fn new(work: impl FnOnce(Box<dyn FnOnce() + Send>)) -> Painter {
        let (give, given) = channel::<(Canvas, Vec<Stroke>)>();
        let (back, take) = channel();
        work(Box::new(move || {
            while let Ok((mut canvas, strokes)) = given.recv() {
                // A page that cannot be painted comes back as far as it got: nobody waits for it for ever.
                let _ = catch_unwind(AssertUnwindSafe(|| paint(&mut canvas, strokes)));
                if back.send(canvas).is_err() {
                    break;
                }
            }
        }));
        Painter { give, take, busy: false }
    }

    pub fn busy(&self) -> bool {
        self.busy
    }

    /// Gives `canvas` back when the thread is not there.
    pub fn begin(&mut self, canvas: Canvas, strokes: Vec<Stroke>) -> Result<(), Canvas> {
        match self.give.send((canvas, strokes)) {
            Ok(()) => {
                self.busy = true;
                Ok(())
            }
            Err(error) => {
                let (mut canvas, strokes) = error.0;
                paint(&mut canvas, strokes);
                Err(canvas)
            }
        }
    }

    /// The canvas, once it is painted. An error: it will not come back.
    pub fn done(&mut self) -> Result<Option<Canvas>, ()> {
        if !self.busy {
            return Ok(None);
        }
        match self.take.try_recv() {
            Ok(canvas) => {
                self.busy = false;
                Ok(Some(canvas))
            }
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => {
                self.busy = false;
                Err(())
            }
        }
    }
}
