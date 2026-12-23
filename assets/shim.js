// Injected by bridge-browser before every page, before js_bridge.js. Same API as the Flutter InAppWebView app
// (window.flutter_inappwebview.callHandler + "OnPrinterFound" / "flutterInAppWebViewPlatformReady" events),
// carried over the webview IPC (window.ipc.postMessage) instead of HTTP.
(function () {
  if (window.__bridge || window.top !== window) return;
  var pending = {}, nextId = 1, serialListeners = {};
  function post(name, payload, id) { window.ipc.postMessage(JSON.stringify({ id: id || 0, name: name, payload: payload || {} })); }

  window.__bridge = {
    resolve: function (id, ok, value) {
      var p = pending[id]; if (!p) return; delete pending[id];
      ok ? p.resolve(value) : p.reject(new Error(value));
    },
    emit: function (event, data) {
      if (event === "serial") { var l = serialListeners[data.id]; if (l) l(data); return; }
      window.dispatchEvent(new CustomEvent(event, { detail: data }));
    },
  };

  window.flutter_inappwebview = {
    callHandler: function (name, payload) {
      if (name === "Camera" && payload && payload.method === "takePicture") return takePicture();
      var id = nextId++;
      return new Promise(function (resolve, reject) { pending[id] = { resolve: resolve, reject: reject }; post(name, payload, id); });
    },
  };

  // Serial port (ticket kiosk), same API as the printer-bridge extension:
  //   WebSerial.list()                      -> ["/dev/kiosque", "/dev/ttyUSB0", ...]
  //   WebSerial.write(data, {port, baud})   data: string or Uint8Array/array of bytes
  //   var stop = WebSerial.listen(function (bytes, text) {...}, {port, baud}, function (status) {...})
  function call(method, args) { return window.flutter_inappwebview.callHandler("Serial", { method: method, args: args || {} }); }
  window.WebSerial = {
    list: function () { return call("list"); },
    write: function (data, opts) {
      var bytes = typeof data === "string" ? new TextEncoder().encode(data) : Uint8Array.from(data);
      var bin = "";
      for (var i = 0; i < bytes.length; i++) bin += String.fromCharCode(bytes[i]);
      return call("write", { data: btoa(bin), port: opts && opts.port, baud: opts && opts.baud });
    },
    listen: function (onData, opts, onStatus) {
      var id = nextId++, dec = new TextDecoder();
      serialListeners[id] = function (m) {
        if (m.status) { if (onStatus) onStatus(m.status); return; }
        var bytes = Uint8Array.from(atob(m.data), function (c) { return c.charCodeAt(0); });
        onData(bytes, dec.decode(bytes, { stream: true }));
      };
      post("Serial", { method: "listen", args: { port: opts && opts.port, baud: opts && opts.baud } }, id);
      // ponytail: stop only mutes the page side; the Rust listener ends when the page reloads/navigates
      return function () { delete serialListeners[id]; };
    },
  };

  // WebCamera.takePicture: full-screen preview (getUserMedia) with "Prendre" / "Annuler". Resolves like pickPhoto:
  // {path: null, name, type, size, base64: "data:image/jpeg;base64,..."}, or null when cancelled.
  function takePicture() {
    if (!navigator.mediaDevices || !navigator.mediaDevices.getUserMedia) return Promise.reject(new Error("camera not available"));
    return navigator.mediaDevices.getUserMedia({ video: { width: { ideal: 1920 }, height: { ideal: 1080 } }, audio: false }).then(function (stream) {
      return new Promise(function (resolve) {
        var box = document.createElement("div");
        box.style.cssText = "position:fixed;inset:0;z-index:2147483647;background:#000;display:flex;flex-direction:column;align-items:center;justify-content:center;gap:16px";
        var video = document.createElement("video");
        video.autoplay = true; video.playsInline = true; video.muted = true; video.srcObject = stream;
        video.style.cssText = "max-width:100%;max-height:80vh";
        var bar = document.createElement("div");
        bar.style.cssText = "display:flex;gap:24px";
        function button(label, bg) {
          var b = document.createElement("button"); b.textContent = label;
          b.style.cssText = "font:600 20px sans-serif;padding:14px 36px;border:0;border-radius:30px;color:#fff;background:" + bg;
          bar.appendChild(b); return b;
        }
        var shoot = button("Prendre la photo", "#1e88e5"), cancel = button("Annuler", "#555");
        box.appendChild(video); box.appendChild(bar); document.body.appendChild(box);
        function done(v) { stream.getTracks().forEach(function (t) { t.stop(); }); box.remove(); resolve(v); }
        cancel.onclick = function () { done(null); };
        shoot.onclick = function () {
          var c = document.createElement("canvas");
          c.width = video.videoWidth; c.height = video.videoHeight;
          c.getContext("2d").drawImage(video, 0, 0);
          var url = c.toDataURL("image/jpeg", 0.9);
          done({ path: null, name: "photo-" + Date.now() + ".jpg", type: "image/jpeg", size: Math.floor((url.length - 23) * 3 / 4), base64: url });
        };
      });
    });
  }

  // Dev mode only (BRIDGE_DEV=1): a floating button that opens the bridge's native settings window.
  function devButton() {
    var b = document.createElement("button");
    b.textContent = "\u2699";
    b.title = "Réglages du bridge (dev)";
    b.style.cssText = "position:fixed;right:16px;bottom:16px;z-index:2147483646;width:48px;height:48px;border-radius:24px;" +
      "border:0;background:#185a9d;color:#fff;font-size:22px;box-shadow:0 2px 8px rgba(0,0,0,.4);cursor:pointer";
    b.onclick = function () { post("__openSettings"); };
    document.body.appendChild(b);
  }

  // ---- Tickets from the site (the bridge prints them on the default printer) ----------------------------------------
  //  a) fetch / XMLHttpRequest response with the header  X-Printer  -> the body is the ticket JSON { "commands": [...] }
  //  b) a page load with a script block of type application/x-bridge-print+json holding { "commands": [...] }
  // A document's own headers are not visible to scripts, so a navigation uses (b). The page still gets its response.
  function toast(text) {
    var t = document.createElement("div");
    t.textContent = text;
    t.style.cssText = "position:fixed;left:16px;bottom:16px;z-index:2147483646;max-width:70vw;padding:12px 16px;" +
      "border-radius:8px;background:#b71c1c;color:#fff;font:14px sans-serif;box-shadow:0 2px 8px rgba(0,0,0,.4)";
    (document.body || document.documentElement).appendChild(t);
    setTimeout(function () { t.remove(); }, 6000);
  }

  function printTicket(text) {
    return window.flutter_inappwebview.callHandler("Printer", { method: "printDefault", args: { content: text } })
      .catch(function (e) {
        if (String(e.message).indexOf("no-printer") === 0) return pickPrinter(text);
        toast("Impression impossible : " + e.message);
      });
  }

  // First ticket, no default printer yet: the user picks one, the choice is saved, and the ticket is printed.
  function pickPrinter(text) {
    var box = document.createElement("div");
    box.style.cssText = "position:fixed;inset:0;z-index:2147483647;background:rgba(0,0,0,.5);display:flex;align-items:center;justify-content:center";
    var card = document.createElement("div");
    card.style.cssText = "background:#fff;color:#111;font:15px sans-serif;border-radius:12px;padding:20px;width:min(440px,92vw);box-shadow:0 8px 24px rgba(0,0,0,.4)";
    card.innerHTML = '<h2 style="margin:0 0 12px;font-size:18px">Choisir l\'imprimante</h2>' +
      '<p style="margin:0 0 12px;color:#555">Elle sera utilisée pour les tickets suivants.</p>' +
      '<div data-list style="display:flex;flex-direction:column;gap:8px">Recherche des imprimantes…</div>' +
      '<hr style="margin:16px 0;border:0;border-top:1px solid #ddd">' +
      '<div style="display:flex;gap:8px;align-items:center"><input data-host placeholder="IP (ex. 192.168.1.50)" style="flex:1;padding:8px">' +
      '<input data-port value="9100" style="width:80px;padding:8px"></div>' +
      '<div style="display:flex;justify-content:space-between;margin-top:16px">' +
      '<button data-cancel style="padding:10px 16px;border:0;border-radius:8px;background:#ddd">Annuler</button>' +
      '<button data-net style="padding:10px 16px;border:0;border-radius:8px;background:#185a9d;color:#fff">Utiliser cette IP</button></div>';
    box.appendChild(card);
    (document.body || document.documentElement).appendChild(box);
    function choose(printer) {
      return window.flutter_inappwebview.callHandler("Printer", { method: "setDefault", args: { printer: printer } })
        .then(function () { box.remove(); return printTicket(text); })
        .catch(function (e) { toast("Enregistrement impossible : " + e.message); });
    }
    card.querySelector("[data-cancel]").onclick = function () { box.remove(); };
    card.querySelector("[data-net]").onclick = function () {
      var host = card.querySelector("[data-host]").value.trim();
      if (!host) return;
      choose({ type: "network", host: host, port: parseInt(card.querySelector("[data-port]").value, 10) || 9100 });
    };
    WebThermalPrinter.getPrinters().then(function (list) {
      var el = card.querySelector("[data-list]");
      el.textContent = "";
      if (!list.length) el.textContent = "Aucune imprimante USB ou Bluetooth détectée. Saisissez une IP ci-dessous.";
      list.forEach(function (p) {
        var b = document.createElement("button");
        b.style.cssText = "padding:10px;border:1px solid #bbb;border-radius:8px;background:#fff;text-align:left;cursor:pointer";
        b.textContent = (p.name || p.address) + " (" + p.connectionType + ")";
        b.onclick = function () {
          choose({ type: p.connectionType === "USB" ? "usb" : "bluetooth", address: p.address });
        };
        el.appendChild(b);
      });
    }).catch(function (e) { toast("Liste des imprimantes indisponible : " + e.message); });
  }

  if (window.fetch && !window.fetch.__bridgePrint) {
    var origFetch = window.fetch;
    var bridgedFetch = function () {
      return origFetch.apply(this, arguments).then(function (res) {
        if (res.ok && res.headers.get("x-printer") !== null) res.clone().text().then(printTicket);
        return res;
      });
    };
    bridgedFetch.__bridgePrint = true;
    window.fetch = bridgedFetch;
  }
  if (window.XMLHttpRequest && !XMLHttpRequest.prototype.__bridgePrint) {
    var origSend = XMLHttpRequest.prototype.send;
    XMLHttpRequest.prototype.send = function () {
      var xhr = this;
      xhr.addEventListener("load", function () {
        if (xhr.status >= 200 && xhr.status < 300 && xhr.getResponseHeader("x-printer") !== null) printTicket(xhr.responseText);
      });
      return origSend.apply(this, arguments);
    };
    XMLHttpRequest.prototype.__bridgePrint = true;
  }

  function printPageTicket() {
    var block = document.querySelector('script[type="application/x-bridge-print+json"]');
    if (block) printTicket(block.textContent);
  }

  function ready() {
    window.dispatchEvent(new Event("flutterInAppWebViewPlatformReady"));
    post("__ready");
    printPageTicket();
    if (window.__BRIDGE_DEV) {
      if (document.body) devButton(); else document.addEventListener("DOMContentLoaded", devButton);
    }
  }
  // fire after the page's inline scripts have registered their listeners (Flutter fires it once the webview is ready)
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", function () { setTimeout(ready, 0); });
  else setTimeout(ready, 0);
})();
