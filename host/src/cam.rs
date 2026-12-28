//! Cameras of the computer, and the files that stand in for one: `--camera host[:N]`,
//! `--camera image:FILE` and `--camera video:FILE`. Frames of a live camera are taken on a thread
//! of their own, so the one thread of the device never waits for a frame.
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tinydroid_core::fw::camera::{Input, Setup};

#[derive(Default)]
pub struct Host {
    setup: Option<Setup>,
    #[cfg(target_os = "linux")]
    live: Option<Live>,
}

impl Host {
    /// Read what `--camera` asked for. `lens`: 1 back, 0 front.
    pub fn prepare(spec: &str, lens: i32) -> Result<Host, String> {
        let setup = if let Some(p) = spec.strip_prefix("image:") {
            let d = std::fs::read(p).map_err(|e| format!("--camera image:{p}: {e}"))?;
            Setup { input: Input::Image(d), lens }
        } else if let Some(p) = spec.strip_prefix("video:") {
            let d = std::fs::read(p).map_err(|e| format!("--camera video:{p}: {e}"))?;
            Setup { input: Input::Video(d), lens }
        } else if spec == "host" || spec.starts_with("host:") {
            let n = if spec == "host" { 0 } else { spec[5..].parse::<usize>().map_err(|_| format!("--camera {spec}: host:INDEX was expected"))? };
            Setup { input: Input::Live(n), lens }
        } else {
            return Err(format!("--camera {spec}: use host[:N], image:FILE or video:FILE"));
        };
        Ok(Host { setup: Some(setup), ..Default::default() })
    }
    pub fn input(&mut self) -> Option<Setup> { self.setup.take() }
    pub fn open(&mut self, index: usize) -> Result<(u32, u32), String> {
        #[cfg(target_os = "linux")]
        {
            let l = Live::open(index)?;
            let s = (l.w, l.h);
            self.live = Some(l);
            Ok(s)
        }
        #[cfg(not(target_os = "linux"))]
        { let _ = index; Err("the camera of this computer is not supported on this system yet".into()) }
    }
    pub fn latest(&mut self, out: &mut Vec<u8>) -> Option<(u32, u32, u64)> {
        #[cfg(target_os = "linux")]
        { self.live.as_mut()?.latest(out) }
        #[cfg(not(target_os = "linux"))]
        { let _ = out; None }
    }
    pub fn close(&mut self) {
        #[cfg(target_os = "linux")]
        { self.live = None; }
    }
}

/// Names of the cameras on this computer, with the number to give `--camera host:N`.
pub fn list() -> Vec<String> {
    #[cfg(target_os = "linux")]
    {
        let mut v = vec![];
        if let Ok(rd) = std::fs::read_dir("/sys/class/video4linux") {
            let mut es: Vec<_> = rd.flatten().collect();
            es.sort_by_key(|e| e.file_name());
            for e in es {
                let n = e.file_name().to_string_lossy().into_owned();
                let Some(num) = n.strip_prefix("video").and_then(|x| x.parse::<usize>().ok()) else { continue };
                let name = std::fs::read_to_string(e.path().join("name")).unwrap_or_default().trim().to_string();
                v.push(format!("{num}: {} ({name})", if name.is_empty() { "camera" } else { &name }));
            }
        }
        v
    }
    #[cfg(not(target_os = "linux"))]
    { vec![] }
}

#[cfg(target_os = "linux")]
mod v4l {
    use super::*;

    const CAP_VIDEO_CAPTURE: u32 = 1;
    const CAP_STREAMING: u32 = 0x0400_0000;
    const BUF_TYPE: u32 = 1;
    const MEMORY_MMAP: u32 = 1;
    const IOC_READ: u32 = 2;
    const IOC_WRITE: u32 = 1;
    const fn ioc(dir: u32, ty: u32, nr: u32, size: usize) -> u64 { ((dir as u64) << 30) | ((size as u64) << 16) | ((ty as u64) << 8) | nr as u64 }
    const QUERYCAP: u64 = ioc(IOC_READ, b'V' as u32, 0, 104);
    const S_FMT: u64 = ioc(IOC_READ | IOC_WRITE, b'V' as u32, 5, 208);
    const REQBUFS: u64 = ioc(IOC_READ | IOC_WRITE, b'V' as u32, 8, 20);
    const QUERYBUF: u64 = ioc(IOC_READ | IOC_WRITE, b'V' as u32, 9, 88);
    const QBUF: u64 = ioc(IOC_READ | IOC_WRITE, b'V' as u32, 15, 88);
    const DQBUF: u64 = ioc(IOC_READ | IOC_WRITE, b'V' as u32, 17, 88);
    const STREAMON: u64 = ioc(IOC_WRITE, b'V' as u32, 18, 4);
    const STREAMOFF: u64 = ioc(IOC_WRITE, b'V' as u32, 19, 4);
    const YUYV: u32 = u32::from_le_bytes(*b"YUYV");

    #[repr(C)]
    struct Capability { driver: [u8; 16], card: [u8; 32], bus: [u8; 32], version: u32, capabilities: u32, device_caps: u32, reserved: [u32; 3] }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct PixFormat { width: u32, height: u32, pixelformat: u32, field: u32, bytesperline: u32, sizeimage: u32, colorspace: u32, priv_: u32, flags: u32, ycbcr_enc: u32, quantization: u32, xfer_func: u32 }
    #[repr(C)]
    struct Format { type_: u32, _pad: u32, fmt: [u8; 200] }
    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Buffer { index: u32, type_: u32, bytesused: u32, flags: u32, field: u32, _pad: u32, timestamp: [u64; 2], timecode: [u32; 4], sequence: u32, memory: u32, m: u64, length: u32, reserved2: u32, reserved: u32 }
    #[repr(C)]
    struct ReqBufs { count: u32, type_: u32, memory: u32, capabilities: u32, flags: u32 }

    // the ioctl numbers above were made for these layouts
    const _: () = {
        assert!(std::mem::size_of::<Capability>() == 104);
        assert!(std::mem::size_of::<PixFormat>() == 48);
        assert!(std::mem::size_of::<Format>() == 208);
        assert!(std::mem::size_of::<Buffer>() == 88);
        assert!(std::mem::size_of::<ReqBufs>() == 20);
    };

    fn fmt_of(pix: PixFormat) -> Format {
        let mut f = Format { type_: BUF_TYPE, _pad: 0, fmt: [0; 200] };
        let b = unsafe { std::slice::from_raw_parts(&pix as *const PixFormat as *const u8, 48) };
        f.fmt[..48].copy_from_slice(b);
        f
    }
    fn pix_of(f: &Format) -> PixFormat {
        let mut p = PixFormat::default();
        unsafe { std::ptr::copy_nonoverlapping(f.fmt.as_ptr(), &mut p as *mut PixFormat as *mut u8, 48) };
        p
    }
    fn ioctl(fd: i32, req: u64, p: *mut u8) -> i32 { unsafe { libc::ioctl(fd, req as _, p) } }
    fn fourcc(v: u32) -> String { String::from_utf8_lossy(&v.to_le_bytes()).into_owned() }

    pub struct Live { pub w: u32, pub h: u32, slot: Arc<(Mutex<Slot>, AtomicBool)>, join: Option<std::thread::JoinHandle<()>>, seen: u64 }
    #[derive(Default)]
    struct Slot { frame: Vec<u8>, seq: u64 }

    impl Live {
        pub fn open(index: usize) -> Result<Live, String> {
            let path = format!("/dev/video{index}");
            let c = std::ffi::CString::new(path.clone()).unwrap();
            let fd = unsafe { libc::open(c.as_ptr(), libc::O_RDWR | libc::O_NONBLOCK | libc::O_CLOEXEC) };
            if fd < 0 { return Err(format!("--camera host:{index}: cannot open {path}: {}", std::io::Error::last_os_error())); }
            let mut cap = Capability { driver: [0; 16], card: [0; 32], bus: [0; 32], version: 0, capabilities: 0, device_caps: 0, reserved: [0; 3] };
            if ioctl(fd, QUERYCAP, &mut cap as *mut _ as *mut u8) < 0 { unsafe { libc::close(fd) }; return Err(format!("{path}: not a V4L2 camera: {}", std::io::Error::last_os_error())); }
            let caps = if cap.device_caps & (CAP_VIDEO_CAPTURE | CAP_STREAMING) != 0 { cap.device_caps } else { cap.capabilities };
            if caps & CAP_VIDEO_CAPTURE == 0 || caps & CAP_STREAMING == 0 { unsafe { libc::close(fd) }; return Err(format!("{path}: this video node does not capture pictures")); }
            let mut f = fmt_of(PixFormat { width: 1280, height: 720, pixelformat: YUYV, field: 0, ..Default::default() });
            if ioctl(fd, S_FMT, &mut f as *mut _ as *mut u8) < 0 { unsafe { libc::close(fd) }; return Err(format!("{path}: cannot choose a picture format: {}", std::io::Error::last_os_error())); }
            let p = pix_of(&f);
            if p.pixelformat != YUYV {
                unsafe { libc::close(fd) };
                return Err(format!("{path}: gives pictures as {}; this camera has to give YUYV", fourcc(p.pixelformat)));
            }
            if p.width == 0 || p.height == 0 { unsafe { libc::close(fd) }; return Err(format!("{path}: the camera gave no size")); }
            let (w, h) = (p.width, p.height);
            let bpl = (p.bytesperline as usize).max(w as usize * 2);
            let mut r = ReqBufs { count: 4, type_: BUF_TYPE, memory: MEMORY_MMAP, capabilities: 0, flags: 0 };
            if ioctl(fd, REQBUFS, &mut r as *mut _ as *mut u8) < 0 || r.count == 0 { unsafe { libc::close(fd) }; return Err(format!("{path}: cannot ask for buffers: {}", std::io::Error::last_os_error())); }
            let mut maps: Vec<(usize, usize)> = vec![];
            for i in 0..r.count {
                let mut b = Buffer { index: i, type_: BUF_TYPE, memory: MEMORY_MMAP, ..Default::default() };
                if ioctl(fd, QUERYBUF, &mut b as *mut _ as *mut u8) < 0 { break; }
                let len = b.length as usize;
                let m = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED, fd, b.m as i64) };
                if m == libc::MAP_FAILED { break; }
                maps.push((m as usize, len));
                if ioctl(fd, QBUF, &mut b as *mut _ as *mut u8) < 0 { break; }
            }
            if maps.len() < 2 { for (m, l) in maps { unsafe { libc::munmap(m as *mut _, l) }; } unsafe { libc::close(fd) }; return Err(format!("{path}: the camera gave too few buffers")); }
            let mut on: i32 = BUF_TYPE as i32;
            if ioctl(fd, STREAMON, &mut on as *mut _ as *mut u8) < 0 { for (m, l) in maps { unsafe { libc::munmap(m as *mut _, l) }; } unsafe { libc::close(fd) }; return Err(format!("{path}: cannot start the camera: {}", std::io::Error::last_os_error())); }
            let stop = Arc::new(AtomicBool::new(false));
            let slot = Arc::new((Mutex::new(Slot::default()), AtomicBool::new(false)));
            let (s2, stop2) = (slot.clone(), stop.clone());
            let join = std::thread::Builder::new().name("camera".into()).spawn(move || {
                let stride = bpl;
                let mut rgba = Vec::new();
                while !stop2.load(Ordering::Relaxed) {
                    let mut pfd = libc::pollfd { fd, events: libc::POLLIN, revents: 0 };
                    let pr = unsafe { libc::poll(&mut pfd, 1, 80) };
                    if pr <= 0 || pfd.revents & (libc::POLLERR | libc::POLLHUP | libc::POLLNVAL) != 0 { if pr < 0 && std::io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) { continue; } if pr == 0 { continue; } break; }
                    let mut b = Buffer { type_: BUF_TYPE, memory: MEMORY_MMAP, ..Default::default() };
                    if ioctl(fd, DQBUF, &mut b as *mut _ as *mut u8) < 0 { continue; }
                    let idx = b.index as usize;
                    if let Some(&(m, len)) = maps.get(idx) {
                        let used = (b.bytesused as usize).min(len);
                        if used >= stride * h as usize { yuyv(m as *const u8, w as usize, h as usize, stride, &mut rgba); let (lock, bell) = &*s2; if let Ok(mut s) = lock.lock() { s.frame = rgba.clone(); s.seq += 1; } bell.store(true, Ordering::Release); }
                    }
                    let _ = ioctl(fd, QBUF, &mut b as *mut _ as *mut u8);
                }
                let mut off: i32 = BUF_TYPE as i32;
                let _ = ioctl(fd, STREAMOFF, &mut off as *mut _ as *mut u8);
                for (m, l) in maps { unsafe { libc::munmap(m as *mut _, l) }; }
                unsafe { libc::close(fd) };
            }).map_err(|e| format!("camera thread: {e}"))?;
            Ok(Live { w, h, slot, join: Some(join), seen: 0 })
        }
        pub fn latest(&mut self, out: &mut Vec<u8>) -> Option<(u32, u32, u64)> {
            let (lock, _) = &*self.slot;
            let s = lock.lock().ok()?;
            if s.seq == self.seen || s.frame.is_empty() { return None; }
            let seq = s.seq;
            *out = s.frame.clone();
            drop(s);
            self.seen = seq;
            Some((self.w, self.h, seq))
        }
    }
    impl Drop for Live {
        fn drop(&mut self) {
            self.slot.1.store(true, Ordering::Relaxed);
            if let Some(j) = self.join.take() { let _ = j.join(); }
        }
    }
    /// YUYV (4:2:2) to RGBA, one byte for each colour.
    fn yuyv(src: *const u8, w: usize, h: usize, stride: usize, out: &mut Vec<u8>) {
        out.resize(w * h * 4, 255);
        let clamp = |v: i32| v.clamp(0, 255) as u8;
        for y in 0..h {
            let row = unsafe { std::slice::from_raw_parts(src.add(y * stride), stride) };
            let dst = &mut out[y * w * 4..(y + 1) * w * 4];
            for x in (0..w).step_by(2) {
                let (y0, u, y1, v) = (row[x * 2] as i32, row[x * 2 + 1] as i32 - 128, row[x * 2 + 2] as i32, row[x * 2 + 3] as i32 - 128);
                let one = |yy: i32, at: &mut [u8]| {
                    let c = 298 * (yy - 16) + 128;
                    at[0] = clamp((c + 409 * v) >> 8);
                    at[1] = clamp((c - 100 * u - 208 * v) >> 8);
                    at[2] = clamp((c + 516 * u) >> 8);
                    at[3] = 255;
                };
                one(y0, &mut dst[x * 4..x * 4 + 4]);
                if x + 1 < w { one(y1, &mut dst[(x + 1) * 4..(x + 2) * 4]); }
            }
        }
    }
}
#[cfg(target_os = "linux")]
use v4l::Live;
