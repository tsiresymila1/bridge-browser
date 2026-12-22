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
bridge-browser [URL] [--kiosk]   # or start it from the app menu / Applications / Start menu
```

- Start page: the `URL` argument, else `url` in `config.json`, else `URL=` in `$KIOSK_CONF`, else the built-in test page.
- Settings file: `config.json` in the app data folder (`~/Library/Application Support/bridge-browser`,
  `~/.local/share/bridge-browser`, `%APPDATA%\bridge-browser`); override with `BRIDGE_CONFIG`. Keys: `url`, `origins`, `filesRoot`.
- Dev mode: set `BRIDGE_DEV=1` in the environment. Every page then shows a floating ⚙ button that opens the native
  settings window (start page, allowed origins, files folder). Without it, neither the button nor the window exists.
- Opens maximized to the screen's work area. `--kiosk`: full screen, no title bar.
- The title bar follows the system light/dark setting.
- Only pages of the start URL's origin may use the bridge. Add more with `BRIDGE_ORIGINS=https://a.example,https://b.example`.
- Files live in `<data dir>/bridge-browser/files` (override with `BRIDGE_FILES_ROOT`); `..` is refused.
- When the site's server cannot be reached, an offline page is shown and the site reloads by itself once it is back.

## Install

Download from the [Releases](https://github.com/tsiresymila1/bridge-browser/releases) page:

| System | File | Notes |
|---|---|---|
| Windows 10/11 (x64) | `BridgeBrowser-x.y.z-windows-x64-setup.exe` | Installs to Program Files with Start menu shortcut. WebView2 is preinstalled. USB printers need the WinUSB driver (e.g. via Zadig). |
| macOS (Apple silicon) | `BridgeBrowser-x.y.z-macos-arm64.dmg` | Drag the app to Applications. Not notarized: first launch needs right-click → Open. |
| Debian / Ubuntu (amd64, arm64) | `bridge-browser_x.y.z_<arch>.deb` | `sudo apt install ./bridge-browser_*.deb` (pulls WebKitGTK 4.1). |
| Debian 12 armhf (tablets) | `bridge-browser_x.y.z_armhf.deb` | Same, on armhf. |

On Linux, the `.deb` installs a udev rule so the desktop user can open USB printers and serial adapters without root.

## Build

```
cargo build --release   # Linux: apt install libwebkit2gtk-4.1-dev libgtk-3-dev libudev-dev
```

Packages are built by `packaging/` (`make-macos.sh`, `make-deb.sh`, `windows.iss`) from the workflow in `.github/workflows/release.yml`. Publish with a tag: `git tag v0.2.0 && git push origin v0.2.0`.
