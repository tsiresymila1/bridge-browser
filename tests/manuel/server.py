#!/usr/bin/env python3
"""Test server for the ticket triggers. Two sites: http://127.0.0.1:8000 (start page) and http://localhost:8001 (other site).

  python3 tests/manuel/server.py
Routes on 8000:  /            page with a "fetch /ticket" button          /ticket            ticket + X-Printer
                 /ticket-noheader   ticket, no header (must NOT print)   /nav   page with a ticket block (print once)
                 /ticket-cross      ticket + X-Printer, readable from another origin (CORS)
Routes on 8001:  /            page of another site that calls /ticket-cross on 8000
"""
import json, threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

TICKET = {"commands": [{"type": "text", "data": "Ticket test", "align": "center", "bold": True},
                       {"type": "feed", "lines": 2}, {"type": "cut", "mode": "partial"}]}
BODY = json.dumps(TICKET)
MAIN_PAGE = ('<html><body><h1>Site de test (8000)</h1><p id="r"></p><script>'
             'fetch("/ticket").then(function (r) { return r.text(); })'
             '.then(function (t) { document.getElementById("r").textContent = "reçu " + t.length + " caractères"; })'
             '.catch(function (e) { document.getElementById("r").textContent = "erreur " + e; });</script></body></html>')
NAV_PAGE = '<html><body><h1>Page avec ticket</h1><script type="application/x-bridge-print+json">%s</script></body></html>' % BODY
OTHER_PAGE = ('<html><body><h1>Autre site (8001)</h1><p id="r"></p><script>'
              'fetch("http://127.0.0.1:8000/ticket-cross").then(function (r) { return r.text(); })'
              '.then(function (t) { document.getElementById("r").textContent = "reçu " + t.length; })'
              '.catch(function (e) { document.getElementById("r").textContent = "erreur " + e; });</script></body></html>')

class Main(BaseHTTPRequestHandler):
    def send(self, code, ctype, body, headers=()):
        self.send_response(code); self.send_header("Content-Type", ctype)
        for k, v in headers: self.send_header(k, v)
        self.end_headers(); self.wfile.write(body.encode())

    def do_GET(self):
        if self.path == "/":
            self.send(200, "text/html; charset=utf-8", MAIN_PAGE)
        elif self.path == "/ticket":
            self.send(200, "application/json", BODY, [("X-Printer", "1")])
        elif self.path == "/ticket-noheader":
            self.send(200, "application/json", BODY)
        elif self.path == "/nav":
            self.send(200, "text/html; charset=utf-8", NAV_PAGE)
        elif self.path == "/ticket-cross":
            self.send(200, "application/json", BODY, [("X-Printer", "1"),
                      ("Access-Control-Allow-Origin", "http://localhost:8001"),
                      ("Access-Control-Expose-Headers", "X-Printer")])
        else:
            self.send(404, "text/plain", "not found")

class Other(BaseHTTPRequestHandler):
    def do_GET(self):
        body = OTHER_PAGE if self.path == "/" else "not found"
        self.send_response(200 if self.path == "/" else 404)
        self.send_header("Content-Type", "text/html; charset=utf-8"); self.end_headers()
        self.wfile.write(body.encode())

    def log_message(self, *a):
        pass

if __name__ == "__main__":
    other = ThreadingHTTPServer(("127.0.0.1", 8001), Other)
    threading.Thread(target=other.serve_forever, daemon=True).start()
    print("main  : http://127.0.0.1:8000/   other site: http://localhost:8001/   (Ctrl-C to stop)")
    ThreadingHTTPServer(("127.0.0.1", 8000), Main).serve_forever()
