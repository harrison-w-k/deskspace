//! Where the wallpaper is looked at from: the head tracker's answer, the mouse, or straight ahead.
//!
//! Places are in millimetres from the top left of all monitors, like `Part::place`, with z towards the viewer.

use crate::app::CREATE_NO_WINDOW;
use deskspace_core::{
    Config, Monitor, Rect,
    config::Follow,
    layout::bounds,
};
use std::{
    io::{Error, ErrorKind, Read, Result, Write},
    net::{Ipv4Addr, TcpStream},
    os::windows::{io::AsRawHandle, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering::Relaxed},
    },
    thread::sleep,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::{CloseHandle, HANDLE, POINT},
    System::JobObjects::*,
    UI::WindowsAndMessaging::GetCursorPos,
};

/// A usual distance from eyes to screen, in mm.
pub const DISTANCE: f32 = 600.0;
const TRACKER_PORT: u16 = 8765;

pub type Eye = [f32; 3];

/// Straight ahead of the middle of everything. What stills are drawn from.
pub fn home(mons: &[Monitor]) -> Eye {
    let all = bounds(mons.iter().map(|m| m.mm));
    [all.w as f32 / 2.0, all.h as f32 / 2.0, DISTANCE]
}

pub struct View {
    follow: Follow,
    strength: f32,
    mons: Vec<Monitor>,
    home: Eye,
    /// The monitor the camera sits on.
    camera: Rect,
    folder: PathBuf,
    head: Option<Head>,
    eye: Eye,
    at: Instant,
}

impl View {
    pub fn new(config: &Config, mons: &[Monitor]) -> Self {
        let all = bounds(mons.iter().map(|m| m.mm));
        let named = mons.iter().find(|m| Some(&m.key) == config.camera_on.as_ref());
        let camera = named.or(mons.iter().find(|m| m.primary)).or(mons.first()).map_or(all, |m| m.mm);
        let home = home(mons);
        Self {
            follow: config.follow,
            strength: config.depth as f32,
            mons: mons.to_vec(),
            home,
            camera: Rect { x: camera.x - all.x, y: camera.y - all.y, ..camera },
            folder: config.tracker_folder(),
            head: None,
            eye: home,
            at: Instant::now(),
        }
    }

    /// Nobody can see the wallpaper: let go of the camera.
    pub fn rest(&mut self) {
        self.head = None;
    }

    /// Moves smoothly towards where the viewer is now. Returns whether that changed anything visible.
    pub fn update(&mut self) -> bool {
        let (goal, ease) = match self.follow {
            Follow::Nothing => return false,
            Follow::Mouse => (self.mouse(), 0.12),
            Follow::Head => {
                let folder = &self.folder;
                let pose = self.head.get_or_insert_with(|| Head::start(folder.clone())).pose();
                // The tracker smooths already; this only fills in between its 30 poses a second.
                (pose.map(|p| self.seen_from(p)), 0.04)
            }
        };
        let goal = goal.unwrap_or(self.home);
        let dt = self.at.elapsed().as_secs_f32().min(0.1);
        self.at = Instant::now();
        let k = 1.0 - (-dt / ease).exp();
        let before = self.eye;
        for ((eye, goal), home) in self.eye.iter_mut().zip(goal).zip(self.home) {
            let goal = home + (goal - home) * self.strength;
            *eye += (goal - *eye) * k;
        }
        self.eye[2] = self.eye[2].max(150.0);
        before.iter().zip(self.eye).any(|(a, b)| (a - b).abs() > 0.05)
    }

    pub fn eye(&self) -> Eye {
        self.eye
    }

    /// The tracker measures from the middle of the camera's screen, with y up.
    fn seen_from(&self, [x, y, z]: Eye) -> Eye {
        let c = self.camera;
        [(c.x + c.w / 2.0) as f32 + x, (c.y + c.h / 2.0) as f32 - y, z]
    }

    /// The pointer's place in the room, a little closer to the middle.
    fn mouse(&self) -> Option<Eye> {
        let mut p = POINT::default();
        unsafe { GetCursorPos(&mut p) }.ok()?;
        let all = bounds(self.mons.iter().map(|m| m.mm));
        let m = self.mons.iter().find(|m| m.px.contains((p.x, p.y)))?;
        let x = m.mm.x - all.x + (p.x - m.px.x) as f64 * m.mm.w / m.px.w as f64;
        let y = m.mm.y - all.y + (p.y - m.px.y) as f64 * m.mm.h / m.px.h as f64;
        let near = |v: f64, home: f32| home + (v as f32 - home) * 0.6;
        Some([near(x, self.home[0]), near(y, self.home[1]), DISTANCE])
    }
}

/// Listens to the head tracker, starting it if it isn't running. Dropping this ends the one it started.
struct Head {
    stop: Arc<AtomicBool>,
    pose: Arc<Mutex<Option<(Eye, Instant)>>>,
}

impl Drop for Head {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
    }
}

impl Head {
    fn start(folder: PathBuf) -> Self {
        let head = Self { stop: Arc::default(), pose: Arc::default() };
        let (stop, pose) = (head.stop.clone(), head.pose.clone());
        std::thread::spawn(move || {
            let mut ours: Option<(Child, Job)> = None;
            let mut started: Option<Instant> = None;
            while !stop.load(Relaxed) {
                let _ = listen(&stop, &pose);
                // Loading its model takes several seconds; a camera in use elsewhere ends it. Don't hurry it.
                if !stop.load(Relaxed) && started.is_none_or(|t| t.elapsed() > Duration::from_secs(30)) {
                    let running = ours.as_mut().is_some_and(|(c, _)| matches!(c.try_wait(), Ok(None)));
                    if !running {
                        ours = run_tracker(&folder);
                        started = Some(Instant::now());
                    }
                }
                sleep(Duration::from_millis(500));
            }
        });
        head
    }

    fn pose(&self) -> Option<Eye> {
        let pose = *self.pose.lock().unwrap();
        pose.filter(|(_, at)| at.elapsed() < Duration::from_secs(1)).map(|(p, _)| p)
    }
}

/// Windows ends everything in the job when the last handle to it goes, even if this process crashes.
struct Job(HANDLE);

unsafe impl Send for Job {}

impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn run_tracker(folder: &Path) -> Option<(Child, Job)> {
    let job = unsafe {
        let job = Job(CreateJobObjectW(None, None).ok()?);
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
        let size = size_of_val(&limits) as u32;
        SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, (&raw const limits).cast(), size).ok()?;
        job
    };
    let mut child = Command::new(folder.join(r".venv\Scripts\python.exe"))
        .arg(r"tracker\tracker.py")
        .current_dir(folder)
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    if unsafe { AssignProcessToJobObject(job.0, HANDLE(child.as_raw_handle())) }.is_err() {
        let _ = child.kill(); // better no tracker than a camera nobody turns off
        let _ = child.wait();
        return None;
    }
    Some((child, job))
}

/// Reads poses from the tracker's WebSocket until it ends. Only what that one server on this PC sends is
/// understood: short, unmasked, unfragmented messages.
fn listen(stop: &AtomicBool, pose: &Mutex<Option<(Eye, Instant)>>) -> Result<()> {
    let mut tcp = TcpStream::connect_timeout(&(Ipv4Addr::LOCALHOST, TRACKER_PORT).into(), Duration::from_millis(500))?;
    tcp.set_read_timeout(Some(Duration::from_secs(2)))?;
    // Sent whole: `write!` straight to the socket would send it in pieces.
    let hello = format!(
        "GET / HTTP/1.1\r\nHost: 127.0.0.1:{TRACKER_PORT}\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n\
         Sec-WebSocket-Key: ZGVza3NwYWNlLWhlYWQhIQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    tcp.write_all(hello.as_bytes())?;
    let mut reply = vec![];
    while !reply.ends_with(b"\r\n\r\n") {
        let mut byte = [0];
        tcp.read_exact(&mut byte)?;
        reply.push(byte[0]);
        if reply.len() > 4096 {
            return Err(ErrorKind::InvalidData.into());
        }
    }
    if !reply.starts_with(b"HTTP/1.1 101") {
        return Err(Error::new(ErrorKind::InvalidData, "not the head tracker"));
    }
    while !stop.load(Relaxed) {
        let mut head = [0; 2];
        tcp.read_exact(&mut head)?;
        let len = match head[1] {
            n @ ..126 => n as usize,
            126 => {
                let mut long = [0; 2];
                tcp.read_exact(&mut long)?;
                u16::from_be_bytes(long) as usize
            }
            _ => return Err(ErrorKind::InvalidData.into()),
        };
        let mut body = vec![0; len];
        tcp.read_exact(&mut body)?;
        match head[0] & 15 {
            1 => {
                if let Some(p) = read_pose(&body) {
                    *pose.lock().unwrap() = Some((p, Instant::now()));
                }
            }
            8 => return Ok(()),
            // A ping must be answered or the tracker hangs up. The mask is required, and may be zero.
            9 if len < 126 => {
                let mut pong = vec![0x8A, 0x80 | len as u8, 0, 0, 0, 0];
                pong.extend(body);
                tcp.write_all(&pong)?;
            }
            _ => {}
        }
    }
    Ok(())
}

fn read_pose(json: &[u8]) -> Option<Eye> {
    #[derive(serde::Deserialize)]
    struct Pose {
        x: f32,
        y: f32,
        z: f32,
    }
    let p: Pose = serde_json::from_slice(json).ok()?; // the first message is its settings, without x
    [p.x, p.y, p.z].iter().all(|v| v.is_finite()).then_some([p.x, p.y, p.z])
}

#[cfg(test)]
mod tests {
    use super::*;
    use deskspace_core::Px;
    use std::net::TcpListener;

    #[test]
    fn reads_the_trackers_messages_and_answers_pings() {
        let server = TcpListener::bind((Ipv4Addr::LOCALHOST, TRACKER_PORT)).expect("is the tracker running?");
        let tracker = std::thread::spawn(move || {
            let (mut s, _) = server.accept().unwrap();
            let mut buf = [0; 1024];
            assert!(s.read(&mut buf).unwrap() > 0);
            s.write_all(b"HTTP/1.1 101 Switching Protocols\r\n\r\n").unwrap();
            for text in [r#"{"type": "config", "screen_width_mm": 340}"#, r#"{"type": "pose", "x": -80.5, "y": 20.0, "z": 550.1, "tracked": true, "t": 1.5}"#] {
                s.write_all(&[0x81, text.len() as u8]).unwrap();
                s.write_all(text.as_bytes()).unwrap();
            }
            s.write_all(&[0x89, 2, b'h', b'i']).unwrap();
            let mut pong = [0; 8];
            s.read_exact(&mut pong).unwrap();
            assert_eq!(pong, [0x8A, 0x82, 0, 0, 0, 0, b'h', b'i']);
            s.write_all(&[0x88, 0]).unwrap();
        });
        let pose = Mutex::new(None);
        listen(&AtomicBool::new(false), &pose).unwrap();
        tracker.join().unwrap();
        assert_eq!(pose.lock().unwrap().unwrap().0, [-80.5, 20.0, 550.1]);
    }

    #[test]
    fn head_positions_land_in_the_room() {
        let mon = |key: &str, x, y, w, h| Monitor {
            key: key.into(),
            name: String::new(),
            path: String::new(),
            px: Px::default(),
            mm: Rect { x, y, w, h },
            primary: false,
            scale: 1.0,
        };
        let mons = [mon("left", -434.0, -400.0, 300.0, 530.0), mon("laptop", 0.0, 0.0, 344.0, 216.0)];
        let config = Config { camera_on: Some("laptop".into()), ..Default::default() };
        let v = View::new(&config, &mons);
        // 10 mm right of and 20 mm above the middle of the laptop.
        assert_eq!(v.seen_from([10.0, 20.0, 500.0]), [434.0 + 172.0 + 10.0, 400.0 + 108.0 - 20.0, 500.0]);
    }
}
