# Bridge Browser

Navigateur de bureau (Windows, macOS, Linux) qui affiche **votre application web** et lui donne accès aux appareils
de la machine : imprimantes thermiques, port série, fichiers, caméra.

Votre application reste une page web normale (en ligne, en https). Le navigateur ajoute une API JavaScript
(`WebThermalPrinter`, `WebSerial`, `WebFS`, `WebCamera`…) que la page appelle comme n'importe quelle fonction.
Compatible avec les pages écrites pour l'app Flutter InAppWebView (`window.flutter_inappwebview.callHandler`).

---

## 1. Ce que le bridge fait, en une phrase par fonction

| API | À quoi elle sert | Plateformes |
|---|---|---|
| `WebThermalPrinter` | Lister les imprimantes ESC/POS (USB, réseau, Bluetooth), imprimer un ticket | USB : tous ; Bluetooth : Linux ; réseau : tous |
| `WebSerial` | Lister, lire et écrire sur un port série (adaptateur USB-série, ticket kiosque…) | Linux, macOS (Windows : pas encore) |
| `WebFS` | Lire, écrire, lister des fichiers dans un dossier dédié ; choisir un fichier avec la fenêtre système | tous |
| `WebCamera` | Prendre une photo avec la webcam, ou choisir une image | tous |
| `WebSetting.clearAllCache()` | Vider le cache, les cookies et le stockage du navigateur | tous |

---

## 2. Comment l'utiliser dans votre page

Tout est prêt au chargement de la page. Attendez l'événement `flutterInAppWebViewPlatformReady` avant d'appeler l'API :

```html
<script>
  window.addEventListener("flutterInAppWebViewPlatformReady", function () {
    // l'API est disponible à partir d'ici
    WebThermalPrinter.getPrinters().then(function (printers) { console.log(printers); });
  });
</script>
```

Toutes les fonctions renvoient une **Promise**. En cas d'erreur, la Promise est rejetée avec un message texte
(par exemple « usb printer 0416:5011 not found (unplugged?) »).

### Imprimantes

```js
// liste initiale, puis à chaque branchement / débranchement
WebThermalPrinter.onPrinterFound(function (printers) {
  // printers = [{ name, address, connectionType, isConnected }, …]
});

WebThermalPrinter.getPrinters().then(function (printers) {
  var p = printers[0];
  // ticket : le contenu est une chaîne JSON avec la liste "commands"
  return WebThermalPrinter.print(p.address, JSON.stringify({
    commands: [
      { type: "text", data: "MAGASIN", align: "center", bold: true },
      { type: "feed", lines: 1 },
      { type: "row", columns: [
          { text: "Café", width: 8, align: "left" },
          { text: "2.50", width: 4, align: "right" } ] },
      { type: "qrcode", data: "https://exemple.com/recu/42", size: 6 },
      { type: "cut", mode: "partial" }
    ]
  }));
});

// imprimante réseau (IP et port)
WebThermalPrinter.printNetwork("192.168.1.50", 9100, JSON.stringify({ commands: [{ type: "text", data: "Test" }] }));
```

Commandes du ticket (`commands`) : `text` (data, align, bold, underline, size), `row` (colonnes), `feed` (lines),
`divider`, `qrcode` (data, size), `barcode` (data, format, height, width, textPos), `image` (base64, width, height),
`raw` (bytes), `cut` (mode), `init`.

### Port série

```js
WebSerial.list().then(function (ports) { /* ["/dev/ttyUSB0", …] */ });

var stop = WebSerial.listen(
  function (bytes, text) { /* chaque morceau reçu */ },
  { port: "/dev/ttyUSB0", baud: 9600 },
  function (status) { /* { open: true, port } ou { open: false, error } */ }
);
WebSerial.write("PRINT\r\n", { port: "/dev/ttyUSB0", baud: 9600 });
// stop() arrête d'écouter côté page
```

### Fichiers (dossier dédié)

```js
WebFS.write("ventes/2026-12.txt", "contenu");          // crée les dossiers si besoin
WebFS.read("ventes/2026-12.txt");                       // -> texte, ou null si absent
WebFS.listDir("ventes");                                // -> [{ name, path, isDir }]
WebFS.exists("ventes/2026-12.txt");                     // -> true / false
WebFS.stat("ventes/2026-12.txt");                       // -> { size, modified, isDir }
WebFS.rename("ventes/a.txt", "ventes/b.txt");
WebFS.delete("ventes/b.txt");
WebFS.writeBinary("img/logo.bin", uint8Array);
WebFS.readBinary("img/logo.bin");                       // -> Uint8Array
WebFS.pick({ title: "Choisir un fichier" }).then(function (f) {
  // f = { path, name, type, size } ; le fichier choisi est lisible avec WebFS.read(f.path)
});
```

Les chemins sont relatifs au dossier de fichiers (voir section 4). `..` est refusé.

### Caméra

```js
WebCamera.takePicture({ base64: true }).then(function (photo) {
  // photo = null si l'utilisateur annule, sinon { name, type, size, base64: "data:image/jpeg;base64,…" }
});
WebCamera.pickPhoto({ base64: true }).then(function (photo) { /* image choisie dans le système */ });
```

`takePicture` affiche un aperçu plein écran avec les boutons « Prendre la photo » et « Annuler ».

### Autres appels

```js
WebSetting.clearAllCache();   // cookies, cache et stockage du navigateur
window.flutter_inappwebview.callHandler("nomDuHandler", payload);  // appel brut, même format que Flutter
```

---

## 3. Qui peut utiliser l'API

Seules les pages de l'**origine de la page de départ** peuvent appeler le bridge (même domaine, même protocole, même port).
Les autres sites affichés dans le navigateur ne voient pas l'API.

Pour autoriser une autre origine (par exemple un CDN ou un second domaine), ajoutez-la dans les réglages :
une par ligne, par exemple `https://cdn.exemple.com`. Variable d'environnement possible : `BRIDGE_ORIGINS=https://a.example,https://b.example`.

Une origine doit correspondre exactement : `https://exemple.com` ne couvre pas `http://exemple.com` ni `https://exemple.com.evil.net`.

---

## 4. Configuration

**Page de départ** (ordre de priorité) :
1. l'argument de la ligne de commande : `bridge-browser https://app.exemple.com`
2. `url` dans `config.json`
3. `URL=` dans le fichier `$KIOSK_CONF` (par défaut `/etc/kiosk/kiosk.conf`)
4. la page de test intégrée

**Fichier `config.json`** : dans le dossier de données de l'application.

| Système | Emplacement |
|---|---|
| Windows | `%APPDATA%\bridge-browser\config.json` |
| macOS | `~/Library/Application Support/bridge-browser/config.json` |
| Linux | `~/.local/share/bridge-browser/config.json` |

Contenu :
```json
{
  "url": "https://app.exemple.com/caisse",
  "origins": ["https://cdn.exemple.com"],
  "filesRoot": ""
}
```
`filesRoot` vide = dossier par défaut `files` dans le même dossier de données. Un fichier illisible est ignoré (et signalé dans les logs).

**Variables d'environnement** :

| Variable | Effet |
|---|---|
| `BRIDGE_DEV=1` | Active le mode dev (section 5) |
| `BRIDGE_CONFIG` | Chemin d'un autre `config.json` |
| `BRIDGE_ORIGINS` | Origines supplémentaires autorisées (liste séparée par des virgules) |
| `BRIDGE_FILES_ROOT` | Dossier de `WebFS` |

**Options de lancement** : `--kiosk` ouvre en plein écran sans barre de titre. Sans option, la fenêtre s'ouvre maximisée.
La barre de titre suit le thème clair/sombre du système.

---

## 5. Mode dev : réglages sans éditer de fichier

Le mode dev sert à configurer une machine sans toucher au JSON.

1. Définir la variable `BRIDGE_DEV=1` dans l'environnement du système (ou la lancer depuis un terminal :
   `BRIDGE_DEV=1 bridge-browser`).
2. Chaque page affiche un bouton **⚙** en bas à droite.
3. Le clic ouvre la fenêtre **Réglages du bridge** : page de départ, origines autorisées, dossier des fichiers.
4. **Enregistrer** écrit `config.json`. Si la page de départ change, elle est rechargée tout de suite.

Sans `BRIDGE_DEV=1`, ni le bouton ni la fenêtre n'existent. Une page distante ne peut pas ouvrir ni modifier les réglages :
la fenêtre n'accepte que ses propres messages.

---

## 6. Installation

Téléchargez la version sur la page [Releases](https://github.com/tsiresymila1/bridge-browser/releases) :

| Système | Fichier | Remarques |
|---|---|---|
| Windows 10/11 (64 bits) | `BridgeBrowser-x.y.z-windows-x64-setup.exe` | Installe dans Program Files, raccourcis menu Démarrer et bureau. Installe WebView2 s'il manque. |
| macOS (Apple silicon) | `BridgeBrowser-x.y.z-macos-arm64.dmg` | Glisser l'app dans Applications. Premier lancement : clic droit → Ouvrir. |
| Debian / Ubuntu (amd64, arm64) | `bridge-browser_x.y.z_<arch>.deb` | `sudo apt install ./bridge-browser_*.deb` (installe WebKitGTK 4.1) |
| Debian 12 armhf (tablettes) | `bridge-browser_x.y.z_armhf.deb` | Idem, pour les tablettes RK3288 |

Le `.deb` installe une règle udev : l'utilisateur de bureau peut ouvrir les imprimantes USB et les ports série sans `sudo`.

---

## 7. Dépannage

| Symptôme | Cause probable | Solution |
|---|---|---|
| L'app ne démarre pas sur Windows | WebView2 absent (rare) | Relancer l'installeur : il installe WebView2. Sinon, installer « Microsoft Edge WebView2 Runtime » à la main. |
| Windows signale l'app comme « suspecte » ou SmartScreen bloque | L'exe n'est pas signé (en attente de certificat) | « Informations complémentaires » → « Exécuter quand même », ou signaler un faux positif à Microsoft Defender. |
| Imprimante USB introuvable sous Windows | Driver système, pas WinUSB | Installer WinUSB avec Zadig pour l'imprimante, puis rebrancher. |
| Imprimante USB introuvable sous Linux | Droits USB | Rebrancher après installation du `.deb` ; vérifier `ls -l /dev/bus/usb/…`. |
| Imprimante Bluetooth absente sous Windows/macOS | Non géré | Utiliser l'USB ou le réseau. |
| Port série absent sous Windows | Non géré pour l'instant | Utiliser Linux ou macOS. |
| `… is not available in this browser` | Appel d'une fonction non prise en charge | Voir la section 2 pour les fonctions disponibles. |
| Le site ne peut pas utiliser le bridge (promesse qui ne répond jamais) | Origine non autorisée | Ajouter l'origine dans les réglages (section 3). **Attention** : l'appel reste sans réponse, c'est une limite connue. |
| Page « Pas de connexion » | Le serveur du site est injoignable | Normal : la page revient toute seule dès que le site répond. |
| Impression qui échoue en « usb write » après plusieurs secondes | Imprimante débranchée pendant l'envoi | Vérifier le câble et le hub USB ; le bridge réessaie 20 s avant d'échouer. |
| Une imprimante disparaît puis réapparaît | Hub USB instable (tablettes) | Normal : l'imprimante reste affichée pendant 8 s après sa disparition. |
| Caméra refusée | Autorisation système | macOS : Réglages Système → Confidentialité → Caméra. Windows : Paramètres → Confidentialité → Caméra. |
| `WebFS` : « path not allowed » | Chemin avec `..` ou absolu hors dossier | Utiliser un chemin relatif (`ventes/a.txt`). |
| Rien dans les logs | Version Windows : pas de console en release | Les messages d'erreur ne sont pas écrits dans un fichier pour l'instant (voir limites). |

**Où voir les erreurs** : lancez l'app depuis un terminal (`bridge-browser`) sous macOS ou Linux pour voir les messages
(`url:`, `allowed origins:`, `ipc refused from …`). Sous Windows, la version release n'a pas de console.

---

## 8. Limites connues

- Pas de signature de code Windows ni de notarisation macOS : des avertissements système sont normaux à l'installation.
- Un appel refusé (origine non autorisée) n'obtient pas de réponse : la Promise reste en attente.
- Pas de fichier de log : les erreurs ne sont visibles que dans un terminal.
- Bluetooth : Linux seulement. Port série : Linux et macOS seulement.
- `WebSerial.listen` ne ferme pas le port côté système (il arrête seulement l'écoute côté page).
- Pas de mise à jour automatique : il faut réinstaller la nouvelle version.
- `clearClientCertPreferences` ne fait rien.

---

## 9. Pour les développeurs

```
cargo test                          # tests (Linux : apt install libwebkit2gtk-4.1-dev libgtk-3-dev libudev-dev)
cargo build --release
BRIDGE_DEV=1 cargo run -- https://votre-app.exemple.com
```

- `src/` : le navigateur (`main.rs`), la configuration (`config.rs`), et la bibliothèque `bridge` (imprimantes, série, fichiers).
- `assets/` : le script injecté dans les pages (`shim.js`, `js_bridge.js`), la page de test, la page hors ligne et la page réglages.
- `packaging/` : création des paquets (`make-macos.sh`, `make-deb.sh`, `windows.iss`).
- `.github/workflows/release.yml` : compile et publie. Un tag `vX.Y.Z` publie la release :
  `git tag v0.3.1 && git push origin v0.3.1`. Un lancement manuel compile sans publier.
- Signature Windows : si les secrets `WIN_CERT_PFX_B64` et `WIN_CERT_PASSWORD` sont définis, l'exe et l'installeur sont signés.
