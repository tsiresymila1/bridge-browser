# bridge-browser

Kiosk web browser (Rust, [wry](https://github.com/tauri-apps/wry) + tao) with a built-in device bridge.
Any page it shows — a local page or a remote `https://` site — gets a JavaScript API for the machine's devices,
carried over the webview's IPC channel (no local HTTP port, no CORS, no mixed content).

| API | What it does |
|---|---|
| `WebThermalPrinter` | List USB / Bluetooth (Linux) ESC/POS printers, print JSON receipts, print over the network; `OnPrinterFound` event on hotplug |
| `WebSerial` | List, write and listen to USB-serial adapters (Linux, macOS) |
| `WebFS` | Read / write / list files in a sandbox folder; native file picker |
| `WebCamera` | `takePicture()` (webcam preview) and `pickPhoto()` (native picker) |
| `WebSetting.clearAllCache()` | Clear cookies, cache and storage |

The API is compatible with `window.flutter_inappwebview.callHandler(...)`, so pages written for a Flutter
InAppWebView host work unchanged.

## Run

```
bridge-browser [URL] [--kiosk]
```

- `URL` defaults to `URL=` in `$KIOSK_CONF` (`/etc/kiosk/kiosk.conf`), else the built-in test page.
- `--kiosk`: borderless full screen.
- Only pages of the start URL's origin may use the bridge. Add more with `BRIDGE_ORIGINS=https://a.example,https://b.example`.
- Files live in `<data dir>/bridge-browser/files` (override with `BRIDGE_FILES_ROOT`); `..` is refused.
- When the site's server cannot be reached, an offline page is shown and the site reloads by itself once it is back.

## Downloads

Each `v*` tag builds Linux (x86_64, arm64, armhf), Windows (x86_64) and macOS (arm64) binaries and attaches them to
the GitHub release.

Linux needs WebKitGTK 4.1 at runtime: `sudo apt install libwebkit2gtk-4.1-0`. Windows needs the WebView2 runtime
(preinstalled on Windows 10/11). USB printers on Windows need the WinUSB driver (e.g. via Zadig).

## Build

```
cargo build --release   # Linux: apt install libwebkit2gtk-4.1-dev libgtk-3-dev libudev-dev
```
