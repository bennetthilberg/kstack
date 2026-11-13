use crate::framebuffer::ioctl;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read},
    os::{fd::AsRawFd, unix::fs::OpenOptionsExt},
};

const EVIOCGRAB: libc::Ioctl = 0x4004_4590;
const MT_SLOT: u16 = 0x2f;
const MT_X: u16 = 0x35;
const MT_Y: u16 = 0x36;
const TRACKING_ID: u16 = 0x39;
const SYN_REPORT: u16 = 0;
const SYN_DROPPED: u16 = 3;

pub type Point = (usize, usize);
type Contact = (i32, Point);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Touch {
    Down(usize, usize),
    Move(usize, usize),
    Up(usize, usize),
    Pinch { from: [Point; 2], to: [Point; 2] },
    Cancel,
}

#[derive(Clone, Copy)]
struct Slot {
    id: i32,
    x: i32,
    y: i32,
}

#[derive(Default)]
struct Gesture {
    previous: [Option<Contact>; 2],
    multiple: bool,
}

impl Gesture {
    fn report(&mut self, current: [Option<Contact>; 2]) -> Option<Touch> {
        let previous = std::mem::replace(&mut self.previous, current);
        match (previous, current) {
            ([_, _], [None, None]) if self.multiple => {
                self.multiple = false;
                Some(Touch::Cancel)
            }
            ([Some((old_a, a)), Some((old_b, b))], [Some((new_a, c)), Some((new_b, d))])
                if (old_a, old_b) == (new_a, new_b) && (a, b) != (c, d) =>
            {
                Some(Touch::Pinch {
                    from: [a, b],
                    to: [c, d],
                })
            }
            (_, [Some((_, a)), Some((_, b))]) if !self.multiple => {
                self.multiple = true;
                Some(Touch::Pinch {
                    from: [a, b],
                    to: [a, b],
                })
            }
            (_, _) if self.multiple => None,
            ([None, _], [Some((_, (x, y))), None]) => Some(Touch::Down(x, y)),
            ([Some((id, old)), _], [Some((new, (x, y))), None]) if id == new && old != (x, y) => {
                Some(Touch::Move(x, y))
            }
            ([Some((id, _)), _], [Some((new, _)), None]) if id != new => Some(Touch::Cancel),
            ([Some((_, (x, y))), _], [None, None]) => Some(Touch::Up(x, y)),
            _ => None,
        }
    }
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
    slots: Vec<Slot>,
    slot: usize,
    gesture: Gesture,
    grabbed: bool,
    dropped: bool,
    wait_for_release: bool,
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
            let (count, slot) = read_axis(&file, MT_SLOT)
                .ok()
                .filter(|([min, max], _)| *min == 0 && *max < 64)
                .map_or((1, 0), |([_, max], slot)| (max as usize + 1, slot as usize));
            eprintln!("Touch {name}: {sys_name:?} X {range_x:?}, Y {range_y:?}, {count} slots");
            return Ok(Self {
                file,
                width,
                height,
                rotation,
                range_x,
                range_y,
                slots: vec![Slot { id: -1, x, y }; count],
                slot,
                gesture: Gesture::default(),
                grabbed: false,
                dropped: false,
                wait_for_release: false,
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
            self.sync_slots()?;
        }
        self.gesture = Gesture::default();
        self.wait_for_release = self.slots.iter().any(|slot| slot.id >= 0);
        Ok(())
    }

    fn sync_slots(&mut self) -> io::Result<()> {
        if self.slots.len() == 1 {
            self.slot = 0;
            self.slots[0].id = -1;
            return Ok(());
        }
        self.slot = read_axis(&self.file, MT_SLOT)?.1 as usize;
        let mut values = vec![0i32; 1 + self.slots.len()];
        // EVIOCGMTSLOTS takes an axis code and returns one value per slot.
        let bytes = values.len() * size_of::<i32>();
        let request = (0x8000_450a | (bytes as u32) << 16) as libc::Ioctl;
        for code in [TRACKING_ID, MT_X, MT_Y] {
            values[0] = i32::from(code);
            if unsafe { libc::ioctl(self.file.as_raw_fd(), request, values.as_mut_ptr()) } < 0 {
                return Err(io::Error::last_os_error());
            }
            for (slot, &value) in self.slots.iter_mut().zip(&values[1..]) {
                match code {
                    TRACKING_ID => slot.id = value,
                    MT_X => slot.x = value,
                    _ => slot.y = value,
                }
            }
        }
        Ok(())
    }

    fn position(&self, slot: &Slot) -> Point {
        fn normalize(value: i32, [min, max]: [i32; 2]) -> f64 {
            f64::from(value.clamp(min, max) - min) / f64::from(max - min)
        }
        let x = normalize(slot.x, self.range_x);
        let y = normalize(slot.y, self.range_y);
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

    fn report(&mut self) -> Option<Touch> {
        let mut contacts = self
            .slots
            .iter()
            .filter(|slot| slot.id >= 0)
            .map(|slot| (slot.id, self.position(slot)));
        let current = [contacts.next(), contacts.next()];
        if self.wait_for_release {
            self.wait_for_release = current[0].is_some();
            return None;
        }
        self.gesture.report(current)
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
            if self.dropped {
                if (kind, code) == (0, SYN_REPORT) {
                    self.sync_slots()?;
                    self.dropped = false;
                    self.wait_for_release = self.slots.iter().any(|slot| slot.id >= 0);
                }
                continue;
            }
            match (kind, code) {
                (3, MT_SLOT) => self.slot = value as usize,
                (3, TRACKING_ID | MT_X | MT_Y) => {
                    if let Some(slot) = self.slots.get_mut(self.slot) {
                        match code {
                            TRACKING_ID => slot.id = value,
                            MT_X => slot.x = value,
                            _ => slot.y = value,
                        }
                    }
                }
                (0, SYN_REPORT) => {
                    if let Some(touch) = self.report() {
                        return Ok(Some(touch));
                    }
                }
                (0, SYN_DROPPED) => {
                    self.dropped = true;
                    self.gesture = Gesture::default();
                    return Ok(Some(Touch::Cancel));
                }
                _ => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn either_slot_can_start_a_drag_and_a_pinch_never_ends_in_a_tap() {
        let mut gesture = Gesture::default();
        let left = Some((1, (200, 500)));
        let right = Some((2, (440, 500)));
        assert_eq!(gesture.report([right, None]), Some(Touch::Down(440, 500)));
        assert_eq!(
            gesture.report([left, right]),
            Some(Touch::Pinch {
                from: [(200, 500), (440, 500)],
                to: [(200, 500), (440, 500)]
            })
        );
        assert_eq!(
            gesture.report([left, Some((2, (540, 500)))]),
            Some(Touch::Pinch {
                from: [(200, 500), (440, 500)],
                to: [(200, 500), (540, 500)]
            })
        );
        assert_eq!(gesture.report([right, None]), None);
        assert_eq!(gesture.report([None, None]), Some(Touch::Cancel));
        assert_eq!(gesture.report([left, None]), Some(Touch::Down(200, 500)));
        assert_eq!(
            gesture.report([Some((1, (80, 470))), None]),
            Some(Touch::Move(80, 470))
        );
        assert_eq!(gesture.report([None, None]), Some(Touch::Up(80, 470)));
    }
}
