use std::error::Error;
use x11rb::{
    COPY_DEPTH_FROM_PARENT, COPY_FROM_PARENT, NONE,
    connection::Connection,
    protocol::xproto::{
        AtomEnum, ConfigureWindowAux, ConnectionExt, CreateWindowAux, StackMode, Window,
        WindowClass,
    },
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub(crate) struct ScreenCover {
    connection: RustConnection,
    window: Window,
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
        Ok(Self { connection, window })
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
}
