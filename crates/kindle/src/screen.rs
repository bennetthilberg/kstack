use std::{error::Error, thread, time::Duration};
use x11rb::{
    COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT, NONE,
    connection::{Connection, RequestConnection},
    errors::ReplyError,
    image::{BitsPerPixel, Image},
    protocol::{
        shape::{self, ConnectionExt as _, SK, SO},
        xproto::{
            self, AtomEnum, ClipOrdering, ConfigureWindowAux, ConnectionExt, CreateGCAux,
            CreateWindowAux, Gcontext, MapState, Pixmap, StackMode, VisualClass, Window,
            WindowClass,
        },
        xtest::{self, ConnectionExt as _},
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub(crate) struct ScreenCover {
    connection: RustConnection,
    screen: usize,
    root: Window,
    window: Window,
    width: i16,
    height: i16,
    backdrop: Option<Backdrop>,
}

struct Backdrop {
    window: Window,
    pixmap: Pixmap,
    gc: Gcontext,
}

#[derive(Clone, Copy)]
pub(crate) struct SettingsWindow {
    pub id: Window,
    pub quick: bool,
}

impl ScreenCover {
    pub(crate) fn new() -> Result<Self> {
        let (connection, index) = x11rb::connect(None)?;
        let screen = &connection.setup().roots[index];
        let window = connection.generate_id()?;
        // Clip stock X11 draws beneath us without painting a background.
        // kstack still writes its pixels straight to the framebuffer.
        connection
            .create_window(
                COPY_DEPTH_FROM_PARENT,
                window,
                screen.root,
                0,
                0,
                screen.width_in_pixels,
                screen.height_in_pixels,
                0,
                WindowClass::INPUT_OUTPUT,
                COPY_FROM_PARENT,
                &CreateWindowAux::new()
                    .background_pixmap(NONE)
                    .override_redirect(1),
            )?
            .check()?;
        connection
            .change_property8(
                x11rb::protocol::xproto::PropMode::REPLACE,
                window,
                AtomEnum::WM_NAME,
                AtomEnum::STRING,
                b"kstack",
            )?
            .check()?;
        Ok(Self {
            screen: index,
            root: screen.root,
            window,
            width: screen.width_in_pixels as i16,
            height: screen.height_in_pixels as i16,
            backdrop: None,
            connection,
        })
    }

    pub(crate) fn show(&self) -> Result<()> {
        self.connection
            .configure_window(
                self.window,
                &ConfigureWindowAux::new().stack_mode(StackMode::ABOVE),
            )?
            .check()?;
        self.connection.map_window(self.window)?.check()?;
        Ok(())
    }

    pub(crate) fn hide(&self) -> Result<()> {
        self.connection.unmap_window(self.window)?.check()?;
        Ok(())
    }

    pub(crate) fn supports_quick_settings(&self) -> bool {
        self.connection
            .extension_information(xtest::X11_EXTENSION_NAME)
            .is_ok_and(|extension| extension.is_some())
    }

    pub(crate) fn open_quick_settings(&self) -> Result<()> {
        // The Kindle window manager opens its panel for a swipe from the top.
        // Use the X11 pointer while the Kindle owns the physical touchscreen.
        let x = self.width / 2;
        let start = 10;
        let end = self.height * 3 / 10;
        let pointer = |kind, button, y| -> Result<()> {
            self.connection
                .xtest_fake_input(kind, button, 0, self.root, x, y, 0)?
                .check()?;
            Ok(())
        };
        pointer(xproto::MOTION_NOTIFY_EVENT, 0, start)?;
        pointer(xproto::BUTTON_PRESS_EVENT, 1, start)?;
        let swipe = (|| {
            for step in 1..=6 {
                thread::sleep(Duration::from_millis(20));
                pointer(
                    xproto::MOTION_NOTIFY_EVENT,
                    0,
                    start + (end - start) * step / 6,
                )?;
            }
            Ok(())
        })();
        swipe.and(pointer(xproto::BUTTON_RELEASE_EVENT, 1, end))
    }

    fn visible_window(&self, matches: impl Fn(&str) -> bool) -> Result<Option<(Window, String)>> {
        let children = self.connection.query_tree(self.root)?.reply()?.children;
        for window in children.into_iter().rev() {
            let name = self
                .connection
                .get_property(false, window, AtomEnum::WM_NAME, AtomEnum::STRING, 0, 96)?
                .reply();
            let Ok(name) = name else { continue };
            let name = String::from_utf8_lossy(&name.value);
            if matches(&name) && self.is_visible(window)? {
                return Ok(Some((window, name.into_owned())));
            }
        }
        Ok(None)
    }

    pub(crate) fn settings_window(&self) -> Result<Option<SettingsWindow>> {
        Ok(self
            .visible_window(|name| {
                name.contains("APPID:KPP-QUICK-SETTINGS")
                    || name.contains("APPID:KPP-SETTINGS")
                    || name.contains("A:QuickActionsWindow")
            })?
            .map(|(id, name)| SettingsWindow {
                id,
                quick: !name.contains("APPID:KPP-SETTINGS"),
            }))
    }

    pub(crate) fn paint_backdrop(&mut self, pixels: &[u8], invert: bool) -> Result<()> {
        let setup = self.connection.setup();
        let screen = &setup.roots[self.screen];
        let width = screen.width_in_pixels;
        let height = screen.height_in_pixels;
        let gray = screen.allowed_depths.iter().any(|depth| {
            depth.depth == 8
                && depth.visuals.iter().any(|visual| {
                    visual.visual_id == screen.root_visual
                        && visual.class == VisualClass::STATIC_GRAY
                })
        });
        if !gray || pixels.len() != usize::from(width) * usize::from(height) {
            return Err("The Kindle X11 display does not match the reader frame.".into());
        }
        let mut image = Image::allocate_native(width, height, 8, setup)?;
        if image.bits_per_pixel() != BitsPerPixel::B8 {
            return Err("The Kindle X11 display does not use 8-bit pixels.".into());
        }
        let stride = image.data().len() / usize::from(height);
        for (dst, src) in image
            .data_mut()
            .chunks_exact_mut(stride)
            .zip(pixels.chunks_exact(usize::from(width)))
        {
            let dst = &mut dst[..src.len()];
            if invert {
                for (dst, src) in dst.iter_mut().zip(src) {
                    *dst = 255 - src;
                }
            } else {
                dst.copy_from_slice(src);
            }
        }

        if self.backdrop.is_none() {
            self.backdrop = Some(self.create_backdrop(width, height)?);
        }
        let backdrop = self.backdrop.as_ref().expect("backdrop created");
        for request in image.put(&self.connection, backdrop.pixmap, backdrop.gc, 0, 0)? {
            request.check()?;
        }
        self.connection
            .clear_area(false, backdrop.window, 0, 0, 0, 0)?
            .check()?;
        Ok(())
    }

    fn create_backdrop(&self, width: u16, height: u16) -> Result<Backdrop> {
        let conn = &self.connection;
        if conn
            .extension_information(shape::X11_EXTENSION_NAME)?
            .is_none()
        {
            return Err("The Kindle X11 display cannot make the backdrop click through.".into());
        }
        let pixmap = conn.generate_id()?;
        let gc = conn.generate_id()?;
        let window = conn.generate_id()?;
        conn.create_pixmap(8, pixmap, self.root, width, height)?
            .check()?;
        let result = (|| {
            conn.create_gc(gc, pixmap, &CreateGCAux::new())?.check()?;
            conn.create_window(
                8,
                window,
                self.root,
                0,
                0,
                width,
                height,
                0,
                WindowClass::INPUT_OUTPUT,
                COPY_FROM_PARENT,
                &CreateWindowAux::new()
                    .background_pixmap(pixmap)
                    .override_redirect(1),
            )?
            .check()?;
            conn.change_property8(
                xproto::PropMode::REPLACE,
                window,
                AtomEnum::WM_NAME,
                AtomEnum::STRING,
                b"kstack article backdrop",
            )?
            .check()?;
            conn.shape_rectangles(
                SO::SET,
                SK::INPUT,
                ClipOrdering::UNSORTED,
                window,
                0,
                0,
                &[],
            )?
            .check()?;
            Ok(Backdrop { window, pixmap, gc })
        })();
        if result.is_err() {
            let _ = conn.destroy_window(window);
            let _ = conn.free_gc(gc);
            let _ = conn.free_pixmap(pixmap);
        }
        result
    }

    pub(crate) fn show_backdrop(&self, panel: Window) -> Result<()> {
        if let Some(backdrop) = &self.backdrop {
            self.connection
                .configure_window(
                    backdrop.window,
                    &ConfigureWindowAux::new()
                        .sibling(panel)
                        .stack_mode(StackMode::BELOW),
                )?
                .check()?;
            self.connection.map_window(backdrop.window)?.check()?;
        }
        Ok(())
    }

    pub(crate) fn hide_backdrop(&self) {
        if let Some(backdrop) = &self.backdrop
            && let Ok(request) = self.connection.unmap_window(backdrop.window)
        {
            let _ = request.check();
        }
    }

    pub(crate) fn is_visible(&self, window: Window) -> Result<bool> {
        match self.connection.get_window_attributes(window)?.reply() {
            Ok(attrs) => Ok(attrs.map_state == MapState::VIEWABLE),
            Err(ReplyError::X11Error(_)) => Ok(false),
            Err(error) => Err(error.into()),
        }
    }
}
