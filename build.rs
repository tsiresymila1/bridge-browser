// Windows: embed the app icon in the .exe (shortcuts and the taskbar use it).
#[cfg(windows)]
fn main() {
    winres::WindowsResource::new().set_icon("assets/icon.ico").compile().expect("embed icon");
}
#[cfg(not(windows))]
fn main() {}
