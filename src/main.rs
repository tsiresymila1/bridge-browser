#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")] // no console window in release
//! Kiosk browser with the bridge built in: any page it shows (local or remote https) gets the same JS API as in the
//! Flutter InAppWebView app (window.flutter_inappwebview.callHandler, WebThermalPrinter, WebSerial, WebFS, WebCamera,
//! WebSetting), served over the webview's IPC channel instead of HTTP: no local port, no CORS, no mixed content.
//!
//!   bridge-browser [URL] [--kiosk]
//! Start page: URL argument, else "url" in config.json (see config.rs), else the built-in test page.
//! Only pages of the start page's origin (plus the saved origins, and BRIDGE_ORIGINS) may call the bridge.
//! BRIDGE_DEV=1 turns on dev mode: a floating button in every page opens the native settings window.
//! When the server cannot be reached, the built-in offline page is shown and retries by itself.
mod config;
mod logfile;

use bridge::{escpos, files, printer_call, serial_call, transport, PrinterWatch};
use serde_json::{json, Value};
use std::{
    borrow::Cow,
    collections::HashSet,
    path::PathBuf,
    sync::{atomic::{AtomicU64, Ordering}, mpsc, Mutex},
    time::Duration,
};
use tao::{
    dpi::LogicalSize,
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy, EventLoopWindowTarget},
    window::{Fullscreen, Icon, Window, WindowBuilder},
};
use wry::{http::{Request, Response}, PermissionKind, PermissionResponse, WebView, WebViewBuilder};

const SHIM: &str = include_str!("../assets/shim.js");
const JS_BRIDGE: &str = include_str!("../assets/js_bridge.js");
const TEST_PAGE: &str = include_str!("../assets/test.html");
const OFFLINE_PAGE: &str = include_str!("../assets/offline.html");
const SETTINGS_PAGE: &str = include_str!("../assets/settings.html");
const TEST_URL: &str = "bridge://localhost/";
const OFFLINE_URL: &str = "bridge://localhost/offline";
const SETTINGS_URL: &str = "bridge://localhost/settings";

/// Work for the UI thread: JS for the page or the settings window, a closure needing the page, or a window to open.
enum UserEvent {
    Js(String),
    SettingsJs(String),
    Main(Box<dyn FnOnce(&WebView) + Send>),
    OpenSettings,
}
type Proxy = EventLoopProxy<UserEvent>;

/// Shared by every IPC call. Leaked once at startup, so threads can hold a plain reference.
struct Ctx {
    proxy: Proxy,
    dev: bool,                       // BRIDGE_DEV=1: floating settings button + settings window
    printers: Mutex<Option<String>>, // last printer list sent, replayed to a page that (re)loads
    generation: AtomicU64,           // bumped on every page load: ends the old page's serial listeners
    picked: Mutex<HashSet<String>>,  // files the user chose in a native dialog: readable by WebFS
    origins: Mutex<Vec<String>>,     // origins allowed to use the bridge (changed from the settings window)
    files_root: Mutex<PathBuf>,      // WebFS folder (changed from the settings window)
    config: Mutex<config::Config>,   // settings as saved
}

/// Run `f` on the UI thread (webview calls, native dialogs) and wait for its answer.
fn on_main<T: Send + 'static>(proxy: &Proxy, f: impl FnOnce(&WebView) -> T + Send + 'static) -> Result<T, String> {
    let (tx, rx) = mpsc::channel();
    proxy.send_event(UserEvent::Main(Box::new(move |wv| { let _ = tx.send(f(wv)); }))).map_err(|_| "browser closing")?;
    rx.recv().map_err(|_| "browser closing".into())
}

fn origin_of(url: &str) -> String {
    match url.split_once("://") {
        Some((scheme, rest)) => format!("{scheme}://{}", rest.split(['/', '?', '#']).next().unwrap_or("")),
        None => url.to_string(),
    }
}

/// bridge:// is served as http(s)://bridge.localhost on Windows/Android.
fn is_own_page(url: &str) -> bool {
    ["bridge://localhost", "http://bridge.localhost", "https://bridge.localhost"].contains(&origin_of(url).as_str())
}

fn start_url(cfg: &config::Config) -> String {
    std::env::args().skip(1).find(|a| !a.starts_with("--"))
        .or_else(|| (!cfg.url.is_empty()).then(|| cfg.url.clone()))
        .or_else(|| {
            let conf = std::env::var("KIOSK_CONF").unwrap_or_else(|_| "/etc/kiosk/kiosk.conf".into());
            std::fs::read_to_string(conf).ok()?.lines()
                .find_map(|l| l.strip_prefix("URL=").map(|u| u.trim().trim_matches(['"', '\'']).to_string()))
        })
        .unwrap_or_else(|| TEST_URL.into())
}

/// Origins allowed to call the bridge: the saved ones, the start page's origin, BRIDGE_ORIGINS (comma list).
fn effective_origins(url: &str, saved: &[String]) -> Vec<String> {
    let mut v: Vec<String> = saved.iter().map(|s| s.trim()).filter(|s| !s.is_empty()).map(origin_of).collect();
    if !url.is_empty() { v.push(origin_of(url)); }
    v.extend(std::env::var("BRIDGE_ORIGINS").unwrap_or_default().split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()));
    v.sort();
    v.dedup();
    v
}

fn valid_url(u: &str) -> bool {
    u.is_empty() || ["http://", "https://", "bridge://"].iter().any(|scheme| u.starts_with(scheme))
}

fn app_icon() -> Option<Icon> {
    let img = image::load_from_memory(include_bytes!("../assets/icon.png")).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    Icon::from_rgba(img.into_raw(), w, h).ok()
}

/// Offline = no DNS / no TCP connection. Any HTTP answer, even an error status or a TLS problem, means the server is
/// there and the page's own error is more useful than ours.
fn reachable(url: &str) -> bool {
    match ureq::head(url).timeout(Duration::from_secs(6)).call() {
        Err(ureq::Error::Transport(t)) => !matches!(t.kind(), ureq::ErrorKind::Dns | ureq::ErrorKind::ConnectionFailed | ureq::ErrorKind::Io),
        _ => true,
    }
}

fn offline_page() -> String {
    // probe through the bridge: a fetch() from bridge:// to the site would be cross-origin / mixed content
    let page = OFFLINE_PAGE.replace(
        r#"fetch(url, { mode: "no-cors", cache: "no-store" }).then(go).catch(function () {});"#,
        r#"window.flutter_inappwebview.callHandler("__probe", { url: url }).then(function (ok) { if (ok) go(); }, function () {});"#,
    );
    debug_assert!(page.contains("__probe"), "offline.html changed: update the probe replacement");
    page
}

fn data_url(bytes: &[u8], mime: &str) -> String {
    use base64::Engine;
    format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
}

fn mime_of(name: &str) -> String {
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "jpg" | "jpeg" => "image/jpeg".into(),
        "png" | "gif" | "webp" | "bmp" => format!("image/{ext}"),
        "pdf" | "json" | "zip" => format!("application/{ext}"),
        "txt" | "csv" | "html" => format!("text/{}", if ext == "txt" { "plain" } else { &ext }),
        _ => "application/octet-stream".into(),
    }
}

/// Native "open file" dialog (UI thread). Returns {path, name, type, size} (+ base64 data URL for photos).
fn pick(ctx: &Ctx, title: Option<String>, image: bool) -> Result<Value, String> {
    let path = on_main(&ctx.proxy, move |_| {
        let mut d = rfd::FileDialog::new();
        if let Some(t) = title { d = d.set_title(t); }
        if image { d = d.add_filter("Images", &["jpg", "jpeg", "png", "gif", "webp", "bmp"]); }
        d.pick_file()
    })?;
    let Some(path) = path else { return Ok(Value::Null) }; // cancelled
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let (p, mime) = (path.to_string_lossy().into_owned(), mime_of(&name));
    ctx.picked.lock().unwrap().insert(p.clone());
    let size = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    let mut v = json!({"path": p, "name": name, "type": mime, "size": size});
    if image { v["base64"] = json!(data_url(&std::fs::read(&path).map_err(|e| e.to_string())?, &mime)); }
    Ok(v)
}

fn emit(proxy: &Proxy, event: &str, data: &Value) {
    let _ = proxy.send_event(UserEvent::Js(format!("window.__bridge && window.__bridge.emit({}, {data})", json!(event))));
}

/// One IPC message from the page: {id, name, payload}. Runs off the UI thread; the answer goes back as JS.
fn handle(msg: &str, ctx: &'static Ctx) {
    let Ok(m) = serde_json::from_str::<Value>(msg) else { return };
    let (id, name, payload) = (m["id"].as_u64().unwrap_or(0), m["name"].as_str().unwrap_or(""), &m["payload"]);
    let args = &payload["args"];
    let result = match name {
        // page (re)loaded: stop the old page's serial listeners, resend the current printer list
        "__ready" => {
            ctx.generation.fetch_add(1, Ordering::SeqCst);
            if let Some(list) = ctx.printers.lock().unwrap().clone() {
                emit(&ctx.proxy, "OnPrinterFound", &serde_json::from_str(&list).unwrap_or(Value::Null));
            }
            return;
        }
        "__probe" => Ok(json!(args.get("url").or(payload.get("url")).and_then(Value::as_str).is_some_and(reachable))),
        "Printer" if matches!(payload["method"].as_str(), Some("printDefault" | "getDefault" | "setDefault")) => printer_default(payload, ctx),
        "Printer" => printer_call(payload),
        "Serial" if payload["method"] == "listen" => serial_listen(id, payload, ctx),
        "Serial" => serial_call(payload),
        "File" if payload["method"] == "pick" => pick(ctx, args["title"].as_str().map(String::from), false),
        "File" => {
            let root = ctx.files_root.lock().unwrap().clone();
            files::file_call(&root, &ctx.picked.lock().unwrap(), payload)
        }
        "Camera" => match payload["method"].as_str().unwrap_or("") {
            "pickPhoto" => pick(ctx, None, true),
            // takePicture is done in the page (getUserMedia overlay, see browser-shim.js); never reaches here
            m => Err(format!("unknown method {m}")),
        },
        "clearAllCache" => on_main(&ctx.proxy, |wv| wv.clear_all_browsing_data().map_err(|e| e.to_string())).and_then(|r| r).map(|_| json!(true)),
        "clearClientCertPreferences" => Ok(Value::Null),
        "handlerFoo" => Ok(json!({"bar": "bar_value", "baz": "baz_value"})), // Flutter app's test handler
        // dev mode only: the floating button in the page asks for the settings window
        "__openSettings" if ctx.dev => ctx.proxy.send_event(UserEvent::OpenSettings).map(|_| Value::Null).map_err(|_| "browser closing".into()),
        "__openSettings" => Err("settings are only available in dev mode (BRIDGE_DEV=1)".into()),
        n => Err(format!("{n} is not available in this browser")),
    };
    let (ok, v) = match result { Ok(v) => (true, v), Err(e) => (false, json!(e)) };
    let _ = ctx.proxy.send_event(UserEvent::Js(format!("window.__bridge.resolve({id}, {ok}, {v})")));
}

/// Settings window calls: {id, name: "Settings", payload: {method: "get" | "save", args}}.
fn settings_handle(msg: &str, ctx: &'static Ctx) {
    let Ok(m) = serde_json::from_str::<Value>(msg) else { return };
    let id = m["id"].as_u64().unwrap_or(0);
    let (ok, v) = match settings_call(&m["payload"], ctx) { Ok(v) => (true, v), Err(e) => (false, json!(e)) };
    let _ = ctx.proxy.send_event(UserEvent::SettingsJs(format!("window.__bridge.resolve({id}, {ok}, {v})")));
}

fn settings_call(p: &Value, ctx: &'static Ctx) -> Result<Value, String> {
    match p["method"].as_str().unwrap_or("") {
        "get" => {
            let cfg = ctx.config.lock().unwrap().clone();
            Ok(json!({
                "url": cfg.url, "origins": cfg.origins, "filesRoot": cfg.files_root,
                "configPath": config::path().display().to_string(),
                "defaultFilesRoot": files::default_root().display().to_string(),
                "printer": cfg.printer,
            }))
        }
        "printers" => Ok(Value::Array(transport::list())),
        "testPrinter" => {
            let printer = ctx.config.lock().unwrap().printer.clone();
            print_to(&printer, &escpos::parse(TEST_TICKET)?)?;
            Ok(json!(true))
        }
        "save" => {
            let a = &p["args"];
            let url = a["url"].as_str().unwrap_or("").trim().to_string();
            if !valid_url(&url) { return Err("l'adresse doit commencer par http://, https:// ou bridge://".into()); }
            let origins: Vec<String> = a["origins"].as_array()
                .map(|v| v.iter().filter_map(|x| x.as_str()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty()).collect())
                .unwrap_or_default();
            let printer = if a["printer"].is_object() { a["printer"].clone() } else { Value::Null };
            let new = config::Config { url, origins, files_root: a["filesRoot"].as_str().unwrap_or("").trim().to_string(), printer };
            config::save(&new)?;
            *ctx.origins.lock().unwrap() = effective_origins(&new.url, &new.origins);
            *ctx.files_root.lock().unwrap() = if new.files_root.is_empty() { files::default_root() } else { PathBuf::from(&new.files_root) };
            let prev = std::mem::replace(&mut *ctx.config.lock().unwrap(), new.clone());
            let navigate = !new.url.is_empty() && new.url != prev.url;
            if navigate {
                let target = new.url.clone();
                ctx.proxy.send_event(UserEvent::Main(Box::new(move |wv| { let _ = wv.load_url(&target); })))
                    .map_err(|_| "browser closing".to_string())?;
            }
            Ok(json!({"saved": true, "navigated": navigate}))
        }
        m => Err(format!("unknown method {m}")),
    }
}

/// An IPC call that is not allowed: log it and answer the page with an error, so its promise does not hang.
fn refuse(msg: &str, page: &str, to: fn(String) -> UserEvent, proxy: Proxy) {
    let id = serde_json::from_str::<Value>(msg).ok().and_then(|m| m["id"].as_u64()).unwrap_or(0);
    let reason = format!("not allowed from {}: add this origin in the bridge settings", origin_of(page));
    logfile::write(&format!("ipc refused: {reason} ({page})"));
    let _ = proxy.send_event(to(format!("window.__bridge.resolve({id}, false, {})", json!(reason))));
}

/// Sample ticket for the "test" button of the settings window.
const TEST_TICKET: &str = r#"{"commands":[{"type":"text","data":"BRIDGE BROWSER","align":"center","bold":true,"size":2},{"type":"text","data":"Test d'impression","align":"center"},{"type":"feed","lines":1},{"type":"divider"},{"type":"qrcode","data":"bridge-browser","size":5},{"type":"feed","lines":2},{"type":"cut","mode":"partial"}]}"#;

/// Sends bytes to a configured printer: {"type":"usb"|"bluetooth","address"} or {"type":"network","host","port"}.
fn print_to(printer: &Value, bytes: &[u8]) -> Result<(), String> {
    match printer["type"].as_str() {
        Some("usb") | Some("bluetooth") => {
            let addr = printer["address"].as_str().ok_or("printer address missing")?;
            transport::send(addr, bytes)
        }
        Some("network") => {
            let host = printer["host"].as_str().ok_or("printer host missing")?;
            let port = printer["port"].as_u64().unwrap_or(9100) as u16;
            transport::send_network(host, port, bytes)
        }
        _ => Err("no-printer: aucune imprimante par défaut".into()),
    }
}

/// Default printer, used by tickets from pages (X-Printer header or bridge-print block).
fn printer_default(payload: &Value, ctx: &'static Ctx) -> Result<Value, String> {
    match payload["method"].as_str().unwrap_or("") {
        "getDefault" => Ok(ctx.config.lock().unwrap().printer.clone()),
        "setDefault" => {
            let printer = payload["args"]["printer"].clone();
            if !printer.is_object() { return Err("printer must be an object".into()); }
            let mut cfg = ctx.config.lock().unwrap();
            cfg.printer = printer;
            config::save(&cfg)?;
            Ok(json!(true))
        }
        _ => {
            let content = payload["args"]["content"].as_str().ok_or("missing content")?;
            let printer = ctx.config.lock().unwrap().printer.clone();
            print_to(&printer, &escpos::parse(content)?)?;
            Ok(json!(true))
        }
    }
}

/// The "name" and the "payload.method" of an IPC message.
fn call_of(msg: &str) -> (String, Option<String>) {
    let m = serde_json::from_str::<Value>(msg).unwrap_or(Value::Null);
    (m["name"].as_str().unwrap_or("").to_string(), m["payload"]["method"].as_str().map(String::from))
}

fn msg_name(msg: &str) -> String { call_of(msg).0 }

/// Calls any site may make: printing, the printer list and reading the default printer. Changing the default printer
/// (setDefault) and everything else stays limited to the allowed origins: a page must not be able to point the
/// tickets at another address.
fn open_to_all(name: &str, method: Option<&str>) -> bool {
    name == "Printer" && matches!(method, Some("printDefault" | "getDefault" | "get"))
}


/// Pushes "serial" events {id, status} / {id, data: base64} until the page goes away; reopens the port after an unplug.
#[cfg(unix)]
fn serial_listen(id: u64, payload: &Value, ctx: &'static Ctx) -> Result<Value, String> {
    use base64::Engine;
    use bridge::{serial, serial_path};
    let (port, baud) = (payload["args"]["port"].as_str().map(String::from), payload["args"]["baud"].as_u64());
    let proxy = ctx.proxy.clone();
    let mine = ctx.generation.load(Ordering::SeqCst);
    std::thread::spawn(move || {
        let alive = || ctx.generation.load(Ordering::SeqCst) == mine;
        let mut last_error = String::new();
        while alive() {
            match serial_path(port.as_deref()).and_then(|p| serial::open(&p, baud).map(|h| (p, h))) {
                Ok((p, h)) => {
                    last_error.clear();
                    emit(&proxy, "serial", &json!({"id": id, "status": {"open": true, "port": p}}));
                    let mut rx = h.rx.subscribe();
                    loop {
                        // ponytail: blocking recv, so a listener of a page that left exits on the next byte or unplug
                        match rx.blocking_recv() {
                            Ok(chunk) if !chunk.is_empty() && alive() => emit(&proxy, "serial",
                                &json!({"id": id, "data": base64::engine::general_purpose::STANDARD.encode(chunk)})),
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                            _ => break,
                        }
                    }
                    if alive() { emit(&proxy, "serial", &json!({"id": id, "status": {"open": false, "error": "port closed"}})); }
                }
                Err(e) if e != last_error => {
                    emit(&proxy, "serial", &json!({"id": id, "status": {"open": false, "error": e}}));
                    last_error = e;
                }
                Err(_) => {}
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
    Ok(Value::Null)
}
#[cfg(not(unix))]
fn serial_listen(_: u64, p: &Value, _: &'static Ctx) -> Result<Value, String> { serial_call(p) }

/// Serves the bridge pages: the test page, the offline page, the settings page.
fn page_response(path: &str) -> Response<Cow<'static, [u8]>> {
    let body = if path.starts_with("/offline") { offline_page().into_bytes() }
        else if path.starts_with("/settings") { SETTINGS_PAGE.as_bytes().to_vec() }
        else { TEST_PAGE.as_bytes().to_vec() };
    Response::builder().header("Content-Type", "text/html; charset=utf-8").body(Cow::Owned(body)).unwrap()
}

fn build_view(builder: WebViewBuilder<'_>, window: &Window) -> wry::Result<WebView> {
    #[cfg(not(target_os = "linux"))]
    { builder.build(window) }
    #[cfg(target_os = "linux")]
    {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        builder.build_gtk(window.default_vbox().unwrap())
    }
}

/// IPC from the kiosk page. The settings name is refused here: only the settings window may use it.
fn main_ipc(ctx: &'static Ctx) -> impl Fn(Request<String>) + 'static {
    move |req| {
        let page = req.uri().to_string();
        let msg = req.into_body();
        let (name, method) = call_of(&msg);
        if !open_to_all(&name, method.as_deref()) && !is_own_page(&page) && !ctx.origins.lock().unwrap().contains(&origin_of(&page)) {
            refuse(&msg, &page, UserEvent::Js, ctx.proxy.clone());
            return;
        }
        if msg_name(&msg) == "Settings" {
            refuse(&msg, &page, UserEvent::Js, ctx.proxy.clone());
            return;
        }
        std::thread::spawn(move || handle(&msg, ctx));
    }
}

/// IPC from the settings window only (bridge://localhost/settings), and only the settings name.
fn settings_ipc(ctx: &'static Ctx) -> impl Fn(Request<String>) + 'static {
    move |req| {
        let page = req.uri().to_string();
        let msg = req.into_body();
        let is_settings = ["bridge://localhost/settings", "http://bridge.localhost/settings", "https://bridge.localhost/settings"]
            .iter().any(|s| page.starts_with(s));
        if !is_settings || msg_name(&msg) != "Settings" {
            refuse(&msg, &page, UserEvent::SettingsJs, ctx.proxy.clone());
            return;
        }
        std::thread::spawn(move || settings_handle(&msg, ctx));
    }
}

fn open_settings(target: &EventLoopWindowTarget<UserEvent>, ctx: &'static Ctx) -> Result<(Window, WebView), String> {
    let window = WindowBuilder::new()
        .with_title("Bridge Browser - réglages")
        .with_inner_size(LogicalSize::new(640.0, 640.0))
        .with_window_icon(app_icon())
        .build(target).map_err(|e| e.to_string())?;
    let view = build_view(
        WebViewBuilder::new()
            .with_url(SETTINGS_URL)
            .with_custom_protocol("bridge".into(), |_, req| page_response(req.uri().path()))
            .with_ipc_handler(settings_ipc(ctx)),
        &window,
    ).map_err(|e| e.to_string())?;
    Ok((window, view))
}

fn main() -> wry::Result<()> {
    let cfg = config::load();
    let url = start_url(&cfg);
    let dev = std::env::var("BRIDGE_DEV").is_ok_and(|v| v == "1");
    let origins = effective_origins(&url, &cfg.origins);
    let files_root = if cfg.files_root.is_empty() { files::default_root() } else { PathBuf::from(&cfg.files_root) };
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let ctx: &'static Ctx = Box::leak(Box::new(Ctx {
        proxy: proxy.clone(), dev, printers: Mutex::new(None), generation: AtomicU64::new(0),
        picked: Mutex::new(HashSet::new()),
        origins: Mutex::new(origins.clone()), files_root: Mutex::new(files_root.clone()), config: Mutex::new(cfg),
    }));
    logfile::write(&format!("url: {url}\nallowed origins: {origins:?}\nfiles: {}\nconfig: {}\ndev mode: {dev}",
        files_root.display(), config::path().display()));

    // Opens at the full size of the work area (maximized); --kiosk goes full screen without a title bar.
    // Title bar colours follow the system light/dark setting (theme None = system), re-applied when it changes.
    let mut window = WindowBuilder::new()
        .with_title("Bridge Browser")
        .with_maximized(true)
        .with_theme(None)
        .with_window_icon(app_icon());
    if std::env::args().any(|a| a == "--kiosk") {
        window = window.with_fullscreen(Some(Fullscreen::Borderless(None))).with_decorations(false);
    }
    let window = window.build(&event_loop).expect("window");

    // printer hotplug: one scan loop for the whole app, the page gets "OnPrinterFound" on every change
    std::thread::spawn(move || {
        let mut watch = PrinterWatch::default();
        loop {
            if let Some(list) = watch.update(transport::list()) {
                emit(&ctx.proxy, "OnPrinterFound", &serde_json::from_str(&list).unwrap_or(Value::Null));
                *ctx.printers.lock().unwrap() = Some(list);
            }
            std::thread::sleep(Duration::from_millis(1500));
        }
    });

    let nav_proxy = proxy.clone();
    let builder = WebViewBuilder::new()
        .with_url(&url)
        .with_initialization_script(format!("window.__BRIDGE_DEV = {dev};\n{SHIM}\n{JS_BRIDGE}"))
        .with_custom_protocol("bridge".into(), |_, req| page_response(req.uri().path()))
        // WebCamera.takePicture uses getUserMedia in the page
        .with_permission_handler(|kind| match kind {
            PermissionKind::Camera => PermissionResponse::Allow,
            _ => PermissionResponse::Default,
        })
        // each navigation to a bridge-allowed site: if its server cannot be reached, show the offline page (it comes
        // back by itself). Fires before the load on every OS (the page-load "Started" event only comes on success on
        // macOS). Other sites (and their iframes on macOS/Linux, where this also fires for frames) keep their own error.
        .with_navigation_handler(move |page| {
            if ctx.origins.lock().unwrap().contains(&origin_of(&page)) && page.starts_with("http") {
                let proxy = nav_proxy.clone();
                std::thread::spawn(move || {
                    if reachable(&page) { return; }
                    let target = format!("{OFFLINE_URL}?u={}", encode_component(&page));
                    let _ = proxy.send_event(UserEvent::Main(Box::new(move |wv| { let _ = wv.load_url(&target); })));
                });
            }
            true
        })
        .with_ipc_handler(main_ipc(ctx));
    let webview = build_view(builder, &window)?;

    let mut settings: Option<(Window, WebView)> = None;
    event_loop.run(move |event, target, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(UserEvent::Js(js)) => { let _ = webview.evaluate_script(&js); }
            Event::UserEvent(UserEvent::SettingsJs(js)) => {
                if let Some((_, view)) = &settings { let _ = view.evaluate_script(&js); }
            }
            Event::UserEvent(UserEvent::Main(f)) => f(&webview),
            Event::UserEvent(UserEvent::OpenSettings) => {
                if settings.is_none() {
                    match open_settings(target, ctx) {
                        Ok(s) => settings = Some(s),
                        Err(e) => logfile::write(&format!("settings window: {e}")),
                    }
                }
                if let Some((w, _)) = &settings { w.set_focus(); }
            }
            Event::WindowEvent { window_id, event: WindowEvent::CloseRequested, .. } => {
                // closing the settings window only hides it; closing the browser ends the app
                if settings.as_ref().is_some_and(|(w, _)| w.id() == window_id) { settings = None; }
                else { *control_flow = ControlFlow::Exit; }
            }
            Event::WindowEvent { event: WindowEvent::ThemeChanged(_), .. } => window.set_theme(None),
            _ => {}
        }
    });
}

fn encode_component(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_printing_is_open_to_all_sites() {
        assert!(open_to_all("Printer", Some("printDefault")));
        assert!(open_to_all("Printer", Some("get")));
        assert!(open_to_all("Printer", Some("getDefault")));
        assert!(!open_to_all("Printer", Some("setDefault")), "changing the printer stays limited");
        assert!(!open_to_all("File", Some("read")));
        assert!(!open_to_all("Settings", Some("save")));
        assert!(!open_to_all("Printer", None));
    }
    #[test]
    fn effective_origins_are_exact_origins() {
        let o = effective_origins("https://example.com/kiosk?x=1", &["https://cdn.example.com/".into(), " ".into()]);
        assert!(o.contains(&origin_of("https://example.com/other/page")));
        assert!(o.contains(&"https://cdn.example.com".to_string()));
        assert!(!o.contains(&origin_of("https://example.com.evil.example/")));
        assert!(!o.contains(&origin_of("http://example.com/")), "http is another origin");
        assert!(effective_origins("", &[]).iter().all(|x| !x.is_empty()));
        assert!(is_own_page(TEST_URL) && is_own_page("http://bridge.localhost/offline?u=x"));
        assert!(!is_own_page("https://bridge.localhost.evil.example/"));
    }

    #[test]
    fn settings_urls_are_checked() {
        assert!(valid_url("") && valid_url("https://a.example/") && valid_url("bridge://localhost/"));
        assert!(!valid_url("javascript:alert(1)") && !valid_url("file:///etc/passwd") && !valid_url("ftp://x"));
    }

    #[test]
    fn offline_page_probes_through_the_bridge() {
        assert!(offline_page().contains("__probe") && !offline_page().contains("fetch(url"));
        assert_eq!(encode_component("https://a.b/c?d=1&e"), "https%3A%2F%2Fa.b%2Fc%3Fd%3D1%26e");
    }

    #[test]
    fn unreachable_server_is_offline() {
        assert!(!reachable("http://127.0.0.1:9/"), "nothing listens on the discard port");
        assert_eq!(mime_of("Photo.JPG"), "image/jpeg");
    }

    #[test]
    fn network_printer_receives_the_ticket_bytes() {
        // a real socket: what the printer would receive on port 9100
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            let (mut conn, _) = listener.accept().unwrap();
            let mut got = Vec::new();
            std::io::Read::read_to_end(&mut conn, &mut got).unwrap();
            got
        });
        let bytes = escpos::parse(r#"{"commands":[{"type":"text","data":"Hi"},{"type":"cut","mode":"partial"}]}"#).unwrap();
        print_to(&json!({"type": "network", "host": "127.0.0.1", "port": port}), &bytes).unwrap();
        let got = server.join().unwrap();
        assert_eq!(got, bytes);
        assert_eq!(&got[..2], [0x1B, 0x40], "ESC @ reset first");
    }

    #[test]
    fn unreachable_network_printer_is_an_error() {
        // a port nothing listens on: the page must get an error, not a silent success
        let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
        let err = print_to(&json!({"type": "network", "host": "127.0.0.1", "port": port}), b"x").unwrap_err();
        assert!(!err.is_empty());
    }

    #[test]
    fn tickets_need_a_default_printer() {
        let err = print_to(&Value::Null, b"x").unwrap_err();
        assert!(err.starts_with("no-printer"), "{err}");
        assert!(print_to(&json!({"type": "lpt"}), b"x").unwrap_err().starts_with("no-printer"));
    }

    #[test]
    fn settings_page_is_served_and_has_its_bridge() {
        let body = String::from_utf8(page_response("/settings").into_body().to_vec()).unwrap();
        assert!(body.contains("window.ipc.postMessage") && body.contains("__bridge"));
    }
}
