#[cfg(target_os = "linux")]
mod framebuffer;
#[cfg(target_os = "linux")]
mod ink;
#[cfg(target_os = "linux")]
mod input;

#[cfg(target_os = "linux")]
fn main() -> std::process::ExitCode {
    if let Err(error) = ink::run() {
        eprintln!("{error}");
        return std::process::ExitCode::FAILURE;
    }
    std::process::ExitCode::SUCCESS
}

#[cfg(not(target_os = "linux"))]
fn main() {
    eprintln!("Run the ink probe on the Kindle.");
}
