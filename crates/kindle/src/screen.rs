use std::{error::Error, thread, time::Duration};
use x11rb::{
    COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT, NONE,
    connection::{Connection, RequestConnection},
    errors::ReplyError,
    protocol::{
        xproto::{
            self, AtomEnum, ConfigureWindowAux, ConnectionExt, CreateWindowAux, MapState,
            StackMode, Window, WindowClass,
        },
        xtest::{self, ConnectionExt as _},
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub(crate) struct ScreenCover {
    connection: RustConnection,
    root: Window,
    window: Window,
    width: i16,
    height: i16,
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
            root: screen.root,
            window,
            width: screen.width_in_pixels as i16,
            height: screen.height_in_pixels as i16,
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

    pub(crate) fn settings_window(&self) -> Result<Option<Window>> {
        let children = self.connection.query_tree(self.root)?.reply()?.children;
        for window in children.into_iter().rev() {
            let name = self
                .connection
                .get_property(false, window, AtomEnum::WM_NAME, AtomEnum::STRING, 0, 96)?
                .reply();
            let Ok(name) = name else { continue };
            let name = String::from_utf8_lossy(&name.value);
            if (name.contains("APPID:KPP-QUICK-SETTINGS")
                || name.contains("APPID:KPP-SETTINGS")
                || name.contains("A:QuickActionsWindow"))
                && self.is_visible(window)?
            {
                return Ok(Some(window));
            }
        }
        Ok(None)
    }

    pub(crate) fn is_visible(&self, window: Window) -> Result<bool> {
        match self.connection.get_window_attributes(window)?.reply() {
            Ok(attrs) => Ok(attrs.map_state == MapState::VIEWABLE),
            Err(ReplyError::X11Error(_)) => Ok(false),
            Err(error) => Err(error.into()),
        }
    }
}
