#!/usr/bin/env python3
"""Automatic check of the ticket triggers in the page (shim.js), with the real shim and js_bridge.js.

Chrome headless runs each scenario page; a stand-in for the native IPC records every call the page makes to the bridge.
Usage:  python3 tests/manuel/check_pages.py            (CHROME=/path/to/chrome to override the browser)
Exit code 0 = all scenarios as expected.
"""
import json, os, subprocess, sys, tempfile, pathlib

ROOT = pathlib.Path(__file__).resolve().parents[2]
CHROME = os.environ.get("CHROME", "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome")
TICKET = json.dumps({"commands": [{"type": "text", "data": "Ticket test"}, {"type": "cut", "mode": "partial"}]})
PRINTER = {"name": "POS-80", "address": "usb:0416:5011", "connectionType": "USB", "isConnected": True}

def page(body, printer_missing):
    """A page with the bridge's scripts. The stand-in IPC answers like the Rust side would."""
    stub = """
window.__log = []; window.ipc = { postMessage: function (s) {
  var m = JSON.parse(s); window.__log.push(m.name + ":" + (m.payload.method || ""));
  document.body.setAttribute("data-log", window.__log.join(" | "));
  var ok = true, reply = null;
  if (m.payload.method === "get") reply = %s;
  if (m.payload.method === "printDefault" && %s) { ok = false; reply = "no-printer: aucune imprimante par défaut"; }
  if (m.payload.method === "printDefault" && !%s) reply = true;
  if (m.payload.method === "setDefault") reply = true;
  setTimeout(function () { window.__bridge.resolve(m.id, ok, reply); }, 30);
} };
""" % (json.dumps([PRINTER]), "true" if printer_missing else "false", "true" if printer_missing else "false")
    shim = (ROOT / "assets/shim.js").read_text(encoding="utf-8")
    jsb = (ROOT / "assets/js_bridge.js").read_text(encoding="utf-8")
    return ("<!doctype html><html><head><meta charset='utf-8'></head><body>" + body +
            "<script>" + stub + "</script><script>" + shim + "</script><script>" + jsb + "</script></body></html>")

def fetch_with(headers):
    return ("<script>window.fetch = function () { return Promise.resolve(new Response(%s, {status: 200, "
            "headers: %s})); };</script><script>setTimeout(function () { fetch('/ticket'); }, 100);</script>"
            % (json.dumps(TICKET), json.dumps(headers)))

SCENARIOS = [
    # name, body, printer missing?, expected printDefault calls, expected modal (printer list asked)
    ("A_header_printer_set", fetch_with({"x-printer": "1", "content-type": "application/json"}), False, 1, False),
    ("B_header_no_printer", fetch_with({"x-printer": "1", "content-type": "application/json"}), True, 1, True),
    ("C_no_header", fetch_with({"content-type": "application/json"}), False, 0, False),
    ("D_nav_block", "<script type='application/x-bridge-print+json'>%s</script>" % TICKET, False, 1, False),
    ("E_nav_block_no_printer", "<script type='application/x-bridge-print+json'>%s</script>" % TICKET, True, 1, True),
]

def run_chrome(html_path):
    out = subprocess.run([CHROME, "--headless", "--disable-gpu", "--virtual-time-budget=4000", "--dump-dom",
                          "file://" + html_path], capture_output=True, text=True, timeout=120).stdout
    import re, html
    m = re.search(r'data-log="([^"]*)"', out)
    return [] if not m else [x.strip() for x in html.unescape(m.group(1)).split("|") if x.strip()]

def main():
    if not pathlib.Path(CHROME).exists():
        print("Chrome not found: set CHROME=/path/to/chrome"); return 2
    failures = 0
    with tempfile.TemporaryDirectory() as d:
        for name, body, missing, want_print, want_modal in SCENARIOS:
            path = pathlib.Path(d) / (name + ".html")
            path.write_text(page(body, missing), encoding="utf-8")
            calls = run_chrome(str(path))
            prints = sum(1 for c in calls if c == "Printer:printDefault")
            modal = any(c == "Printer:get" for c in calls)
            ok = prints == want_print and modal == want_modal
            failures += 0 if ok else 1
            print(f"{'PASS' if ok else 'FAIL'} {name}: printDefault x{prints} (expected {want_print}), "
                  f"picker {'opened' if modal else 'not opened'} (expected {'opened' if want_modal else 'not opened'})")
    print("all scenarios as expected" if not failures else f"{failures} scenario(s) failed")
    return 1 if failures else 0

if __name__ == "__main__":
    sys.exit(main())
