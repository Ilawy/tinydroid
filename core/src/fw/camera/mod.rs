//! A camera that is not hardware: one virtual device whose sensor is a photo, a looping video or
//! the computer's own camera. Camera2's framework asks the service in `Cam.java`; the service asks
//! this engine for streams, frames and results.
mod meta;
mod sources;
mod tags;
use crate::fw::os::Cb;
use crate::fw::view::{self, SurfRc};
use crate::fw::*;
use crate::gfx::paint::{Bmp, Fmt};
use crate::heap::*;
use crate::vm::*;
use sources::Source;
use std::collections::VecDeque;
use std::rc::Rc;

/// What the host was told to put in front of the camera.
pub enum Input { Image(Vec<u8>), Video(Vec<u8>), Live(usize) }
pub struct Setup { pub input: Input, pub lens: i32 }

const PRIVATE: i32 = 0x22;
const YUV420: i32 = 0x23;
const JPEG: i32 = 256;
const RGBA: i32 = 1;
const RGB565: i32 = 4;

struct Stream { surf: SurfRc, w: i32, h: i32, fmt: i32 }
struct Job { streams: Vec<usize>, quality: i32 }
struct Pending { job: usize, request: i32, subseq: i32 }
struct Repeat { jobs: Vec<usize>, subseqs: Vec<i32>, request: i32, idx: usize, fps: u32, at: u64 }

pub struct Camera {
    pub on: bool,
    pub lens: i32,
    w: i32,
    h: i32,
    fps: u32,
    src: Option<Source>,
    live_index: usize,
    live_open: bool,
    live: Vec<u8>,
    live_frame: Option<Rc<Bmp>>,
    streams: Vec<Option<Stream>>,
    jobs: Vec<Option<Job>>,
    pending: VecDeque<Pending>,
    repeat: Option<Repeat>,
    produced: i64,
    /// the CamSession to tell that a frame is done, as a global reference
    listener: u32,
}
impl Default for Camera {
    fn default() -> Camera {
        Camera { on: false, lens: 1, w: 0, h: 0, fps: 30, src: None, live_index: 0, live_open: false, live: vec![], live_frame: None, streams: vec![], jobs: vec![], pending: VecDeque::new(), repeat: None, produced: 0, listener: 0 }
    }
}

/// Put the camera the host offers into the device, or none.
pub fn init(vm: &mut Vm) {
    let Some(setup) = vm.host.camera_input() else { return };
    let mut cam = Camera { lens: setup.lens, ..Default::default() };
    let src = match setup.input {
        Input::Image(d) => match Source::image(&d) {
            Some(s) => Some(s),
            None => { vm.log(5, "camera", "the image could not be read"); None }
        },
        Input::Video(d) => match Source::video(d) {
            Some(s) => Some(s),
            None => { vm.log(5, "camera", "the video could not be read (MP4 with H.264 or H.265 is needed)"); None }
        },
        Input::Live(i) => {
            cam.live_index = i;
            match vm.host.camera_open(i) {
                Ok((w, h)) => { cam.live_open = true; Some(Source::live(w as i32, h as i32)) },
                Err(e) => { vm.log(5, "camera", &e); None }
            }
        },
    };
    let Some(src) = src else { return };
    let (w, h) = src.size();
    if w <= 0 || h <= 0 { return; }
    cam.fps = src.fps();
    cam.w = w;
    cam.h = h;
    cam.src = Some(src);
    cam.on = true;
    vm.log(4, "camera", &format!("virtual camera {w}x{h} at {fps} fps", fps = cam.fps));
    vm.ext.fw.camera = cam;
}

impl Camera {
    fn frame(&mut self, vm: &mut Vm, now: u64) -> Option<Rc<Bmp>> {
        let src = self.src.as_mut()?;
        match src {
            Source::Image { b, .. } => Some(b.clone()),
            Source::Video { v, .. } => v.next(now),
            Source::Live { .. } => {
                let host = &mut *vm.host;
                let got = host.camera_latest(&mut self.live);
                if let Some((w, h, _)) = got {
                    self.live_frame = Some(from_rgba(w as i32, h as i32, &self.live)?);
                }
                self.live_frame.clone()
            }
        }
    }
    fn stop_live(&mut self, vm: &mut Vm) {
        if self.live_open { vm.host.camera_close(); self.live_open = false; }
        self.live_frame = None;
    }
    fn finish(&mut self, vm: &mut Vm) {
        if self.listener != 0 { vm.drop_global(self.listener); self.listener = 0; }
        self.stop_live(vm);
    }
}

fn from_rgba(w: i32, h: i32, d: &[u8]) -> Option<Rc<Bmp>> {
    if w <= 0 || h <= 0 || d.len() < (w as usize) * (h as usize) * 4 { return None; }
    let b = Bmp::new(w, h, Fmt::Rgba);
    {
        let mut p = b.px.borrow_mut();
        let words = unsafe { std::slice::from_raw_parts_mut(p.as_mut_ptr() as *mut u32, w as usize * h as usize) };
        for (i, px) in d.chunks_exact(4).take(words.len()).enumerate() {
            // Bmp's words are the bytes in the order red, green, blue, alpha
            words[i] = (px[0] as u32) | (px[1] as u32) << 8 | (px[2] as u32) << 16 | 0xff00_0000;
        }
    }
    b.opaque.set(true);
    Some(Rc::new(b))
}

/// Scale to w by h, cropping the middle of the source so that nothing is stretched.
fn scaled(src: &Bmp, dw: i32, dh: i32) -> Bmp {
    let (sw, sh) = (src.w.max(1), src.h.max(1));
    let (dw, dh) = (dw.max(1), dh.max(1));
    let o = Bmp::new(dw, dh, Fmt::Rgba);
    let (swf, shf) = (sw as f64, sh as f64);
    let da = dw as f64 / dh as f64;
    let (cw, ch) = if swf / shf > da { (shf * da, shf) } else { (swf, swf / da) };
    let (cx, cy) = ((swf - cw) / 2.0, (shf - ch) / 2.0);
    let mut r0 = vec![0u32; sw as usize];
    let mut r1 = vec![0u32; sw as usize];
    let (mut y0c, mut y1c) = (-1i32, -1i32);
    let mut out = o.px.borrow_mut();
    let words = unsafe { std::slice::from_raw_parts_mut(out.as_mut_ptr() as *mut u32, dw as usize * dh as usize) };
    for y in 0..dh {
        let fy = cy + ((y as f64 + 0.5) * ch / dh as f64 - 0.5);
        let fy = fy.clamp(0.0, (sh - 1) as f64);
        let y0 = fy.floor() as i32;
        let y1 = (y0 + 1).min(sh - 1);
        let f = fy - y0 as f64;
        let wy = (f * 65536.0).round() as i64;
        if y0 != y0c { src.line(y0, &mut r0); y0c = y0; }
        if y1 != y1c { src.line(y1, &mut r1); y1c = y1; }
        for x in 0..dw {
            let fx = (cx + ((x as f64 + 0.5) * cw / dw as f64 - 0.5)).clamp(0.0, (sw - 1) as f64);
            let x0 = fx.floor() as i32;
            let x1 = (x0 + 1).min(sw - 1);
            let wx = ((fx - x0 as f64) * 65536.0).round() as i64;
            let (p00, p01, p10, p11) = (r0[x0 as usize] as i64, r0[x1 as usize] as i64, r1[x0 as usize] as i64, r1[x1 as usize] as i64);
            let mix = |p: i64, q: i64, r: i64, s: i64| -> u32 {
                let top = p + ((q - p) * wx >> 16);
                let bot = r + ((s - r) * wx >> 16);
                (top + ((bot - top) * wy >> 16)).clamp(0, 255) as u32
            };
            let rr = mix(p00 & 255, p01 & 255, p10 & 255, p11 & 255);
            let gg = mix((p00 >> 8) & 255, (p01 >> 8) & 255, (p10 >> 8) & 255, (p11 >> 8) & 255);
            let bb = mix((p00 >> 16) & 255, (p01 >> 16) & 255, (p10 >> 16) & 255, (p11 >> 16) & 255);
            words[y as usize * dw as usize + x as usize] = rr | gg << 8 | bb << 16 | 0xff00_0000;
        }
    }
    drop(out);
    o.opaque.set(true);
    o
}

fn bytes(b: &Bmp) -> Vec<u32> {
    let mut o = vec![0u32; (b.w.max(0) * b.h.max(0)) as usize];
    if b.w > 0 { for y in 0..b.h { b.line(y, &mut o[(y * b.w) as usize..((y + 1) * b.w) as usize]); } }
    o
}

/// A scaled RGB picture as the three planes of YUV_420_888 (Y, then U, then V).
fn to_yuv(b: &Bmp) -> Rc<Bmp> {
    let (w, h) = (b.w as usize, b.h as usize);
    let (cw, ch) = (w / 2, h / 2);
    let mut yy = vec![0u8; w * h];
    let mut uu = vec![0u8; cw * ch];
    let mut vv = vec![0u8; cw * ch];
    let mut row = vec![0u32; w];
    for y in 0..h {
        b.line(y as i32, &mut row);
        for x in 0..w {
            let p = row[x];
            let (r, g, bl) = ((p & 255) as i32, ((p >> 8) & 255) as i32, ((p >> 16) & 255) as i32);
            yy[y * w + x] = (((66 * r + 129 * g + 25 * bl + 128) >> 8) + 16).clamp(16, 235) as u8;
            if y & 1 == 0 && x & 1 == 0 && x / 2 < cw && y / 2 < ch {
                let i = (y / 2) * cw + x / 2;
                uu[i] = (((-38 * r - 74 * g + 112 * bl + 128) >> 8) + 128).clamp(16, 240) as u8;
                vv[i] = (((112 * r - 94 * g - 18 * bl + 128) >> 8) + 128).clamp(16, 240) as u8;
            }
        }
    }
    let f = crate::video::Shot::made(w, h, [0, 0, w, h], |p, x, y| match p {
        0 => yy[y * w + x],
        1 => uu[y * cw + x],
        2 => vv[y * cw + x],
        _ => 0,
    });
    Rc::new(Bmp::video(f))
}

fn as_jpeg(b: &Bmp, quality: i32) -> Vec<u8> {
    let px = bytes(b);
    let w = b.w as usize;
    crate::gfx::jpeg::encode(w, b.h as usize, quality.clamp(1, 100), &|x, y| px[y * w + x])
}

fn surface(vm: &Vm, r: Ref) -> Option<SurfRc> {
    if r == 0 { return None; }
    let h = vm.get_field(r, "mNativeObject") as i64;
    if h == 0 { return None; }
    Some(unsafe { (*(h as usize as *const SurfRc)).clone() })
}

impl Camera {
    fn describe(&self, _vm: &Vm, s: &SurfRc) -> Option<(i32, i32, i32)> {
        let (w, h, fmt) = { let b = s.borrow(); (b.w, b.h, b.line.as_ref().map(|l| l.format())) };
        let fmt = fmt.unwrap_or(PRIVATE);
        Some((if w > 0 { w } else { self.w }, if h > 0 { h } else { self.h }, fmt))
    }
    fn stream(&mut self, vm: &Vm, surf: SurfRc) -> i32 {
        let Some((w, h, fmt)) = self.describe(vm, &surf) else { return -1 };
        if !matches!(fmt, PRIVATE | YUV420 | JPEG | RGBA | RGB565) { return -1; }
        let st = Stream { surf, w, h, fmt };
        for (i, x) in self.streams.iter_mut().enumerate() { if x.is_none() { *x = Some(st); return i as i32 + 1; } }
        self.streams.push(Some(st));
        self.streams.len() as i32
    }
    fn stream_idx(id: i32) -> Option<usize> { (id > 0).then_some(id as usize - 1) }
    fn unstream(&mut self, id: i32) {
        if let Some(i) = Self::stream_idx(id) { if let Some(s) = self.streams.get_mut(i) { *s = None; } }
    }
    fn job(&mut self, streams: &[i32], quality: i32) -> i32 {
        let v: Vec<usize> = streams.iter().filter_map(|&s| Self::stream_idx(s)).filter(|&i| self.streams.get(i).is_some_and(|x| x.is_some())).collect();
        if v.is_empty() { return -1; }
        let j = Job { streams: v, quality: quality.clamp(1, 100) };
        for (i, x) in self.jobs.iter_mut().enumerate() { if x.is_none() { *x = Some(j); return i as i32 + 1; } }
        self.jobs.push(Some(j));
        self.jobs.len() as i32
    }
    fn unjob(&mut self, id: i32) {
        if let Some(i) = Self::stream_idx(id) { if let Some(j) = self.jobs.get_mut(i) { *j = None; } }
        self.pending.retain(|p| p.job as i32 != id);
        if let Some(r) = &mut self.repeat { r.jobs.retain(|x| *x as i32 != id); r.subseqs.truncate(r.jobs.len()); if r.idx >= r.jobs.len() { r.idx = 0; } if r.jobs.is_empty() { self.repeat = None; } }
    }
    fn produce(&mut self, vm: &mut Vm, now: u64, job: i32, request: i32, subseq: i32) -> bool {
        let Some((streams, quality)) = (if job > 0 { self.jobs.get(job as usize - 1).and_then(|x| x.as_ref()).map(|j| (j.streams.clone(), j.quality)) } else { None }) else { return false };
        let Some(frame) = self.frame(vm, now) else { return false };
        let frame_no = self.produced;
        let ts = now as i64;
        for si in streams {
            let Some(st) = self.streams.get(si).and_then(|x| x.as_ref()) else { continue };
            let (surf, w, h, fmt) = (st.surf.clone(), st.w, st.h, st.fmt);
            match fmt {
                JPEG => {
                    let b = scaled(&frame, w, h);
                    let bytes = as_jpeg(&b, quality);
                    view::queue_jpeg(vm, &surf, Rc::new(bytes), ts);
                }
                YUV420 => {
                    let b = scaled(&frame, w, h);
                    view::queue_at(vm, &surf, to_yuv(&b), ts);
                }
                RGBA => {
                    let b = scaled(&frame, w, h);
                    view::queue_at(vm, &surf, Rc::new(b), ts);
                }
                RGB565 => {
                    let b = scaled(&frame, w, h);
                    let b = graphics::convert(&b, Fmt::Rgb565);
                    view::queue_at(vm, &surf, Rc::new(b), ts);
                }
                _ => {
                    let b = scaled(&frame, w, h);
                    view::queue_at(vm, &surf, Rc::new(b), ts);
                }
            }
        }
        self.produced += 1;
        if self.listener != 0 {
            let l = vm.ext.fw.main_looper;
            let args = vec![request as u32, subseq as u32, frame_no as u32, (frame_no >> 32) as u32, ts as u32, (ts >> 32) as u32];
            // the callback takes a reference of its own: the one here keeps the session alive
            let obj = vm.globals[self.listener as usize];
            let g = vm.global(obj);
            vm.ext.fw.loopers[l as usize].cbs.push_back(Cb::Call(g, "Ltinydroid/CamSession;", "frameDone(IIJJ)V", args));
            os::wake_looper(vm, l);
        }
        true
    }
    fn tick(&mut self, vm: &mut Vm, now: u64) -> u64 {
        if !self.on { return u64::MAX; }
        if let Some(p) = self.pending.pop_front() {
            // a single capture does not wait for the next beat
            if !self.produce(vm, now, p.job as i32, p.request, p.subseq) { self.pending.push_front(p); return 5_000_000; }
            return 0;
        }
        let Some(r) = self.repeat.as_mut() else { return u64::MAX };
        if now < r.at { return r.at - now; }
        let interval = 1_000_000_000u64 / r.fps.clamp(1, 60) as u64;
        if r.jobs.is_empty() { self.repeat = None; return u64::MAX; }
        let job = r.jobs[r.idx.min(r.jobs.len() - 1)];
        let sub = r.subseqs.get(r.idx).copied().unwrap_or(r.idx as i32);
        let request = r.request;
        r.idx = (r.idx + 1) % r.jobs.len();
        r.at = r.at.saturating_add(interval);
        if r.at < now { r.at = now + interval; }
        let next = r.at;
        if !self.produce(vm, now, job as i32, request, sub) { return 5_000_000; }
        next.saturating_sub(now)
    }
}

pub fn tick(vm: &mut Vm, now: u64) -> u64 {
    if !vm.ext.fw.camera.on { return u64::MAX; }
    let mut cam = std::mem::take(&mut vm.ext.fw.camera);
    let d = cam.tick(vm, now);
    vm.ext.fw.camera = cam;
    d
}

pub fn register(n: &mut Nats) {
    meta::register(n);
    n.class("Ltinydroid/Cam;");
    n.n("info", |vm, _| {
        let c = &vm.ext.fw.camera;
        Ok(vm.arr_ints(&[c.on as i32, c.lens, c.w, c.h, c.fps as i32]) as u64)
    });
    n.n("bind", |vm, a| {
        let mut cam = std::mem::take(&mut vm.ext.fw.camera);
        if cam.listener != 0 { vm.drop_global(cam.listener); cam.listener = 0; }
        if a.r(0) != 0 {
            cam.listener = vm.global(a.r(0));
            // the camera of the computer is opened only while somebody has this camera open
            if cam.on && !cam.live_open && matches!(cam.src.as_ref(), Some(Source::Live { .. })) {
                match vm.host.camera_open(cam.live_index) { Ok(_) => cam.live_open = true, Err(e) => vm.log(5, "camera", &e) }
            }
        }
        vm.ext.fw.camera = cam;
        Ok(0)
    });
    n.n("stream", |vm, a| {
        let Some(s) = surface(vm, a.r(0)) else { return Ok((-1i32) as u32 as u64) };
        let mut cam = std::mem::take(&mut vm.ext.fw.camera);
        let id = cam.stream(vm, s);
        vm.ext.fw.camera = cam;
        Ok(id as u32 as u64)
    });
    n.n("unstream", |vm, a| { let mut cam = std::mem::take(&mut vm.ext.fw.camera); cam.unstream(a.i(0)); vm.ext.fw.camera = cam; Ok(0) });
    n.n("job", |vm, a| {
        let streams: Vec<i32> = (0..vm.heap.len(a.r(0)) as u32).map(|i| vm.heap.r32(a.r(0), 8 + i * 4) as i32).collect();
        let mut cam = std::mem::take(&mut vm.ext.fw.camera);
        let id = cam.job(&streams, a.i(1));
        vm.ext.fw.camera = cam;
        Ok(id as u32 as u64)
    });
    n.n("unjob", |vm, a| { let mut cam = std::mem::take(&mut vm.ext.fw.camera); cam.unjob(a.i(0)); vm.ext.fw.camera = cam; Ok(0) });
    n.n("submit", |vm, a| {
        let mut cam = std::mem::take(&mut vm.ext.fw.camera);
        let (job, req, sub) = (a.i(0), a.i(1), a.i(2));
        if job > 0 && cam.jobs.get(job as usize - 1).is_some_and(|x| x.is_some()) { cam.pending.push_back(Pending { job: job as usize, request: req, subseq: sub }); }
        let last = cam.produced + cam.pending.len() as i64 - 1;
        vm.ext.fw.camera = cam;
        Ok(last as u64)
    });
    n.n("repeat", |vm, a| {
        let ids: Vec<i32> = (0..vm.heap.len(a.r(0)) as u32).map(|i| vm.heap.r32(a.r(0), 8 + i * 4) as i32).collect();
        let subs: Vec<i32> = (0..vm.heap.len(a.r(1)) as u32).map(|i| vm.heap.r32(a.r(1), 8 + i * 4) as i32).collect();
        let req = a.i(2);
        let mut cam = std::mem::take(&mut vm.ext.fw.camera);
        let jobs: Vec<usize> = ids.into_iter().filter_map(|j| (j > 0 && cam.jobs.get(j as usize - 1).is_some_and(|x| x.is_some())).then_some(j as usize)).collect();
        cam.repeat = if jobs.is_empty() { None } else { Some(Repeat { jobs, subseqs: subs, request: req, idx: 0, fps: a.i(3).clamp(1, 60) as u32, at: vm.host.now() }) };
        vm.ext.fw.camera = cam;
        Ok(0)
    });
    n.n("cancel", |vm, _| {
        let mut cam = std::mem::take(&mut vm.ext.fw.camera);
        let had = cam.repeat.take().is_some();
        let last = if had { cam.produced - 1 } else { -1 };
        vm.ext.fw.camera = cam;
        Ok(last as u64)
    });
    n.n("pending", |vm, _| { let c = &vm.ext.fw.camera; Ok(c.pending.len() as u64) });
    n.n("drain", |vm, _| {
        let mut cam = std::mem::take(&mut vm.ext.fw.camera);
        let now = vm.host.now();
        let mut n = 0;
        while let Some(p) = cam.pending.pop_front() {
            if !cam.produce(vm, now, p.job as i32, p.request, p.subseq) { cam.pending.push_front(p); break; }
            n += 1;
            if n > 1000 { break; }
        }
        let last = cam.produced - 1;
        vm.ext.fw.camera = cam;
        Ok(last as u64)
    });
    n.n("flush", |vm, _| {
        let mut cam = std::mem::take(&mut vm.ext.fw.camera);
        cam.pending.clear();
        cam.repeat = None;
        let last = cam.produced - 1;
        vm.ext.fw.camera = cam;
        Ok(last as u64)
    });
    n.n("reset", |vm, _| {
        let mut cam = std::mem::take(&mut vm.ext.fw.camera);
        cam.pending.clear();
        cam.repeat = None;
        cam.jobs.clear();
        cam.streams.clear();
        if cam.listener != 0 { vm.drop_global(cam.listener); cam.listener = 0; }
        cam.stop_live(vm);
        vm.ext.fw.camera = cam;
        Ok(0)
    });
    n.n("close", |vm, _| {
        let mut cam = std::mem::take(&mut vm.ext.fw.camera);
        cam.finish(vm);
        vm.ext.fw.camera = cam;
        Ok(0)
    });
}
