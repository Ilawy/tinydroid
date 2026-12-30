//! The speaker on Linux: libpulse-simple, loaded when the first sound arrives, on its own thread.
//! 48 kHz stereo signed 16-bit, the same pieces the core mixes for the browser page.
use std::ffi::{c_char, c_int, c_void};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

type New = unsafe extern "C" fn(*const c_char, *const c_char, c_int, *const c_char, *const c_char, *const Sample, *const c_void, *const c_void, *mut c_int) -> *mut c_void;
type Write = unsafe extern "C" fn(*mut c_void, *const c_void, usize, *mut c_int) -> c_int;
type Free = unsafe extern "C" fn(*mut c_void) -> c_int;
#[repr(C)] struct Sample { format: c_int, rate: u32, channels: u8 }
struct Pulse { new: New, write: Write, free: Free }
static LIB: OnceLock<Option<Pulse>> = OnceLock::new();
static OUT: OnceLock<Mutex<(Option<Sender<Vec<i16>>>, Instant)>> = OnceLock::new();
fn out() -> &'static Mutex<(Option<Sender<Vec<i16>>>, Instant)> { OUT.get_or_init(|| Mutex::new((None, Instant::now()))) }

fn lib() -> Option<&'static Pulse> {
    LIB.get_or_init(|| unsafe {
        let h = libc::dlopen(c"libpulse-simple.so.0".as_ptr(), libc::RTLD_LAZY | libc::RTLD_LOCAL);
        if h.is_null() { return None; }
        Some(Pulse { new: std::mem::transmute(libc::dlsym(h, c"pa_simple_new".as_ptr())),
            write: std::mem::transmute(libc::dlsym(h, c"pa_simple_write".as_ptr())),
            free: std::mem::transmute(libc::dlsym(h, c"pa_simple_free".as_ptr())) })
    }).as_ref()
}
fn open() -> Option<Sender<Vec<i16>>> {
    let p = lib()?;
    let (tx, rx) = channel::<Vec<i16>>();
    let ok = std::thread::Builder::new().stack_size(256 << 10).spawn(move || unsafe {
        let mut err: c_int = 0;
        let spec = Sample { format: 3 /* PA_SAMPLE_S16LE */, rate: 48000, channels: 2 };
        let h = (p.new)(std::ptr::null(), c"Tinydroid".as_ptr(), 1 /* PA_STREAM_PLAYBACK */,
            std::ptr::null(), c"sound".as_ptr(), &spec, std::ptr::null(), std::ptr::null(), &mut err);
        if h.is_null() { return; }
        for pcm in rx {
            if (p.write)(h, pcm.as_ptr().cast(), pcm.len() * 2, std::ptr::null_mut()) != 0 { break; }
        }
        (p.free)(h);
    }).is_ok();
    ok.then_some(tx)
}
/// 48 kHz stereo, left and right in turn
pub fn play(pcm: &[i16]) {
    let mut out = out().lock().unwrap();
    if out.0.is_none() {
        if out.1.elapsed().as_secs() < 2 { return; }
        out.0 = open();
        out.1 = Instant::now();
    }
    if let Some(tx) = &out.0 {
        if tx.send(pcm.to_vec()).is_err() { out.0 = None; out.1 = Instant::now(); }
    }
}
pub fn stop() { let mut o = out().lock().unwrap(); o.0 = None; }
