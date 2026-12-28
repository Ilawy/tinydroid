//! A virtual location, like the virtual camera: fixed coordinates, a GPX track that loops, or a
//! GPS receiver of the computer (through `Host`). Android's LocationManager talks to `tinydroid.Loc`,
//! which asks this engine what the fix is and hands it to the listeners of the app.
use crate::fw::os::Cb;
use crate::vm::*;

#[derive(Clone, Copy, Default)]
pub struct Fix {
    pub lat: f64,
    pub lon: f64,
    pub alt: f64,
    pub has_alt: bool,
    pub acc: f32,
    pub speed: f32,
    pub bearing: f32,
    pub time_ms: i64,
}

pub enum Input {
    Fixed(Fix),
    Gpx(Vec<u8>),
    Host,
}
pub struct Setup {
    pub input: Input,
}

#[derive(Clone, Copy)]
struct Pt { lat: f64, lon: f64, alt: Option<f64>, ms: i64 }

enum Source {
    Fixed(Fix),
    Gpx { pts: Vec<Pt>, span: i64, start: i64 },
    Host { last: Option<Fix> },
}

pub struct Location {
    pub on: bool,
    src: Option<Source>,
    last: Option<Fix>,
    /// the Loc service to tell that there is a new fix, as a global reference
    listener: u32,
    host_open: bool,
    /// shortest interval that any listener asked for, in milliseconds
    min_ms: u64,
    /// when the next fix is due
    at: u64,
}
impl Default for Location {
    fn default() -> Location { Location { on: false, src: None, last: None, listener: 0, host_open: false, min_ms: 1000, at: 0 } }
}

/// Put the location the host offers into the device, or none.
pub fn init(vm: &mut Vm) {
    let Some(setup) = vm.host.location_input() else { return };
    let mut loc_open = false;
    let src = match setup.input {
        Input::Fixed(f) => Some(Source::Fixed(f)),
        Input::Gpx(d) => gpx(&d).map(|(pts, span)| Source::Gpx { pts, span, start: vm.host.wall_ms() }),
        Input::Host => match vm.host.location_open() { Ok(()) => { loc_open = true; Some(Source::Host { last: None }) }, Err(e) => { vm.log(5, "location", &e); None } },
    };
    let Some(src) = src else { return };
    let mut loc = Location { on: true, src: Some(src), host_open: loc_open, ..Default::default() };
    if let Some(f) = loc.current(vm) { loc.last = Some(f); }
    vm.log(4, "location", "virtual location is on");
    vm.ext.fw.loc = loc;
}

impl Location {
    fn current(&mut self, vm: &mut Vm) -> Option<Fix> {
        let wall = vm.host.wall_ms();
        match self.src.as_mut()? {
            Source::Fixed(f) => { let mut f = *f; if f.time_ms == 0 { f.time_ms = wall; } Some(f) }
            Source::Gpx { pts, span, start } => {
                if pts.is_empty() || *span <= 0 { return None; }
                let at = ((wall - *start).rem_euclid(*span)) as f64;
                // find the segment that holds `at`
                let mut i = 0;
                while i + 1 < pts.len() && pts[i + 1].ms <= at as i64 { i += 1; }
                let a = pts[i];
                let b = pts.get(i + 1).copied().unwrap_or(a);
                let dt = (b.ms - a.ms).max(1) as f64;
                let t = ((at - a.ms as f64) / dt).clamp(0.0, 1.0);
                let lerp = |x: f64, y: f64| x + (y - x) * t;
                Some(Fix { lat: lerp(a.lat, b.lat), lon: lerp(a.lon, b.lon), alt: lerp(a.alt.unwrap_or(0.), b.alt.unwrap_or(0.)), has_alt: a.alt.is_some() || b.alt.is_some(), acc: 10.0, speed: 0.0, bearing: 0.0, time_ms: wall })
            }
            Source::Host { last } => {
                if let Some(f) = vm.host.location_latest() { *last = Some(f); }
                *last
            }
        }
    }
    fn stop(&mut self, vm: &mut Vm) {
        if self.listener != 0 { vm.drop_global(self.listener); self.listener = 0; }
        if self.host_open { vm.host.location_close(); self.host_open = false; }
    }
    fn tick(&mut self, vm: &mut Vm, now: u64) -> u64 {
        if !self.on || self.listener == 0 || self.min_ms == 0 { return u64::MAX; }
        if now < self.at { return self.at - now; }
        let interval = self.min_ms.max(100).min(60_000) * 1_000_000;
        self.at = now.saturating_add(interval);
        let next = self.at;
        let Some(f) = self.current(vm) else { return 5_000_000 };
        self.last = Some(f);
        let obj = vm.globals[self.listener as usize];
        let g = vm.global(obj);
        let l = vm.ext.fw.main_looper;
        let args = vec![
            f.lat.to_bits() as u32, (f.lat.to_bits() >> 32) as u32,
            f.lon.to_bits() as u32, (f.lon.to_bits() >> 32) as u32,
            f.alt.to_bits() as u32, (f.alt.to_bits() >> 32) as u32,
            f.acc.to_bits(), f.speed.to_bits(), f.bearing.to_bits(),
            now as u32, (now >> 32) as u32,
        ];
        vm.ext.fw.loopers[l as usize].cbs.push_back(Cb::Call(g, "Ltinydroid/Loc;", "fix(DDDFFFJ)V", args));
        crate::fw::os::wake_looper(vm, l);
        next.saturating_sub(now)
    }
}

pub fn tick(vm: &mut Vm, now: u64) -> u64 {
    if !vm.ext.fw.loc.on { return u64::MAX; }
    let mut loc = std::mem::take(&mut vm.ext.fw.loc);
    let d = loc.tick(vm, now);
    vm.ext.fw.loc = loc;
    d
}

/// A GPX track: trkpt with lat/lon, optional ele and time, in order.
fn gpx(d: &[u8]) -> Option<(Vec<Pt>, i64)> {
    let s = String::from_utf8_lossy(d);
    let mut pts = vec![];
    for chunk in s.split("<trkpt").skip(1) {
        let head = chunk.split_once('>')?.0;
        let (Some(lat), Some(lon)) = (attr(head, "lat"), attr(head, "lon")) else { continue };
        let body = chunk.split_once("</trkpt>").map_or(chunk, |x| x.0);
        pts.push(Pt { lat, lon, alt: tag(body, "ele").and_then(|x| x.parse().ok()), ms: tag(body, "time").and_then(|x| iso_ms(&x)).unwrap_or(0) });
    }
    if pts.is_empty() { return None; }
    if pts[0].ms == 0 {
        for (i, p) in pts.iter_mut().enumerate() { p.ms = i as i64 * 1000; }
    } else {
        // times in a GPX file can be hours in the past; play the track from now at its own pace
        let first = pts[0].ms;
        for p in &mut pts { p.ms = p.ms.saturating_sub(first); }
        if pts.last().unwrap().ms <= 0 { for (i, p) in pts.iter_mut().enumerate() { p.ms = i as i64 * 1000; } }
    }
    let span = pts.last().unwrap().ms.max(1000) + 1000;
    Some((pts, span))
}
fn attr(s: &str, name: &str) -> Option<f64> {
    let at = s.find(&format!("{name}=\""))? + name.len() + 2;
    s[at..].split_once('"')?.0.trim().parse().ok()
}
fn tag(s: &str, name: &str) -> Option<String> {
    let open = format!("<{name}");
    let at = s.find(&open)?;
    let body = s[at..].split_once('>')?.1;
    Some(body.split_once("</")?.0.trim().to_string())
}
/// YYYY-MM-DDTHH:MM:SS(.sss)?(Z|+HH:MM) -> milliseconds since 1970
fn iso_ms(s: &str) -> Option<i64> {
    let d = s.as_bytes();
    if d.len() < 19 { return None; }
    let num = |a: usize, b: usize| -> Option<i64> { std::str::from_utf8(&d[a..b]).ok()?.parse().ok() };
    let (y, m, day, h, mi, sec) = (num(0, 4)?, num(5, 7)?, num(8, 10)?, num(11, 13)?, num(14, 16)?, num(17, 19)?);
    let days = (y - 1970) * 365 + leaps(y) + days_before(m) + day - 1;
    let mut ms = ((days * 24 + h) * 60 + mi) * 60 + sec;
    if d.len() > 20 && d[19] == b'.' {
        let e = (20..d.len().min(23)).take_while(|&i| d[i].is_ascii_digit()).count();
        let f = std::str::from_utf8(&d[20..20 + e]).ok()?.parse::<i64>().ok()?;
        ms = ms * 1000 + f * match e { 1 => 100, 2 => 10, _ => 1 };
    } else { ms *= 1000; }
    // offsets are not corrected: relative times within one track are what matters
    Some(ms)
}
fn leaps(y: i64) -> i64 {
    let n = y - 1;
    n / 4 - n / 100 + n / 400
}
fn days_before(m: i64) -> i64 {
    [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334][(m - 1).clamp(0, 11) as usize]
}

pub fn register(n: &mut Nats) {
    n.class("Ltinydroid/Loc;");
    n.n("info", |vm, _| Ok(vm.arr_ints(&[vm.ext.fw.loc.on as i32]) as u64));
    n.n("bind", |vm, a| {
        let mut loc = std::mem::take(&mut vm.ext.fw.loc);
        if loc.listener != 0 { vm.drop_global(loc.listener); loc.listener = 0; }
        if a.r(0) != 0 {
            loc.listener = vm.global(a.r(0));
            loc.at = 0;
            if loc.on && !loc.host_open && matches!(loc.src.as_ref(), Some(Source::Host { .. })) {
                match vm.host.location_open() { Ok(()) => loc.host_open = true, Err(e) => vm.log(5, "location", &e) }
            }
        }
        vm.ext.fw.loc = loc;
        Ok(0)
    });
    n.n("want", |vm, a| {
        let mut loc = std::mem::take(&mut vm.ext.fw.loc);
        let ms = a.j(0).max(0) as u64;
        if loc.min_ms != ms { loc.min_ms = ms; loc.at = 0; }
        vm.ext.fw.loc = loc;
        Ok(0)
    });
    n.n("now", |vm, _| {
        let mut loc = std::mem::take(&mut vm.ext.fw.loc);
        let f = loc.current(vm);
        if f.is_some() { loc.last = f; }
        vm.ext.fw.loc = loc;
        let Some(f) = f else { return Ok(0) };
        let t = vm.host.wall_ms();
        Ok(vm.arr_longs(&[f.lat.to_bits() as i64, f.lon.to_bits() as i64, f.alt.to_bits() as i64, (f.has_alt as i64), f.acc.to_bits() as i64, f.speed.to_bits() as i64, f.bearing.to_bits() as i64, t]) as u64)
    });
    n.n("close", |vm, _| {
        let mut loc = std::mem::take(&mut vm.ext.fw.loc);
        loc.stop(vm);
        vm.ext.fw.loc = loc;
        Ok(0)
    });
}
