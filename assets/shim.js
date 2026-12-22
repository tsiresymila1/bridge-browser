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

  function ready() {
    window.dispatchEvent(new Event("flutterInAppWebViewPlatformReady"));
    post("__ready");
    if (window.__BRIDGE_DEV) {
      if (document.body) devButton(); else document.addEventListener("DOMContentLoaded", devButton);
    }
  }
  // fire after the page's inline scripts have registered their listeners (Flutter fires it once the webview is ready)
  if (document.readyState === "loading") document.addEventListener("DOMContentLoaded", function () { setTimeout(ready, 0); });
  else setTimeout(ready, 0);
})();
