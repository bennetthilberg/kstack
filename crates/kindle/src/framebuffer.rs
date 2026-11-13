use std::{
    fs::{self, File, OpenOptions},
    io,
    os::fd::AsRawFd,
    path::Path,
    ptr::NonNull,
    slice,
};

const GET_VAR: libc::Ioctl = 0x4600;
const PUT_VAR: libc::Ioctl = 0x4601;
const SEND_UPDATE: libc::Ioctl = 0x4060_462e;
const SET_FLAGS: libc::Ioctl = 0x4004_463b;
const GET_FLAGS: libc::Ioctl = 0xc004_463c_u32 as libc::Ioctl;
const FAST_FLAG: u32 = 0x8000_0000;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct VarInfo {
    width: u32,
    height: u32,
    virtual_width: u32,
    virtual_height: u32,
    x_offset: u32,
    y_offset: u32,
    depth: u32,
    grey: u32,
    color_fields: [[u32; 3]; 4],
    nonstandard: u32,
    activate: u32,
    height_mm: u32,
    width_mm: u32,
    timings: [u32; 10],
    rotation: u32,
    color_space: u32,
    reserved: [u32; 4],
}

#[repr(C)]
#[derive(Default)]
struct Update {
    top: u32,
    left: u32,
    width: u32,
    height: u32,
    waveform: u32,
    mode: u32,
    marker: u32,
    temperature: i32,
    flags: u32,
    dither_mode: i32,
    quant_bit: i32,
    alternate_buffer: [u32; 7],
    swipe: [u32; 2],
    history_bw: u32,
    history_grey: u32,
    timestamp_pxp: u32,
    timestamp_epdc: u32,
}

const _: () = assert!(size_of::<VarInfo>() == 160);
const _: () = assert!(size_of::<Update>() == 96);

pub fn ioctl<T>(file: &File, request: libc::Ioctl, value: &mut T) -> io::Result<()> {
    // The caller supplies the argument type required by this kernel request.
    let result = unsafe { libc::ioctl(file.as_raw_fd(), request, value as *mut T) };
    if result == -1 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

fn open() -> io::Result<File> {
    OpenOptions::new().read(true).write(true).open("/dev/fb0")
}

fn var(file: &File) -> io::Result<VarInfo> {
    let mut info = VarInfo::default();
    ioctl(file, GET_VAR, &mut info)?;
    Ok(info)
}

fn set_grey(file: &File, grey: u32) -> io::Result<()> {
    let mut info = var(file)?;
    if info.grey != grey {
        info.grey = grey;
        info.activate = 0;
        ioctl(file, PUT_VAR, &mut info)?;
        if var(file)?.grey != grey {
            return Err(io::Error::other(
                "The framebuffer did not keep the grayscale mode.",
            ));
        }
    }
    Ok(())
}

fn read_fast_mode(file: &File) -> io::Result<bool> {
    let mut flags = FAST_FLAG;
    ioctl(file, GET_FLAGS, &mut flags)?;
    Ok(flags & 1 != 0)
}

fn set_fast_mode(file: &File, enabled: bool) -> io::Result<()> {
    ioctl(file, SET_FLAGS, &mut (FAST_FLAG | u32::from(enabled)))
}

pub fn restore(path: &Path) -> io::Result<()> {
    let original = match fs::read_to_string(path) {
        Ok(original) => original,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error),
    };
    let mut fields = original.split_whitespace();
    let grey = fields
        .next()
        .and_then(|field| field.parse().ok())
        .ok_or_else(|| io::Error::other("The saved grayscale mode is missing."))?;
    let file = open()?;
    let grey_result = set_grey(&file, grey);
    let fast_result = match fields.next() {
        Some("0") => set_fast_mode(&file, false),
        Some("1") => set_fast_mode(&file, true),
        _ => Ok(()),
    };
    grey_result.and(fast_result)
}

pub fn release(path: &Path) -> io::Result<()> {
    restore(path)?;
    match fs::remove_file(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

pub fn report() -> io::Result<()> {
    let file = open()?;
    let info = var(&file)?;
    println!(
        "fb0={}x{}, virtual={}x{}, offset={},{}; depth={}, grayscale={}, rotation={}; fast={:?}",
        info.width,
        info.height,
        info.virtual_width,
        info.virtual_height,
        info.x_offset,
        info.y_offset,
        info.depth,
        info.grey,
        info.rotation,
        read_fast_mode(&file)
    );
    Ok(())
}

#[derive(Clone, Copy)]
pub struct Rect {
    pub x: usize,
    pub y: usize,
    pub w: usize,
    pub h: usize,
}

impl Rect {
    pub fn contains(self, x: usize, y: usize) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }
}

pub struct Framebuffer {
    file: File,
    pixels: NonNull<u8>,
    len: usize,
    stride: usize,
    offset: usize,
    marker: u32,
    pub width: usize,
    pub height: usize,
    pub rotation: u32,
}

impl Framebuffer {
    pub fn open(state: &Path) -> io::Result<Self> {
        let file = open()?;
        let info = var(&file)?;
        let stride: usize = fs::read_to_string("/sys/class/graphics/fb0/stride")?
            .trim()
            .parse()
            .map_err(io::Error::other)?;
        if info.depth != 8
            || info.width == 0
            || info.height == 0
            || info.x_offset + info.width > stride as u32
            || info.y_offset + info.height > info.virtual_height
        {
            return Err(io::Error::other("The framebuffer layout is not supported."));
        }
        let len = stride * info.virtual_height as usize;
        let offset = stride * info.y_offset as usize + info.x_offset as usize;
        let pointer = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                0,
            )
        };
        if pointer == libc::MAP_FAILED {
            return Err(io::Error::last_os_error());
        }
        let pixels = NonNull::new(pointer.cast()).expect("mmap returned a null address");
        let mut frame = Self {
            file,
            pixels,
            len,
            stride,
            offset,
            marker: std::process::id() * 4096,
            width: info.width as usize,
            height: info.height as usize,
            rotation: info.rotation,
        };
        frame.take_over(state)?;
        Ok(frame)
    }

    pub fn take_over(&mut self, state: &Path) -> io::Result<()> {
        let info = var(&self.file)?;
        if info.depth != 8
            || info.width as usize != self.width
            || info.height as usize != self.height
            || info.rotation != self.rotation
            || (info.x_offset + info.width) as usize > self.stride
            || (info.y_offset + info.height) as usize > self.len / self.stride
        {
            return Err(io::Error::other(
                "The Kindle changed the framebuffer layout.",
            ));
        }
        self.offset = self.stride * info.y_offset as usize + info.x_offset as usize;
        let fast = read_fast_mode(&self.file).ok();
        let saved_fast = fast.map_or("-", |on| if on { "1" } else { "0" });
        let temporary = state.with_extension("next");
        fs::write(&temporary, format!("{} {saved_fast}\n", info.grey))?;
        fs::rename(temporary, state)?;
        if fast.is_some() {
            set_fast_mode(&self.file, true)?;
        }
        Ok(())
    }

    pub fn night(&self, enabled: bool) -> io::Result<()> {
        set_grey(&self.file, if enabled { 2 } else { 1 })
    }

    pub fn inverted(&self) -> io::Result<bool> {
        Ok(var(&self.file)?.grey == 2)
    }

    pub fn draw(&mut self, frame: &[u8], rect: Rect, waveform: u32, full: bool) -> io::Result<()> {
        self.update(frame, rect, waveform, full, None)
    }

    pub fn highlight_row(
        &mut self,
        frame: &[u8],
        rect: Rect,
        night: bool,
        software_dark: bool,
    ) -> io::Result<()> {
        let tint = if software_dark { 255 } else { 0 };
        self.update(frame, rect, if night { 9 } else { 257 }, night, Some(tint))
    }

    fn update(
        &mut self,
        frame: &[u8],
        rect: Rect,
        waveform: u32,
        full: bool,
        tint: Option<u16>,
    ) -> io::Result<()> {
        assert_eq!(frame.len(), self.width * self.height);
        // The mapping lives for as long as this struct. The program owns the
        // writes while its launcher holds the screen.
        let buffer = unsafe { slice::from_raw_parts_mut(self.pixels.as_ptr(), self.len) };
        let x = rect.x / 16 * 16;
        let y = rect.y / 16 * 16;
        let right = (rect.x + rect.w).next_multiple_of(16).min(self.width);
        let bottom = (rect.y + rect.h).next_multiple_of(16).min(self.height);
        let width = right - x;
        for row in y..bottom {
            let src = row * self.width + x;
            let dst = self.offset + row * self.stride + x;
            buffer[dst..dst + width].copy_from_slice(&frame[src..src + width]);
            if let Some(tint) = tint
                && (rect.y..rect.y + rect.h).contains(&row)
            {
                let left = dst + rect.x - x;
                let end = left + rect.w.min(right - rect.x);
                for pixel in &mut buffer[left..end] {
                    *pixel = ((u16::from(*pixel) * 14 + tint + 7) / 15) as u8;
                }
            }
        }
        self.marker = self.marker.wrapping_add(1).max(1);
        let mut update = Update {
            left: x as u32,
            top: y as u32,
            width: width as u32,
            height: (bottom - y) as u32,
            waveform,
            mode: u32::from(full),
            marker: self.marker,
            temperature: 0x1000,
            flags: if waveform == 1 { 2 } else { 0 },
            history_bw: if waveform == 4 { 4 } else { 1 },
            history_grey: if waveform == 4 { 4 } else { 2 },
            ..Update::default()
        };
        ioctl(&self.file, SEND_UPDATE, &mut update)
    }
}

impl Drop for Framebuffer {
    fn drop(&mut self) {
        unsafe { libc::munmap(self.pixels.as_ptr().cast(), self.len) };
    }
}
