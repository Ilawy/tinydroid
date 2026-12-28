//! Where the virtual location comes from: fixed coordinates, a GPX track, or the GPS receiver of
//! this computer through `gpsd` (a TCP service on localhost:2947 by default).
use std::io::{BufRead, BufReader, Write};
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use tinydroid_core::fw::loc::{Fix, Input, Setup};

#[derive(Default)]
pub struct Host {
    place: Option<Place>,
    gpsd: Option<Gpsd>,
}
enum Place { Fixed(Fix), Gpx(Vec<u8>), Gpsd(String) }

impl Host {
    /// Read what `--location` asked for.
    pub fn prepare(spec: &str) -> Result<Host, String> {
        let place = if let Some(p) = spec.strip_prefix("gpx:") {
            Place::Gpx(std::fs::read(p).map_err(|e| format!("--location gpx:{p}: {e}"))?)
        } else if spec == "host" || spec == "gpsd" || spec.starts_with("gpsd:") || spec.starts_with("host:") {
            let addr = if spec == "host" || spec == "gpsd" { "127.0.0.1:2947".to_string() } else {
                let rest = spec.split_once(':').unwrap().1;
                if rest.is_empty() { "127.0.0.1:2947".to_string() } else { rest.to_string() }
            };
            Place::Gpsd(addr)
        } else {
            let p: Vec<&str> = spec.split(',').collect();
            if p.len() != 2 && p.len() != 3 { return Err(format!("--location {spec}: use LAT,LON[,ALT], gpx:FILE or host[:HOST:PORT]")); }
            let lat: f64 = p[0].parse().map_err(|_| format!("--location {spec}: latitude is not a number"))?;
            let lon: f64 = p[1].parse().map_err(|_| format!("--location {spec}: longitude is not a number"))?;
            let alt: f64 = p.get(2).map_or(Ok(0.0), |x| x.parse()).map_err(|_| format!("--location {spec}: altitude is not a number"))?;
            if !(-90.0..=90.0).contains(&lat) || !(-180.0..=180.0).contains(&lon) { return Err(format!("--location {spec}: coordinates out of range")); }
            Place::Fixed(Fix { lat, lon, alt, has_alt: p.len() == 3, acc: 10.0, speed: 0.0, bearing: 0.0, time_ms: 0 })
        };
        Ok(Host { place: Some(place), ..Default::default() })
    }
    pub fn input(&mut self) -> Option<Setup> {
        let input = match self.place.take()? {
            Place::Fixed(f) => Input::Fixed(f),
            Place::Gpx(d) => Input::Gpx(d),
            Place::Gpsd(_) => Input::Host,
        };
        Some(Setup { input })
    }
    pub fn open(&mut self) -> Result<(), String> {
        let Some(Place::Gpsd(addr)) = &self.place else { return Ok(()) };
        self.gpsd = Some(Gpsd::open(addr)?);
        Ok(())
    }
    pub fn latest(&mut self) -> Option<Fix> { self.gpsd.as_mut()?.latest() }
    pub fn close(&mut self) { self.gpsd = None; }
}

struct Gpsd { slot: Arc<(Mutex<(Option<Fix>, u64)>, Arc<AtomicBool>)>, join: Option<std::thread::JoinHandle<()>>, seen: u64 }
impl Gpsd {
    fn open(addr: &str) -> Result<Gpsd, String> {
        // try once at startup, so that a missing gpsd is reported before the app opens
        let s = TcpStream::connect(addr).map_err(|e| format!("--location host: cannot reach gpsd at {addr}: {e}"))?;
        let stop = Arc::new(AtomicBool::new(false));
        let slot = Arc::new((Mutex::new((None, 0u64)), stop.clone()));
        let (slot2, stop2) = (slot.clone(), stop.clone());
        let a = addr.to_string();
        let join = std::thread::Builder::new().name("gpsd".into()).spawn(move || {
            let mut s = Some(s);
            while !stop2.load(Ordering::Relaxed) {
                let mut stream = match s.take().or_else(|| TcpStream::connect(&a).ok()) {
                    Some(x) => x,
                    None => { std::thread::sleep(std::time::Duration::from_millis(1000)); continue; }
                };
                let _ = stream.set_read_timeout(Some(std::time::Duration::from_millis(300)));
                if stream.write_all(b"?WATCH={\"enable\":true,\"json\":true}\n").is_err() { continue; }
                let mut rd = BufReader::new(stream);
                loop {
                    if stop2.load(Ordering::Relaxed) { return; }
                    let mut line = String::new();
                    match rd.read_line(&mut line) {
                        Ok(0) => break,
                        Ok(_) => {
                            if !line.contains("\"TPV\"") { continue; }
                            let (Some(lat), Some(lon)) = (num(&line, "lat"), num(&line, "lon")) else { continue };
                            let f = Fix {
                                lat, lon,
                                alt: num(&line, "alt").unwrap_or(0.0),
                                has_alt: num(&line, "alt").is_some(),
                                acc: num(&line, "acc").unwrap_or(10.0).max(1.0) as f32,
                                speed: num(&line, "speed").unwrap_or(0.0) as f32,
                                bearing: num(&line, "track").unwrap_or(0.0) as f32,
                                time_ms: chrono(&line),
                            };
                            let (lock, _) = &*slot2;
                            if let Ok(mut g) = lock.lock() { g.0 = Some(f); g.1 += 1; }
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::TimedOut || e.kind() == std::io::ErrorKind::WouldBlock => continue,
                        Err(_) => break,
                    }
                }
            }
        }).map_err(|e| format!("gpsd thread: {e}"))?;
        Ok(Gpsd { slot, join: Some(join), seen: 0 })
    }
    fn latest(&mut self) -> Option<Fix> {
        let (lock, _) = &*self.slot;
        let g = lock.lock().ok()?;
        if g.1 == self.seen { return None; }
        self.seen = g.1;
        g.0
    }
}
impl Drop for Gpsd {
    fn drop(&mut self) { self.slot.1.store(true, Ordering::Relaxed); if let Some(j) = self.join.take() { let _ = j.join(); } }
}

fn num(line: &str, key: &str) -> Option<f64> {
    let k = format!("\"{key}\"");
    let at = line.find(&k)? + k.len();
    let rest = line[at..].trim_start();
    let rest = rest.strip_prefix(':')?.trim_start();
    if rest.starts_with('"') || rest.starts_with("null") { return None; }
    let e = rest.find(|c: char| !(c.is_ascii_digit() || c == '-' || c == '+' || c == '.' || c == 'e' || c == 'E'))?;
    rest[..e].parse().ok()
}
/// gpsd's ISO time, as milliseconds since 1970; only used to fill Location.time
fn chrono(line: &str) -> i64 {
    let at = match line.find("\"time\"") { Some(x) => x + 6, None => return 0 };
    let rest = line[at..].trim_start();
    let Some(rest) = rest.strip_prefix(':') else { return 0 };
    let q = rest.trim_start().trim_start_matches('"');
    let end = q.find('"').unwrap_or(q.len());
    let s = q.get(..end).unwrap_or("");
    let b = s.as_bytes();
    if b.len() < 19 { return 0; }
    let v = |a: usize, z: usize| std::str::from_utf8(&b[a..z]).ok().and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
    let (y, m, d, h, mi, se) = (v(0, 4), v(5, 7), v(8, 10), v(11, 13), v(14, 16), v(17, 19));
    let y = y - 1;
    let days = y * 365 + y / 4 - y / 100 + y / 400 + [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334][(m - 1).clamp(0, 11) as usize] + d;
    (((days - 719163) * 24 + h) * 60 + mi) * 60 + se
}
