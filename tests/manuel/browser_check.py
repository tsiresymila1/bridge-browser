#!/usr/bin/env python3
"""End-to-end check in a real Chrome: the test pages from server.py, real network, real fetch/CORS, the real
shim.js and js_bridge.js. Only the native IPC is replaced (window.ipc): every call the page makes to the bridge is
recorded and answered the way the Rust side would.

Needs: Chrome, and the test server running:   python3 tests/manuel/server.py
Run:       python3 tests/manuel/browser_check.py   (needs the websocket-client package: pip install websocket-client)
Env:       CHROME=/path/to/chrome   SHOTS=/dir  (screenshots, default: a temporary folder)
"""
import base64, json, os, pathlib, subprocess, sys, tempfile, threading, time, urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

try:
    import websocket
except ImportError:
    sys.exit("pip install websocket-client (or use a venv)")

ROOT = pathlib.Path(__file__).resolve().parents[2]
CHROME = os.environ.get("CHROME", "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome")
SHOTS = pathlib.Path(os.environ.get("SHOTS") or tempfile.mkdtemp(prefix="bb-shots-"))
DEBUG_PORT, REC_PORT = 9333, 9199
PRINTER = {"name": "POS-80", "address": "usb:0416:5011", "connectionType": "USB", "isConnected": True}

# ---- recorder: receives the IPC calls of the page, serves the flags of the next scenario ----------------------------
state = {"flags": {"printerMissing": False, "devMode": False}, "calls": []}
lock = threading.Lock()

class Recorder(BaseHTTPRequestHandler):
    def cors(self):
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Access-Control-Allow-Headers", "content-type")
        self.send_header("Access-Control-Allow-Methods", "GET, POST, OPTIONS")

    def reply(self, obj):
        body = json.dumps(obj).encode()
        self.send_response(200); self.cors(); self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body))); self.end_headers(); self.wfile.write(body)

    def do_OPTIONS(self):
        self.send_response(204); self.cors(); self.end_headers()

    def do_GET(self):
        if self.path == "/flags":
            with lock: self.reply(state["flags"])
        elif self.path == "/log":
            with lock: self.reply(state["calls"])
        else:
            self.send_response(404); self.end_headers()

    def do_POST(self):
        data = json.loads(self.rfile.read(int(self.headers.get("Content-Length", 0))) or b"{}")
        if self.path == "/flags":
            with lock: state["flags"].update(data)
            self.reply({"ok": True})
        elif self.path == "/reset":
            with lock: state["calls"].clear()
            self.reply({"ok": True})
        elif self.path == "/ipc":
            with lock: state["calls"].append(data)
            self.reply({"ok": True})
        else:
            self.send_response(404); self.end_headers()

    def log_message(self, *a):
        pass

# ---- the injected script: IPC stand-in, then the real shim and js_bridge ----------------------------------------------
STUB = """
(function () {
  var f = { printerMissing: false, devMode: false };
  try { var x = new XMLHttpRequest(); x.open("GET", "http://127.0.0.1:%(rec)d/flags", false); x.send(); f = JSON.parse(x.responseText); } catch (e) {}
  window.__BRIDGE_DEV = f.devMode;
  window.ipc = { postMessage: function (s) {
    var m = JSON.parse(s);
    try { var r = new XMLHttpRequest(); r.open("POST", "http://127.0.0.1:%(rec)d/ipc", false);
          r.setRequestHeader("content-type", "text/plain"); r.send(JSON.stringify({ page: location.href, msg: m })); } catch (e) {}
    if (m.name === "__ready") return;
    var meth = m.payload && m.payload.method, ok = true, reply = null;
    if (m.name === "Settings") {   // the settings window's own calls
      if (meth === "get") reply = { url: "https://exemple.test/app", origins: ["https://cdn.exemple.test"], filesRoot: "",
                                    configPath: "/tmp/config.json", defaultFilesRoot: "/tmp/files", printer: %(printer)s };
      else if (meth === "printers") reply = [%(printer)s];
      else if (meth === "save") reply = { saved: true, navigated: false };
      else if (meth === "testPrinter") reply = true;
    }
    else if (meth === "get") reply = [%(printer)s];
    else if (meth === "printDefault") { if (f.printerMissing) { ok = false; reply = "no-printer: aucune imprimante par défaut"; } else reply = true; }
    else if (meth === "setDefault" || meth === "testPrinter") reply = true;
    else if (meth === "__openSettings") reply = null;
    else { ok = false; reply = "not available in this stand-in: " + m.name + "." + meth; }
    setTimeout(function () { window.__bridge.resolve(m.id, ok, reply); }, 20);
  } };
})();
""" % {"rec": REC_PORT, "printer": json.dumps(PRINTER)}

def injected_source():
    shim = (ROOT / "assets/shim.js").read_text(encoding="utf-8")
    jsb = (ROOT / "assets/js_bridge.js").read_text(encoding="utf-8")
    return STUB + "\n" + shim + "\n" + jsb

# ---- DevTools driver -------------------------------------------------------------------------------------------------
class Page:
    def __init__(self):
        self.profile = tempfile.mkdtemp(prefix="bb-chrome-")
        self.proc = subprocess.Popen([CHROME, "--headless=new", "--disable-gpu", f"--remote-debugging-port={DEBUG_PORT}",
                                      f"--user-data-dir={self.profile}", "--window-size=1000,700", "--no-first-run", "about:blank"],
                                     stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        for _ in range(100):
            try:
                targets = json.load(urllib.request.urlopen(f"http://127.0.0.1:{DEBUG_PORT}/json"))
                page = next(t for t in targets if t["type"] == "page")
                break
            except Exception:
                time.sleep(0.2)
        self.ws = websocket.create_connection(page["webSocketDebuggerUrl"], timeout=30)
        self.n = 0
        self.call("Page.enable"); self.call("Runtime.enable")
        self.call("Page.addScriptToEvaluateOnNewDocument", {"source": injected_source()})

    def call(self, method, params=None):
        self.n += 1
        self.ws.send(json.dumps({"id": self.n, "method": method, "params": params or {}}))
        while True:
            msg = json.loads(self.ws.recv())
            if msg.get("id") == self.n:
                return msg.get("result", {})

    def open(self, url, wait=2.5):
        self.call("Page.navigate", {"url": url}); time.sleep(wait)

    def js(self, expr):
        r = self.call("Runtime.evaluate", {"expression": expr, "awaitPromise": True, "returnByValue": True})
        return r.get("result", {}).get("value")

    def shot(self, name):
        data = self.call("Page.captureScreenshot", {"format": "png"})["data"]
        path = SHOTS / f"{name}.png"; path.write_bytes(base64.b64decode(data)); return path

    def close(self):
        try: self.ws.close()
        finally:
            self.proc.terminate()

def post(path, obj):
    req = urllib.request.Request(f"http://127.0.0.1:{REC_PORT}{path}", data=json.dumps(obj).encode(),
                                 headers={"content-type": "application/json"}, method="POST")
    urllib.request.urlopen(req).read()

def calls_of(method, origin=None):
    """IPC calls by method (payload.method), or by message name when the call has no method (__openSettings)."""
    def key(m):
        return m.get("payload", {}).get("method") or m.get("name")
    with lock:
        return [c for c in state["calls"] if key(c["msg"]) == method
                and (origin is None or c["page"].startswith(origin))]

def scenario(flags):
    post("/reset", {}); post("/flags", flags)

# ---- scenarios -------------------------------------------------------------------------------------------------------
results = []
skipped = []
def check(name, ok, detail):
    results.append(ok); print(f"{'PASS' if ok else 'FAIL'} {name}: {detail}")

def main():
    try:
        urllib.request.urlopen("http://127.0.0.1:8000/", timeout=3).read()
    except Exception:
        sys.exit("test server not running: python3 tests/manuel/server.py")
    rec = ThreadingHTTPServer(("127.0.0.1", REC_PORT), Recorder)
    threading.Thread(target=rec.serve_forever, daemon=True).start()
    page = Page()
    try:
        # T1: dev button and settings window request
        scenario({"printerMissing": False, "devMode": True})
        page.open("http://127.0.0.1:8000/")
        has_btn = page.js("!!document.querySelector('button[title^=\"Réglages\"]')")
        check("T1 dev button", has_btn is True, f"button present: {has_btn}")
        page.js("document.querySelector('button[title^=\"Réglages\"]').click()")
        time.sleep(0.5)
        check("T1 settings request", len(calls_of("__openSettings")) == 1, f"__openSettings calls: {len(calls_of('__openSettings'))}")
        check("T1 screenshot", page.shot("T1_dev_button").exists(), str(SHOTS / "T1_dev_button.png"))

        # T3: fetch with X-Printer, same origin: the page reads the body and the ticket is sent once
        scenario({"printerMissing": False, "devMode": False})
        page.open("http://127.0.0.1:8000/")
        txt = page.js("document.getElementById('r').textContent")
        n = len(calls_of("printDefault", "http://127.0.0.1:8000"))
        check("T3 X-Printer fetch prints", n == 1 and str(txt).startswith("reçu"), f"printDefault x{n}, page says: {txt}")
        shot = page.shot("T3_page_after_ticket")

        # T4: same page, a fetch to a response WITHOUT the header: nothing more is printed
        before = len(calls_of("printDefault"))
        page.js("fetch('/ticket-noheader').then(r => r.text())")
        time.sleep(1.0)
        check("T4 no header, no print", len(calls_of("printDefault")) == before, f"printDefault before {before}, after {len(calls_of('printDefault'))}")

        # T5: navigation with a ticket block: printed once at load
        scenario({"printerMissing": False, "devMode": False})
        page.open("http://127.0.0.1:8000/nav")
        n = len(calls_of("printDefault"))
        check("T5 navigation block prints once", n == 1, f"printDefault x{n}")

        # T6: no default printer: picker opens, choice is saved, ticket printed
        scenario({"printerMissing": True, "devMode": False})
        page.open("http://127.0.0.1:8000/")
        time.sleep(1.0)
        modal = page.js("!!document.querySelector('[data-list]')")
        check("T6 picker opens", modal is True, f"picker present: {modal}")
        page.shot("T6_picker")
        scenario({"printerMissing": False, "devMode": False})   # the printer now works
        page.js("document.querySelector('[data-list] button').click()")
        time.sleep(1.0)
        check("T6 choice saved", len(calls_of("setDefault")) == 1, f"setDefault x{len(calls_of('setDefault'))}")
        check("T6 ticket printed after choice", len(calls_of("printDefault")) == 1, f"printDefault x{len(calls_of('printDefault'))}")

        # T2: the settings window (its page, real Chrome): lists the printers and sends a test print
        scenario({"printerMissing": False, "devMode": False})
        settings = ROOT / "assets/settings.html"
        page.open("file://" + str(settings), wait=2.0)
        sel = page.js("document.getElementById('printer') && document.getElementById('printer').options.length")
        check("T2 settings lists printers", (sel or 0) >= 2, f"printer options: {sel} (none + POS-80 + network)")
        page.js("document.getElementById('test').click()")
        time.sleep(1.0)
        n = len(calls_of("testPrinter"))
        check("T2 test print sent", n == 1, f"testPrinter x{n}")
        page.shot("T2_settings")

        # T7: another site (origin not allowed in settings) sends a ticket: printed, because printing is open to all
        scenario({"printerMissing": False, "devMode": False})
        page.open("http://localhost:8001/")
        time.sleep(1.0)
        txt = page.js("document.getElementById('r').textContent")
        n = len(calls_of("printDefault", "http://localhost:8001"))
        check("T7 other site prints", n == 1 and str(txt).startswith("reçu"), f"printDefault x{n} from localhost:8001, page says: {txt}")

        # T8: another site calls the files API: must be refused by the Rust side (not reproducible with the stand-in)
        # NOT TESTED here: the stand-in does not check origins. The refusal is on the Rust side: manual test T8.
        skipped.append("T8 refused by Rust (manual test T8)")
    finally:
        page.close()
        rec.shutdown()
    failed = results.count(False)
    print(f"\n{len(results) - failed}/{len(results)} checks passed; screenshots in {SHOTS}")
    for item in skipped:
        print(f"NOT TESTED here: {item}")
    return 1 if failed else 0

if __name__ == "__main__":
    sys.exit(main())
