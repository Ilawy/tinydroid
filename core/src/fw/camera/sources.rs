//! Where a virtual camera's pictures come from: one photo, a video that loops, or the computer's
//! own camera (whose frames arrive through `Host`).
use super::*;
use crate::fw::graphics::convert;
use crate::fw::media;
use crate::gfx::image;
use crate::gfx::paint::{Bmp, Fmt};
use crate::video::{start_codes, Decoder, Shot};

fn photo(data: &[u8]) -> Option<Rc<Bmp>> {
    let held = image::held(data);
    let b = image::decode(data, 1)?;
    let b = if held != 0 { image::upright(b, held) } else { b };
    let b = convert(&b, Fmt::Rgba);
    (b.w > 0 && b.h > 0).then(|| Rc::new(b))
}

/// A video file, decoded a frame at a time by the decoders of Player. It loops.
pub struct Video {
    d: Vec<u8>,
    movie: media::Movie,
    track: usize,
    dec: Option<Decoder>,
    sets: Vec<u8>,
    n: usize,
    i: usize,
    drained: bool,
    turn: u8,
    first: i64,
    cur: Option<(Rc<Bmp>, i64)>,
    /// on the camera's clock: when this pass through the file began, and when the next picture is due
    loop_at: u64,
    due_at: u64,
    pub fps: u32,
}

impl Video {
    pub fn new(d: Vec<u8>) -> Option<Video> {
        let movie = media::movie(media::moov(&d)?)?;
        let ti = movie.tracks.iter().position(|t| t.video && t.known())?;
        let t = &movie.tracks[ti];
        let (n, sets) = t.sets();
        let first = t.s[0].time;
        let turn = t.turn as u8;
        let fps = if t.s.len() > 1 { let dt = (t.s[1].time - first).max(1); (1_000_000 / dt).clamp(1, 60) as u32 } else { 30 };
        let mut v = Video { d, movie, track: ti, dec: None, sets, n, i: 0, drained: false, turn, first, cur: None, loop_at: 0, due_at: 0, fps };
        v.rewind();
        Some(v)
    }
    fn hevc(&self) -> bool { self.movie.tracks[self.track].hevc() }
    fn rewind(&mut self) {
        let mut d = if self.hevc() { Decoder::hevc() } else { Decoder::new() };
        d.push(&self.sets, 0);
        let _ = d.work(1);
        self.dec = Some(d);
        self.i = 0;
        self.drained = false;
    }
    fn pump(d: &mut Decoder) { while !d.work(1_000_000) {} }
    /// The next picture in display order, or None when this pass is over.
    fn decode(&mut self) -> Option<(Rc<Bmp>, i64)> {
        loop {
            let mut f = if let Some(d) = self.dec.as_mut() { Self::pump(d); d.frame() } else { None };
            if f.is_none() {
                if self.i < self.movie.tracks[self.track].s.len() {
                    let s = self.movie.tracks[self.track].s[self.i];
                    self.i += 1;
                    let at = s.at as usize;
                    let end = at.checked_add(s.size as usize)?;
                    let raw = self.d.get(at..end)?;
                    let annex = start_codes(raw, self.n);
                    let d = self.dec.as_mut()?;
                    d.push(&annex, s.time + s.late as i64);
                    continue;
                }
                if !self.drained { self.drained = true; if let Some(d) = self.dec.as_mut() { d.drain(); } continue; }
                return None;
            }
            if let Some(f) = f.take() { return Some(self.picture(f)); }
        }
    }
    fn picture(&self, f: Rc<Shot>) -> (Rc<Bmp>, i64) {
        let pts = f.pts;
        f.look();
        let f = if self.turn != 0 { f.turned(self.turn) } else { f };
        let b = convert(&Bmp::video(f), Fmt::Rgba);
        (Rc::new(b), pts - self.first)
    }
    /// The picture that belongs to `now` on the camera's clock.
    pub fn next(&mut self, now: u64) -> Option<Rc<Bmp>> {
        if self.cur.is_none() && self.loop_at == 0 {
            self.loop_at = now;
            if let Some((b, pts)) = self.decode() {
                self.due_at = now.saturating_add((pts.max(0) as u64) * 1000);
                self.cur = Some((b, pts));
            }
        }
        if self.cur.is_none() {
            self.rewind();
            self.loop_at = now;
            if let Some((b, pts)) = self.decode() {
                self.due_at = now.saturating_add((pts.max(0) as u64) * 1000);
                self.cur = Some((b, pts));
            }
        }
        // what was due before now is shown now; a slow computer does not queue the whole file
        let mut tries = 0;
        while now >= self.due_at && tries < 8 {
            tries += 1;
            match self.decode() {
                Some((b, pts)) => {
                    self.due_at = self.loop_at.saturating_add((pts.max(0) as u64) * 1000);
                    self.cur = Some((b, pts));
                    if self.due_at == 0 { self.due_at = now; }
                }
                None => {
                    self.rewind();
                    self.loop_at = now;
                    match self.decode() {
                        Some((b, pts)) => {
                            self.due_at = now.saturating_add((pts.max(0) as u64) * 1000);
                            self.cur = Some((b, pts));
                        }
                        None => { self.cur = None; break; }
                    }
                }
            }
        }
        self.cur.as_ref().map(|x| x.0.clone())
    }
    pub fn size(&self) -> (i32, i32) {
        let t = &self.movie.tracks[self.track];
        let (mut w, mut h) = (t.w as i32, t.h as i32);
        if self.turn & 1 != 0 { std::mem::swap(&mut w, &mut h); }
        (w.max(1), h.max(1))
    }
}

pub enum Source {
    Image { b: Rc<Bmp>, w: i32, h: i32 },
    Video { v: Video, w: i32, h: i32 },
    Live { w: i32, h: i32 },
}

impl Source {
    pub fn image(data: &[u8]) -> Option<Source> {
        let b = photo(data)?;
        Some(Source::Image { w: b.w, h: b.h, b })
    }
    pub fn video(data: Vec<u8>) -> Option<Source> {
        let v = Video::new(data)?;
        let (w, h) = v.size();
        Some(Source::Video { v, w, h })
    }
    pub fn live(w: i32, h: i32) -> Source { Source::Live { w, h } }
    pub fn size(&self) -> (i32, i32) {
        match self { Source::Image { w, h, .. } | Source::Video { w, h, .. } | Source::Live { w, h } => (*w, *h) }
    }
    pub fn fps(&self) -> u32 { match self { Source::Video { v, .. } => v.fps, _ => 30 } }
}
