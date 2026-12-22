#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")] // no console window in release
//! Kiosk browser with the bridge built in: any page it shows (local or remote https) gets the same JS API as in the
//! Flutter InAppWebView app (window.flutter_inappwebview.callHandler, WebThermalPrinter, WebSerial, WebFS, WebCamera,
//! WebSetting), served over the webview's IPC channel instead of HTTP: no local port, no CORS, no mixed content.
//!
//!   bridge-browser [URL] [--kiosk]
//! URL defaults to URL= in $KIOSK_CONF (/etc/kiosk/kiosk.conf), else the built-in test page.
//! Only pages of the start URL's origin (plus BRIDGE_ORIGINS, comma list) may call the bridge.
//! When the server cannot be reached, the built-in offline page is shown and retries by itself.
use bridge::{files, printer_call, serial_call, transport, PrinterWatch};
use serde_json::{json, Value};
use std::{
    borrow::Cow,
    collections::HashSet,
    path::PathBuf,
    sync::{atomic::{AtomicU64, Ordering}, mpsc, Mutex},
    time::Duration,
};
use tao::{
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoopBuilder, EventLoopProxy},
    window::{Fullscreen, WindowBuilder},
};
use wry::{http::Response, PermissionKind, PermissionResponse, WebView, WebViewBuilder};

const SHIM: &str = include_str!("../assets/shim.js");
const JS_BRIDGE: &str = include_str!("../assets/js_bridge.js");
const TEST_PAGE: &str = include_str!("../assets/test.html");
const OFFLINE_PAGE: &str = include_str!("../assets/offline.html");
const TEST_URL: &str = "bridge://localhost/";
const OFFLINE_URL: &str = "bridge://localhost/offline";

/// Work for the UI thread: JS to run in the page, or a closure that needs the webview / a native dialog.
enum UserEvent { Js(String), Main(Box<dyn FnOnce(&WebView) + Send>) }
type Proxy = EventLoopProxy<UserEvent>;

/// Shared by every IPC call.
struct Ctx {
    proxy: Proxy,
    printers: Mutex<Option<String>>, // last printer list sent, replayed to a page that (re)loads
    generation: AtomicU64,           // bumped on every page load: ends the old page's serial listeners
    files_root: PathBuf,
    picked: Mutex<HashSet<String>>,  // files the user chose in a native dialog: readable by WebFS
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

fn start_url() -> String {
    std::env::args().skip(1).find(|a| !a.starts_with("--")).or_else(|| {
        let conf = std::env::var("KIOSK_CONF").unwrap_or_else(|_| "/etc/kiosk/kiosk.conf".into());
        std::fs::read_to_string(conf).ok()?.lines()
            .find_map(|l| l.strip_prefix("URL=").map(|u| u.trim().trim_matches(['"', '\'']).to_string()))
    }).unwrap_or_else(|| TEST_URL.into())
}

fn allowed_origins(start: &str) -> Vec<String> {
    let mut v = vec![origin_of(start)];
    v.extend(std::env::var("BRIDGE_ORIGINS").unwrap_or_default().split(',').map(|s| s.trim().to_string()).filter(|s| !s.is_empty()));
    v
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
        "Printer" => printer_call(payload),
        "Serial" if payload["method"] == "listen" => serial_listen(id, payload, ctx),
        "Serial" => serial_call(payload),
        "File" if payload["method"] == "pick" => pick(ctx, args["title"].as_str().map(String::from), false),
        "File" => files::file_call(&ctx.files_root, &ctx.picked.lock().unwrap(), payload),
        "Camera" => match payload["method"].as_str().unwrap_or("") {
            "pickPhoto" => pick(ctx, None, true),
            // takePicture is done in the page (getUserMedia overlay, see browser-shim.js); never reaches here
            m => Err(format!("unknown method {m}")),
        },
        "clearAllCache" => on_main(&ctx.proxy, |wv| wv.clear_all_browsing_data().map_err(|e| e.to_string())).and_then(|r| r).map(|_| json!(true)),
        "clearClientCertPreferences" => Ok(Value::Null),
        "handlerFoo" => Ok(json!({"bar": "bar_value", "baz": "baz_value"})), // Flutter app's test handler
        n => Err(format!("{n} is not available in this browser")),
    };
    let (ok, v) = match result { Ok(v) => (true, v), Err(e) => (false, json!(e)) };
    let _ = ctx.proxy.send_event(UserEvent::Js(format!("window.__bridge.resolve({id}, {ok}, {v})")));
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

fn main() -> wry::Result<()> {
    let url = start_url();
    let origins = allowed_origins(&url);
    let event_loop = EventLoopBuilder::<UserEvent>::with_user_event().build();
    let proxy = event_loop.create_proxy();
    let ctx: &'static Ctx = Box::leak(Box::new(Ctx {
        proxy: proxy.clone(), printers: Mutex::new(None), generation: AtomicU64::new(0),
        files_root: files::default_root(), picked: Mutex::new(HashSet::new()),
    }));
    eprintln!("url: {url}\nallowed origins: {origins:?} (+ built-in pages)\nfiles: {}", ctx.files_root.display());

    // Opens at the full size of the work area (maximized); --kiosk goes full screen without a title bar.
    // Title bar colours follow the system light/dark setting (theme None = system), re-applied when it changes.
    let icon = image::load_from_memory(include_bytes!("../assets/icon.png")).ok().map(|i| {
        let rgba = i.to_rgba8();
        let (w, h) = rgba.dimensions();
        tao::window::Icon::from_rgba(rgba.into_raw(), w, h).ok()
    }).flatten();
    let mut window = WindowBuilder::new()
        .with_title("Bridge Browser")
        .with_maximized(true)
        .with_theme(None)
        .with_window_icon(icon);
    let kiosk = std::env::args().any(|a| a == "--kiosk");
    if kiosk {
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

    let (load_proxy, nav_origins) = (proxy.clone(), origins.clone());
    let builder = WebViewBuilder::new()
        .with_url(&url)
        .with_initialization_script(format!("{SHIM}\n{JS_BRIDGE}"))
        .with_custom_protocol("bridge".into(), |_, req| {
            let page = if req.uri().path().starts_with("/offline") { offline_page() } else { TEST_PAGE.to_string() };
            Response::builder().header("Content-Type", "text/html; charset=utf-8").body(Cow::Owned(page.into_bytes())).unwrap()
        })
        // WebCamera.takePicture uses getUserMedia in the page
        .with_permission_handler(|kind| match kind {
            PermissionKind::Camera => PermissionResponse::Allow,
            _ => PermissionResponse::Default,
        })
        // each navigation to the kiosk site: if its server cannot be reached, show the offline page (it comes back by
        // itself). Fires before the load on every OS (the page-load "Started" event only comes on success on macOS).
        // Other sites (and their iframes on macOS/Linux, where this also fires for frames) keep the webview's own error.
        .with_navigation_handler(move |page| {
            if nav_origins.contains(&origin_of(&page)) && page.starts_with("http") {
                let proxy = load_proxy.clone();
                std::thread::spawn(move || {
                    if reachable(&page) { return; }
                    let target = format!("{OFFLINE_URL}?u={}", encode_component(&page));
                    let _ = proxy.send_event(UserEvent::Main(Box::new(move |wv| { let _ = wv.load_url(&target); })));
                });
            }
            true
        })
        .with_ipc_handler(move |req| {
            let page = req.uri().to_string();
            if !is_own_page(&page) && !origins.contains(&origin_of(&page)) {
                eprintln!("ipc refused from {}", origin_of(&page));
                return;
            }
            let msg = req.into_body();
            std::thread::spawn(move || handle(&msg, ctx));
        });

    #[cfg(not(target_os = "linux"))]
    let webview = builder.build(&window)?;
    #[cfg(target_os = "linux")]
    let webview = {
        use tao::platform::unix::WindowExtUnix;
        use wry::WebViewBuilderExtUnix;
        builder.build_gtk(window.default_vbox().unwrap())?
    };

    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(UserEvent::Js(js)) => { let _ = webview.evaluate_script(&js); }
            Event::UserEvent(UserEvent::Main(f)) => f(&webview),
            Event::WindowEvent { event: WindowEvent::CloseRequested, .. } => *control_flow = ControlFlow::Exit,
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
    fn ipc_origin_check() {
        let o = allowed_origins("https://example.com/kiosk?x=1");
        assert!(o.contains(&origin_of("https://example.com/other/page")));
        assert!(!o.contains(&origin_of("https://example.com.evil.example/")));
        assert!(!o.contains(&origin_of("http://example.com/")), "http is another origin");
        assert!(is_own_page(TEST_URL) && is_own_page("http://bridge.localhost/offline?u=x"));
        assert!(!is_own_page("https://bridge.localhost.evil.example/"));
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
}
