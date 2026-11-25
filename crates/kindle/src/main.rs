#[cfg(target_os = "linux")]
mod framebuffer;
#[cfg(target_os = "linux")]
mod ink;
#[cfg(target_os = "linux")]
mod input;
#[cfg(target_os = "linux")]
mod live;
#[cfg(target_os = "linux")]
mod local;
#[cfg(target_os = "linux")]
mod photo_detail;
#[cfg(target_os = "linux")]
mod reader;
#[cfg(target_os = "linux")]
mod screen;

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let result = match args.as_slice() {
        [mode, framebuffer] if mode == "--reader" || mode == "--live" => {
            reader::run(std::path::Path::new(framebuffer), mode == "--live")
        }
        _ => ink::run(),
    };
    if let Err(error) = result {
        eprintln!("{error}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("Run the ink probe on the Kindle.");
}
