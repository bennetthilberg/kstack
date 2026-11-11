use crate::framebuffer::ioctl;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read},
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
};

const EVIOCGRAB: libc::Ioctl = 0x4004_4590;
const MT_X: u16 = 0x35;
const MT_Y: u16 = 0x36;
const TRACKING_ID: u16 = 0x39;

#[derive(Clone, Copy, Debug)]
pub enum Touch {
    Down(usize, usize),
    Move(usize, usize),
    Up(usize, usize),
}

fn read_axis(file: &File, code: u16) -> io::Result<([i32; 2], i32)> {
    let mut abs = [0i32; 6];
    ioctl(
        file,
        (0x8018_4540_u32 + u32::from(code)) as libc::Ioctl,
        &mut abs,
    )?;
    if abs[2] <= abs[1] {
        return Err(io::Error::other("Invalid touch axis range."));
    }
    Ok(([abs[1], abs[2]], abs[0]))
}

pub struct Input {
    file: File,
    width: usize,
    height: usize,
    rotation: u32,
    range_x: [i32; 2],
    range_y: [i32; 2],
    x: i32,
    y: i32,
    slot: i32,
    grabbed: bool,
    active: bool,
    reported: bool,
    last_position: Option<(usize, usize)>,
}

impl Input {
    pub fn open(width: usize, height: usize, rotation: u32) -> io::Result<Self> {
        for entry in fs::read_dir("/dev/input")? {
            let entry = entry?;
            let name = entry.file_name();
            let Some(name) = name.to_str().filter(|name| name.starts_with("event")) else {
                continue;
            };
            let sys_name = fs::read_to_string(format!("/sys/class/input/{name}/device/name"))?;
            if sys_name.trim() == "kindle-button-mapper" {
                continue;
            }
            let file = OpenOptions::new()
                .read(true)
                .custom_flags(libc::O_NONBLOCK)
                .open(entry.path())?;
            let (Ok((range_x, x)), Ok((range_y, y))) =
                (read_axis(&file, MT_X), read_axis(&file, MT_Y))
            else {
                continue;
            };
            eprintln!("Touch {name}: {sys_name:?} X {range_x:?}, Y {range_y:?}");
            return Ok(Self {
                file,
                width,
                height,
                rotation,
                range_x,
                range_y,
                x,
                y,
                slot: 0,
                grabbed: false,
                active: false,
                reported: false,
                last_position: None,
            });
        }
        Err(io::Error::other("No multitouch device was found."))
    }

    pub fn grab(&mut self, enabled: bool) -> io::Result<()> {
        if self.grabbed == enabled {
            return Ok(());
        }
        // EVIOCGRAB treats the third argument as a value, even though its
        // request number encodes the size of an int.
        if unsafe { libc::ioctl(self.file.as_raw_fd(), EVIOCGRAB, usize::from(enabled)) } < 0 {
            return Err(io::Error::last_os_error());
        }
        self.grabbed = enabled;
        if enabled {
            // Touches made while the Kindle was in control can still be queued.
            while self.next()?.is_some() {}
        }
        self.active = false;
        self.reported = false;
        self.last_position = None;
        Ok(())
    }

    fn position(&self) -> (usize, usize) {
        fn normalize(value: i32, [min, max]: [i32; 2]) -> f64 {
            f64::from(value.clamp(min, max) - min) / f64::from(max - min)
        }
        let x = normalize(self.x, self.range_x);
        let y = normalize(self.y, self.range_y);
        let (x, y) = match self.rotation {
            1 => (1.0 - y, x),
            2 => (1.0 - x, 1.0 - y),
            3 => (y, 1.0 - x),
            _ => (x, y),
        };
        (
            (x * (self.width - 1) as f64).round() as usize,
            (y * (self.height - 1) as f64).round() as usize,
        )
    }

    pub fn next(&mut self) -> io::Result<Option<Touch>> {
        // A 32-bit Kindle sends a timeval followed by type, code, and value.
        let mut event = [0; 2 * size_of::<libc::c_long>() + 8];
        let len = event.len();
        loop {
            match self.file.read(&mut event) {
                Ok(read) if read == len => {}
                Ok(_) => return Err(io::Error::other("Incomplete touch event.")),
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => return Ok(None),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error),
            }
            let kind = u16::from_ne_bytes(event[len - 8..len - 6].try_into().unwrap());
            let code = u16::from_ne_bytes(event[len - 6..len - 4].try_into().unwrap());
            let value = i32::from_ne_bytes(event[len - 4..].try_into().unwrap());
            match (kind, code) {
                (3, 0x2f) => self.slot = value,
                (3, TRACKING_ID) if self.slot == 0 => self.active = value >= 0,
                (3, MT_X) if self.slot == 0 => self.x = value,
                (3, MT_Y) if self.slot == 0 => self.y = value,
                (0, 0) if self.reported != self.active => {
                    self.reported = self.active;
                    let (x, y) = self.position();
                    self.last_position = Some((x, y));
                    return Ok(Some(if self.active {
                        Touch::Down(x, y)
                    } else {
                        Touch::Up(x, y)
                    }));
                }
                (0, 0) if self.active => {
                    let (x, y) = self.position();
                    if self.last_position != Some((x, y)) {
                        self.last_position = Some((x, y));
                        return Ok(Some(Touch::Move(x, y)));
                    }
                }
                _ => {}
            }
        }
    }
}
