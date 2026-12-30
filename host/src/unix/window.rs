//! A window on Linux through X11, loaded from libX11.so.6: no GUI crate, no headers, no new dependency.
//! The device picture is scaled to fit the display with XPutImage, and mouse coordinates are scaled back.
use std::ffi::{c_char, c_int, c_long, c_uint, c_ulong, c_void};
use std::sync::OnceLock;
use tinydroid_core::gfx::geom::IRect;
use tinydroid_core::machine::Machine;

type FnOpen = unsafe extern "C" fn(*const c_char) -> *mut c_void;
type FnClose = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnScreen = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnDim = unsafe extern "C" fn(*mut c_void, c_int) -> c_int;
type FnRoot = unsafe extern "C" fn(*mut c_void, c_int) -> c_ulong;
type FnCreateWindow = unsafe extern "C" fn(*mut c_void, c_ulong, c_int, c_int, c_uint, c_uint, c_uint, c_ulong, c_ulong) -> c_ulong;
type FnName = unsafe extern "C" fn(*mut c_void, c_ulong, *const c_char) -> c_int;
type FnSelect = unsafe extern "C" fn(*mut c_void, c_ulong, c_long) -> c_int;
type FnWin = unsafe extern "C" fn(*mut c_void, c_ulong) -> c_int;
type FnOne = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnResize = unsafe extern "C" fn(*mut c_void, c_ulong, c_uint, c_uint) -> c_int;
type FnGC = unsafe extern "C" fn(*mut c_void, c_ulong, c_ulong, *mut c_void) -> c_ulong;
type FnFreeGC = unsafe extern "C" fn(*mut c_void, c_ulong) -> c_int;
type FnVisual = unsafe extern "C" fn(*mut c_void, c_int) -> *mut c_void;
type FnInfo = unsafe extern "C" fn(*mut c_void, c_long, *mut XVisualInfo, *mut c_int) -> *mut XVisualInfo;
type FnFree = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnImage = unsafe extern "C" fn(*mut c_void, *mut c_void, c_uint, c_int, c_int, *mut c_char, c_uint, c_uint, c_int, c_int) -> *mut c_void;
type FnPut = unsafe extern "C" fn(*mut c_void, c_ulong, c_ulong, *mut c_void, c_int, c_int, c_int, c_int, c_uint, c_uint) -> c_int;
type FnPending = unsafe extern "C" fn(*mut c_void) -> c_int;
type FnNext = unsafe extern "C" fn(*mut c_void, *mut u64) -> c_int;
type FnAtom = unsafe extern "C" fn(*mut c_void, *const c_char, c_int) -> c_ulong;
type FnProtocols = unsafe extern "C" fn(*mut c_void, c_ulong, *mut c_ulong, c_int) -> c_int;
type FnLookup = unsafe extern "C" fn(*mut u64, *mut c_char, c_int, *mut c_ulong, *mut c_void) -> c_int;
type FnClass = unsafe extern "C" fn(*mut c_void, c_ulong, *mut ClassHint) -> c_int;
#[repr(C)] struct ClassHint { name: *mut c_char, class: *mut c_char }

#[repr(C)] struct VisualInfo { visual: *mut c_void, id: c_ulong, screen: c_int, depth: c_int, class: c_int, red: c_ulong, green: c_ulong, blue: c_ulong, bits: c_int, colors: c_int }
type XVisualInfo = VisualInfo;
#[repr(C)] struct KeyEvent { ty: c_int, serial: c_ulong, send: c_int, display: *mut c_void, window: c_ulong, root: c_ulong, sub: c_ulong, time: c_ulong, x: c_int, y: c_int, rx: c_int, ry: c_int, state: c_uint, code: c_uint, same: c_int }
#[repr(C)] struct ButtonEvent { ty: c_int, serial: c_ulong, send: c_int, display: *mut c_void, window: c_ulong, root: c_ulong, sub: c_ulong, time: c_ulong, x: c_int, y: c_int, rx: c_int, ry: c_int, state: c_uint, button: c_uint, same: c_int }
#[repr(C)] struct MotionEvent { ty: c_int, serial: c_ulong, send: c_int, display: *mut c_void, window: c_ulong, root: c_ulong, sub: c_ulong, time: c_ulong, x: c_int, y: c_int, rx: c_int, ry: c_int, state: c_uint, hint: c_char, same: c_int }
#[repr(C)] struct ConfigureEvent { ty: c_int, serial: c_ulong, send: c_int, display: *mut c_void, event: c_ulong, window: c_ulong, x: c_int, y: c_int, width: c_int, height: c_int, border: c_uint, above: c_ulong, over: c_int }
#[repr(C)] struct ClientMessage { ty: c_int, serial: c_ulong, send: c_int, display: *mut c_void, window: c_ulong, kind: c_ulong, format: c_int, data: [c_long; 5] }

struct X {
    open: FnOpen, close: FnClose, screen: FnScreen, width: FnDim, height: FnDim, root: FnRoot,
    create: FnCreateWindow, name: FnName, select: FnSelect, map: FnWin, flush: FnOne,
    connection: FnOne, resize: FnResize, destroy: FnWin, gc: FnGC, free_gc: FnFreeGC,
    visual: FnVisual, info: FnInfo, free: FnFree, image: FnImage, destroy_image: FnOne,
    put: FnPut, pending: FnPending, next: FnNext, atom: FnAtom, protocols: FnProtocols, lookup: FnLookup, class: FnClass,
}
fn lib() -> Option<&'static X> {
    static X11: OnceLock<Option<X>> = OnceLock::new();
    X11.get_or_init(|| unsafe {
        let h = libc::dlopen(c"libX11.so.6".as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
        if h.is_null() { return None; }
        macro_rules! f { ($n:literal) => { std::mem::transmute(libc::dlsym(h, $n.as_ptr())) } }
        Some(X {
            open: f!(c"XOpenDisplay"), close: f!(c"XCloseDisplay"), screen: f!(c"XDefaultScreen"),
            width: f!(c"XDisplayWidth"), height: f!(c"XDisplayHeight"), root: f!(c"XRootWindow"),
            create: f!(c"XCreateSimpleWindow"), name: f!(c"XStoreName"), select: f!(c"XSelectInput"),
            map: f!(c"XMapWindow"), flush: f!(c"XFlush"), connection: f!(c"XConnectionNumber"),
            resize: f!(c"XResizeWindow"), destroy: f!(c"XDestroyWindow"), gc: f!(c"XCreateGC"),
            free_gc: f!(c"XFreeGC"), visual: f!(c"XDefaultVisual"), info: f!(c"XGetVisualInfo"),
            free: f!(c"XFree"), image: f!(c"XCreateImage"), destroy_image: f!(c"XDestroyImage"),
            put: f!(c"XPutImage"), pending: f!(c"XPending"), next: f!(c"XNextEvent"),
            atom: f!(c"XInternAtom"), protocols: f!(c"XSetWMProtocols"), lookup: f!(c"XLookupString"),
            class: f!(c"XSetClassHint"),
        })
    }).as_ref()
}

/// What the window asks of the loop around it
pub enum Ask { Close, Full(bool) }
pub struct Win {
    x: &'static X, dpy: *mut c_void, win: c_ulong, gc: c_ulong, image: *mut c_void,
    fb: *mut u32, dev: Vec<u32>, dw: i32, dh: i32, w: i32, h: i32, scale: f32, ox: usize, oy: usize,
    shift: (u32, u32, u32), bits: (u32, u32, u32), depth: c_uint, visual: *mut c_void, delete: c_ulong,
    down: bool, typing: bool, rgb565: bool, held: Vec<(c_uint, i32)>, asks: Vec<Ask>,
}
#[allow(static_mut_refs)]
static mut WIN: Option<Win> = None;
#[allow(static_mut_refs)]
pub fn s() -> &'static mut Win { unsafe { WIN.as_mut().expect("the window is open") } }

const KEY_PRESS: c_int = 2; const KEY_RELEASE: c_int = 3;
const BUTTON_PRESS: c_int = 4; const BUTTON_RELEASE: c_int = 5; const MOTION: c_int = 6;
const EXPOSE: c_int = 12; const CONFIGURE: c_int = 22; const CLIENT: c_int = 33;
const MASK: c_long = 1 | 2 | 4 | 8 | 64 | 32768 | 131072;
const BAR: i32 = 48; // capacitive navigation bar under the screen

/// A comfortable phone size that fits the monitor; TINYDROID_WINDOW_SCALE multiplies it
fn fit(x: &X, dpy: *mut c_void, scr: c_int, dw: i32, dh: i32) -> (i32, i32) {
    let extra = std::env::var("TINYDROID_WINDOW_SCALE").ok().and_then(|v| v.parse::<f32>().ok()).unwrap_or(1.).clamp(0.25, 3.);
    let (sw, sh) = unsafe { ((x.width)(dpy, scr) as f32, (x.height)(dpy, scr) as f32) };
    let (mw, mh) = ((sw - 80.).max(200.), (sh - 100.).max(200.));
    let mut h = (dh as f32 * extra).min(mh).min(900. * extra);
    let mut w = h * dw as f32 / dh as f32;
    if w > mw { w = mw; h = w * dh as f32 / dw as f32; }
    (w.round().max(100.) as i32, h.round().max(100.) as i32)
}

impl Win {
    pub fn open(dw: i32, dh: i32, rgb565: bool) -> Result<(), String> {
        let x = lib().ok_or("libX11.so.6 is not here")?;
        unsafe {
            let dpy = (x.open)(std::ptr::null());
            if dpy.is_null() { return Err("no X11 display (DISPLAY is not set or unreachable)".into()); }
            let scr = (x.screen)(dpy);
            let root = (x.root)(dpy, scr);
            let visual = (x.visual)(dpy, scr);
            let mut n = 0;
            let mut want = VisualInfo { visual, id: 0, screen: scr, depth: 0, class: 0, red: 0, green: 0, blue: 0, bits: 0, colors: 0 };
            let info = (x.info)(dpy, 2 /* VisualScreenMask */, &mut want, &mut n);
            if info.is_null() || n < 1 { (x.close)(dpy); return Err("no X11 visual".into()); }
            let (red, green, blue, depth) = ((*info).red, (*info).green, (*info).blue, (*info).depth);
            (x.free)(info.cast());
            let shift = |m: c_ulong| if m == 0 { 0 } else { m.trailing_zeros() };
            let bits = |m: c_ulong| m.count_ones().max(1);
            let (w, h) = fit(x, dpy, scr, dw, dh);
            let win = (x.create)(dpy, root, 0, 0, w as c_uint, (h + BAR) as c_uint, 0, 0, 0);
            if win == 0 { (x.close)(dpy); return Err("could not create an X11 window".into()); }
            (x.name)(dpy, win, c"Tinydroid".as_ptr());
            let mut hint = ClassHint { name: c"tinydroid".as_ptr() as *mut _, class: c"tinydroid".as_ptr() as *mut _ };
            (x.class)(dpy, win, &mut hint);
            (x.select)(dpy, win, MASK);
            let delete = (x.atom)(dpy, c"WM_DELETE_WINDOW".as_ptr(), 0);
            (x.protocols)(dpy, win, &mut [delete] as *mut _, 1);
            let gc = (x.gc)(dpy, win, 0, std::ptr::null_mut());
            (x.map)(dpy, win);
            let mut v = Win { x, dpy, win, gc, image: std::ptr::null_mut(), fb: std::ptr::null_mut(), dev: vec![],
                dw: 0, dh: 0, w: 0, h: 0, scale: 1., ox: 0, oy: 0,
                shift: (shift(red), shift(green), shift(blue)), bits: (bits(red), bits(green), bits(blue)),
                depth: depth as c_uint, visual, delete, down: false, typing: false, rgb565, held: vec![], asks: vec![] };
            v.buf(dw, dh, w, h);
            (x.flush)(dpy);
            WIN = Some(v);
            Ok(())
        }
    }
    /// (Re)allocate the device picture and the window's ZPixmap
    fn buf(&mut self, dw: i32, dh: i32, w: i32, h: i32) {
        unsafe {
            if !self.image.is_null() { (self.x.destroy_image)(self.image); self.image = std::ptr::null_mut(); self.fb = std::ptr::null_mut(); }
            self.dw = dw; self.dh = dh; self.w = w; self.h = h;
            self.scale = (w as f32 / dw as f32).min(h as f32 / dh as f32);
            let pw = (dw as f32 * self.scale).round() as usize;
            let ph = (dh as f32 * self.scale).round() as usize;
            self.ox = (w as usize).saturating_sub(pw) / 2;
            self.oy = (h as usize).saturating_sub(ph) / 2;
            self.dev.clear(); self.dev.resize(dw as usize * dh as usize, 0);
            let total = h + BAR;
            let n = (w as usize) * (total as usize) * 4;
            let fb = libc::malloc(n) as *mut u32;
            if fb.is_null() { return; }
            std::ptr::write_bytes(fb as *mut u8, 0, n);
            self.fb = fb;
            // XDestroyImage frees the data it was given, so the malloc belongs to it now
            self.image = (self.x.image)(self.dpy, self.visual, self.depth, 2 /* ZPixmap */, 0, fb as *mut c_char, w as c_uint, total as c_uint, 32, w * 4);
            if self.image.is_null() { libc::free(fb.cast()); self.fb = std::ptr::null_mut(); }
        }
    }
    pub fn turned(&mut self, dw: i32, dh: i32) {
        let (w, h) = unsafe { fit(self.x, self.dpy, (self.x.screen)(self.dpy), dw, dh) };
        unsafe { (self.x.resize)(self.dpy, self.win, w as c_uint, (h + BAR) as c_uint); (self.x.flush)(self.dpy); }
        self.buf(dw, dh, w, h);
    }
    /// Pixels from one band, 4 bytes each: red, green, blue, opacity (or RGB565)
    pub fn show(&mut self, all: &IRect, part: &IRect, px: &[u8], stride: usize, more: bool) {
        let dw = self.dw as usize;
        let rgb565 = self.rgb565;
        let (rs, gs, bs) = self.shift;
        let (rb, gb, bb) = self.bits;
        let mask = |v: u32, b: u32| if b < 8 { v >> (8 - b) } else { v };
        let convert = |v: u32| -> u32 {
            let (r, g, b) = if rgb565 { (((v >> 11) & 31) * 255 / 31, ((v >> 5) & 63) * 255 / 63, (v & 31) * 255 / 31) } else { (v & 255, (v >> 8) & 255, (v >> 16) & 255) };
            (mask(r, rb) << rs) | (mask(g, gb) << gs) | (mask(b, bb) << bs)
        };
        for (row, y) in (part.t..part.b).enumerate() {
            let line = &px[row * stride..];
            let dst = &mut self.dev[y as usize * dw..];
            let off = part.l as usize;
            if rgb565 {
                for (x, q) in (off..part.r as usize).enumerate() {
                    let i = x * 2;
                    if i + 1 < line.len() { dst[q] = convert(line[i] as u32 | (line[i + 1] as u32) << 8); }
                }
            } else {
                for (x, q) in (off..part.r as usize).enumerate() {
                    let i = x * 4;
                    if i + 3 < line.len() { dst[q] = convert(u32::from_le_bytes([line[i], line[i + 1], line[i + 2], line[i + 3]])); }
                }
            }
        }
        if part.b == all.b && !more { self.paint(); }
    }
    /// Downscale the device picture to the window (area average) and put it on the screen
    fn paint(&mut self) {
        if self.fb.is_null() || self.image.is_null() { return; }
        let (dw, dh, w, h) = (self.dw as usize, self.dh as usize, self.w as usize, self.h as usize);
        let fb = unsafe { std::slice::from_raw_parts_mut(self.fb, w * (h + BAR as usize)) };
        let pw = ((dw as f32 * self.scale).round() as usize).min(w);
        let ph = ((dh as f32 * self.scale).round() as usize).min(h);
        let (ox, oy) = (self.ox, self.oy);
        fb.fill(0);
        if (pw, ph) == (dw, dh) && ox == 0 && oy == 0 { fb.copy_from_slice(&self.dev); }
        else {
            let (rs, gs, bs) = self.shift;
            let rm = ((1u32 << self.bits.0) - 1) << rs;
            let gm = ((1u32 << self.bits.1) - 1) << gs;
            let bm = ((1u32 << self.bits.2) - 1) << bs;
            for y in 0..ph {
                let y0 = y * dh / ph;
                let y1 = ((y + 1) * dh / ph).max(y0 + 1).min(dh);
                for x in 0..pw {
                    let x0 = x * dw / pw;
                    let x1 = ((x + 1) * dw / pw).max(x0 + 1).min(dw);
                    let (mut r, mut g, mut b) = (0u32, 0u32, 0u32);
                    for sy in y0..y1 { for sx in x0..x1 {
                        let v = self.dev[sy * dw + sx];
                        r += (v & rm) >> rs; g += (v & gm) >> gs; b += (v & bm) >> bs;
                    } }
                    let n = ((x1 - x0) * (y1 - y0)) as u32;
                    fb[(y + oy) * w + x + ox] = ((r / n) << rs) | ((g / n) << gs) | ((b / n) << bs);
                }
            }
        }
        self.draw_bar(fb);
        unsafe { (self.x.put)(self.dpy, self.win, self.gc, self.image, 0, 0, 0, 0, self.w as c_uint, (self.h + BAR) as c_uint); (self.x.flush)(self.dpy); }
    }
    fn color(&self, r: u32, g: u32, b: u32) -> u32 {
        let mask = |v: u32, bits: u32| if bits < 8 { v >> (8 - bits) } else { v };
        (mask(r, self.bits.0) << self.shift.0) | (mask(g, self.bits.1) << self.shift.1) | (mask(b, self.bits.2) << self.shift.2)
    }
    fn dot(&self, fb: &mut [u32], w: usize, x: i32, y: i32, c: u32) {
        if x >= 0 && y >= 0 && (x as usize) < w && y < self.h + BAR { fb[y as usize * w + x as usize] = c; }
    }
    /// Back chevron, Home circle and Keyboard toggle along the bottom of the window
    fn draw_bar(&self, fb: &mut [u32]) {
        let (w, h) = (self.w as usize, self.h as usize);
        let bg = self.color(0x12, 0x17, 0x22);
        let sep = self.color(0x2a, 0x33, 0x44);
        let fg = self.color(0xc8, 0xd2, 0xe8);
        let hi = self.color(0x6e, 0xa8, 0xff);
        for y in h..h + BAR as usize {
            let row = &mut fb[y * w..(y + 1) * w];
            row.fill(if y == h { sep } else { bg });
        }
        let cy = (h + BAR as usize / 2) as i32;
        let bx = (w / 6) as i32;
        for d in -8i32..=8 { for t in 0..2 { self.dot(fb, w, bx - 4 + d.abs() + t, cy + d, fg); } }
        let hx = (w / 2) as i32;
        for dy in -9i32..=9 { for dx in -9i32..=9 {
            let r2 = dx * dx + dy * dy;
            if (36..=81).contains(&r2) { self.dot(fb, w, hx + dx, cy + dy, fg); }
        }}
        let kx = ((5 * w) / 6) as i32;
        let key = if self.typing { hi } else { fg };
        for dy in -6i32..=6 { for dx in -11i32..=11 {
            if dx.abs() >= 10 || dy.abs() >= 5 { self.dot(fb, w, kx + dx, cy + dy, key); }
        }}
        for dx in [-6, -2, 2, 6] { self.dot(fb, w, kx + dx, cy + 1, key); }
    }
    pub fn ready(&self) -> bool { true }
    pub fn fd(&self) -> i32 { unsafe { (self.x.connection)(self.dpy) } }
    /// Convert all pending X11 events into Android input; returns what the outer loop must do
    pub fn pump(&mut self, m: &mut Machine) -> Vec<Ask> {
        let x = self.x;
        let mut ev = [0u64; 24]; // XEvent is long[24] on 64-bit
        unsafe {
            while (x.pending)(self.dpy) > 0 {
                if (x.next)(self.dpy, ev.as_mut_ptr()) != 0 { break; }
                let ty = *(ev.as_ptr() as *const c_int);
                match ty {
                    KEY_PRESS | KEY_RELEASE => {
                        let k = &*(ev.as_ptr() as *const KeyEvent);
                        let mut keysym: c_ulong = 0;
                        (x.lookup)(ev.as_mut_ptr(), std::ptr::null_mut(), 0, &mut keysym, std::ptr::null_mut());
                        let down = ty == KEY_PRESS;
                        let meta = ((k.state & 3) != 0) as i32;
                        if keysym == 0xffc8 && down { self.asks.push(Ask::Full(true)); continue; } // F11
                        if down && (0x20..=0xff).contains(&keysym) && self.typing {
                            if let Some(c) = char::from_u32(keysym as u32) { m.text(&c.to_string()); }
                            continue;
                        }
                        let code = android(keysym, self.typing);
                        if code == 0 { continue; }
                        if down {
                            if self.held.iter().any(|h| h.0 == k.code) { continue; }
                            self.held.push((k.code, code));
                            m.key(0, code, meta);
                        } else {
                            let code = self.held.iter().position(|h| h.0 == k.code).map_or(code, |i| self.held.remove(i).1);
                            m.key(1, code, meta);
                        }
                    }
                    BUTTON_PRESS | BUTTON_RELEASE => {
                        let b = &*(ev.as_ptr() as *const ButtonEvent);
                        let down = ty == BUTTON_PRESS;
                        if b.y >= self.h {
                            if down && b.button == 1 {
                                match (b.x * 3 / self.w.max(1)).clamp(0, 2) {
                                    0 => { m.key(0, 4, 0); m.key(1, 4, 0); } // Back
                                    1 => { m.key(0, 3, 0); m.key(1, 3, 0); } // Home
                                    _ => { self.typing = !self.typing; self.paint(); } // Keyboard (text mode)
                                }
                            }
                            continue;
                        }
                        let (px, py) = ((b.x as f32 - self.ox as f32) / self.scale, (b.y as f32 - self.oy as f32) / self.scale);
                        let far = self.dw.min(self.dh) as f32 * 0.2;
                        match b.button {
                            1 => { self.down = down; m.touch(if down { 0 } else { 1 }, px, py); }
                            4 => m.wheel(px, py, 0., -far, true),
                            5 => m.wheel(px, py, 0., far, true),
                            6 => m.wheel(px, py, -far, 0., true),
                            7 => m.wheel(px, py, far, 0., true),
                            _ => {}
                        }
                    }
                    MOTION => {
                        let e = &*(ev.as_ptr() as *const MotionEvent);
                        if self.down { m.touch(2, (e.x as f32 - self.ox as f32) / self.scale, (e.y as f32 - self.oy as f32) / self.scale); }
                    }
                    EXPOSE => { self.paint(); m.expose(IRect::new(0, 0, i32::MAX >> 1, i32::MAX >> 1)); }
                    CONFIGURE => {
                        let e = &*(ev.as_ptr() as *const ConfigureEvent);
                        let eh = e.height - BAR;
                        if e.width > 0 && eh > 100 && (e.width, eh) != (self.w, self.h) {
                            self.buf(self.dw, self.dh, e.width, eh);
                            self.paint();
                            m.expose(IRect::new(0, 0, i32::MAX >> 1, i32::MAX >> 1));
                        }
                    }
                    CLIENT => {
                        let c = &*(ev.as_ptr() as *const ClientMessage);
                        if c.data[0] as c_ulong == self.delete { self.asks.push(Ask::Close); }
                    }
                    _ => {}
                }
            }
        }
        std::mem::take(&mut self.asks)
    }
    pub fn typing(&mut self, on: bool) { if self.typing != on { self.typing = on; self.paint(); } }
    pub fn close(&mut self) {
        unsafe {
            if !self.image.is_null() { (self.x.destroy_image)(self.image); }
            (self.x.free_gc)(self.dpy, self.gc);
            (self.x.destroy)(self.dpy, self.win);
            (self.x.close)(self.dpy);
        }
        self.image = std::ptr::null_mut(); self.fb = std::ptr::null_mut();
    }
}
/// X11 keysym to Android keycode, the same map as the Windows window and the serve page
fn android(k: c_ulong, typing: bool) -> i32 {
    let special = match k {
        0xff08 => 67, 0xff09 => 61, 0xff0d => 66, 0xff1b => 4, 0xff55 => 92, 0xff56 => 93,
        0xff57 => 123, 0xff50 => 122, 0xff51 => 21, 0xff52 => 19, 0xff53 => 22, 0xff54 => 20,
        0xffff => 112, 0xff67 => 82, 0xffe1 => 59, 0xffe2 => 60, 0xffe3 => 113, 0xffe4 => 114,
        0xffbe..=0xffc9 => (k - 0xffbe) as i32 + 131,
        0x20 => 62, 0x2c => 55, 0x2e => 56, 0x2d => 69, 0x3d => 70, 0x3b => 74, 0x27 => 75,
        0x5b => 71, 0x5d => 72, 0x5c => 73, 0x2f => 76, 0x60 => 68, _ => 0,
    };
    if special != 0 || typing { return special; }
    match k {
        0x30..=0x39 => k as i32 - 0x30 + 7,
        0x41..=0x5a | 0x61..=0x7a => (k & !0x20) as i32 - 0x41 + 29,
        _ => 0,
    }
}
#[cfg(test)]
mod test {
    use super::*;
    #[test]
    fn opens_and_draws() {
        if std::env::var_os("DISPLAY").is_none() { return; }
        Win::open(720, 1280, false).unwrap();
        assert!(s().scale > 0. && s().scale <= 1.001);
        assert!(s().h <= 900);
        let (w, h) = (s().dw as usize, s().dh as usize);
        let band = [0x33u8, 0x66, 0x99, 0xff];
        let all = IRect::new(0, 0, w as i32, h as i32);
        for t in (0..h).step_by(128) {
            let n = (t + 128).min(h) - t;
            let part = IRect::new(0, t as i32, w as i32, (t + n) as i32);
            let px = band.repeat(w * n);
            s().show(&all, &part, &px, w * 4, part.b == h as i32);
        }
        assert!(s().fd() > 0);
        s().close();
    }
}
