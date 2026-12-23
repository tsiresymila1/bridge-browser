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
WebThermalPrinter.onPrinterFound(function (printers) { /* [{ name, address, connectionType, isConnected }] */ });

WebThermalPrinter.getPrinters().then(function (printers) {
  // p.address : "usb:0416:5011" (USB), adresse MAC (Bluetooth, Linux)
  var p = printers[0];
  return WebThermalPrinter.print(p.address, JSON.stringify({ commands: [ /* voir ci-dessous */ ] }));
});

// imprimante réseau (IP et port, généralement 9100)
WebThermalPrinter.printNetwork("192.168.1.50", 9100, JSON.stringify({ commands: [{ type: "text", data: "Test" }] }));

// ticket de test intégré (imprime un exemple complet)
WebThermalPrinter.test(p.address);
```

`print`, `printNetwork` et `test` attendent le contenu **sous forme de chaîne JSON** : un objet `{ "commands": [...] }`,
exécuté dans l'ordre. Chaque commande est un objet avec un champ `type`. Le ticket fait **80 mm (48 colonnes)**.

#### Référence des commandes

**`init`** : réinitialise l'imprimante (marges, style). Inutile en général : le bridge envoie déjà un reset au début du ticket.
```json
{ "type": "init" }
```

**`text`** : une ligne de texte. Champs de style communs à `text`, `row` et aux cellules de `row` :

| Champ | Valeurs | Défaut |
|---|---|---|
| `data` | le texte | — |
| `align` | `left`, `center`, `right` | `left` |
| `bold` | `true` / `false` | `false` |
| `underline` | `true` / `false` | `false` |
| `reverse` | texte blanc sur fond noir, `true` / `false` | `false` |
| `font` | `A` (normale) ou `B` (plus petite) | `A` |
| `size` | 1 à 8 : multiplie la taille (2 = double, 3 = triple…) | `1` |
| `encoding` | `ascii` (accents remplacés par `?`), `latin1`, `utf8` | `ascii` |
| `codeTable` | numéro de table de caractères (ESC t n), pour les accents selon le modèle | — |

```json
{ "type": "text", "data": "MAGASIN DUPONT", "align": "center", "bold": true, "size": 2 }
{ "type": "text", "data": "Téléphone : 0123456789", "encoding": "latin1", "align": "center" }
```
Pour les accents : `encoding: "latin1"` fonctionne sur la plupart des imprimantes ; sinon, essayez `codeTable`
(l'index dépend du modèle, voir sa notice).

**`row`** : plusieurs colonnes sur une même ligne (par exemple article, quantité, prix). La largeur totale est
découpée en **12 unités** ; `width` donne le nombre d'unités de chaque colonne (1 à 12). Les colonnes doivent
totaliser 12 pour remplir la ligne.
```json
{ "type": "row", "columns": [
    { "text": "Article",  "width": 6, "align": "left",  "bold": true },
    { "text": "Qté",      "width": 2, "align": "center", "bold": true },
    { "text": "Prix",     "width": 4, "align": "right", "bold": true }
] }
{ "type": "row", "columns": [
    { "text": "Café",     "width": 6, "align": "left" },
    { "text": "2",        "width": 2, "align": "center" },
    { "text": "5.00",     "width": 4, "align": "right", "size": 2 }
] }
```
Chaque cellule accepte les mêmes champs de style que `text`. Une cellule peut aussi être une image, un code-barres,
un QR code ou du raw : `"type": "image" | "barcode" | "qrcode" | "raw"` dans la cellule (mêmes champs que la commande
correspondante). Le texte est aligné dans sa colonne selon `align`.

**`feed`** : avance le papier de `lines` lignes (0 à 255, défaut 1).
```json
{ "type": "feed", "lines": 2 }
```

**`divider`** : une ligne pleine de caractères sur toute la largeur (48 colonnes).
```json
{ "type": "divider", "text": "-" }
{ "type": "divider", "text": "=" }
```
`text` : le caractère répété (défaut `-`).

**`qrcode`** : QR code. `data` = contenu (URL, texte), `size` = taille des modules de 1 à 8 (défaut 6).
```json
{ "type": "qrcode", "data": "https://exemple.com/recu/42", "size": 6 }
```

**`barcode`** : code-barres. `data` = valeur, `format` :

| `format` | Usage | Exemple de `data` |
|---|---|---|
| `code128` (défaut) | usage général | `ABC-123` |
| `ean13` | produits, 12 ou 13 chiffres | `123456789012` |
| `ean8` | petits produits, 7 ou 8 chiffres | `1234567` |
| `upca` | produits US, 11 ou 12 chiffres | `12345678901` |
| `code39` | lettres majuscules, chiffres, `- . $ / + %` | `ABC123` |
| `code93` | comme code39, plus dense | `ABC123` |

Autres champs : `height` (hauteur en points, 1 à 255, défaut 162), `width` (épaisseur des barres, 2 à 6, défaut 3),
`textPos` (où écrire la valeur : `below` défaut, `above`, `both`, `none`).
```json
{ "type": "barcode", "data": "123456789012", "format": "ean13", "height": 100, "width": 2, "textPos": "below" }
```
Pour `code128`, le bridge ajoute automatiquement le préfixe de jeu B si besoin.

**`image`** : image en noir et blanc (logo, signature). Une seule source :
- `base64` : `"data:image/png;base64,…"` (ou la seule partie base64) ;
- `path` : chemin d'un fichier sur la machine ;
- `url` : adresse d'une image (téléchargée par le bridge).

Champs : `width` en points (8 à 576, défaut 384, donc la largeur du papier 80 mm est 576), `height` (optionnel : sinon proportionnel).
```json
{ "type": "image", "base64": "data:image/png;base64,iVBORw0KGgo…", "width": 300 }
```
Les images sont converties en noir et blanc : les zones claires deviennent blanches, les sombres noires. Un logo
très détaillé peut sortir sombre : préférez un logo simple et contrasté.

**`raw`** : octets bruts envoyés tels quels, pour une commande ESC/POS non prévue ici. `bytes` est une liste de :
nombres (`27`), chaînes hexadécimales (`"0x1B"`) ou texte (`"Bonjour"`).
```json
{ "type": "raw", "bytes": ["0x1B", "0x45", "0x01", "Gras", "0x1B", "0x45", "0x00"] }
```
`0x1B 0x45 0x01` active le gras, `0x1B 0x45 0x00` le désactive. Réservé aux utilisateurs qui connaissent les codes de leur imprimante.

**`cut`** : coupe le papier. Avance de 3 lignes puis coupe. `mode` : `partial` (laisse une languette) ou `full` (coupe complète, défaut).
```json
{ "type": "cut", "mode": "partial" }
```

#### Exemple de ticket complet

```js
var ticket = {
  commands: [
    { type: "text", data: "MAGASIN DUPONT", align: "center", bold: true, size: 2 },
    { type: "text", data: "12 rue de la Paix, Paris", align: "center" },
    { type: "feed", lines: 1 },
    { type: "divider", text: "=" },
    { type: "row", columns: [
        { text: "Article", width: 6, bold: true }, { text: "Qté", width: 2, align: "center", bold: true },
        { text: "Prix", width: 4, align: "right", bold: true } ] },
    { type: "row", columns: [
        { text: "Café", width: 6 }, { text: "2", width: 2, align: "center" }, { text: "5.00", width: 4, align: "right" } ] },
    { type: "divider" },
    { type: "text", data: "TOTAL 5.00 EUR", align: "right", bold: true },
    { type: "feed", lines: 1 },
    { type: "barcode", data: "123456789012", format: "ean13", height: 80 },
    { type: "qrcode", data: "https://exemple.com/recu/42", size: 5 },
    { type: "feed", lines: 2 },
    { type: "cut", mode: "partial" }
  ]
};
WebThermalPrinter.print(printer.address, JSON.stringify(ticket));
```

#### Conseils

- Terminez toujours un ticket par `feed` puis `cut`, sinon la dernière ligne peut rester coincée dans l'imprimante.
- Pour tester une imprimante, utilisez `WebThermalPrinter.test(address)` : il imprime un ticket d'exemple qui couvre toutes les commandes.
- Une commande inconnue (faute de frappe dans `type`) est **ignorée sans erreur** : vérifiez le ticket imprimé.
- Un ticket est envoyé en une fois. Si l'imprimante est débranchée pendant l'envoi, le bridge réessaie pendant 20 s,
  puis signale l'erreur (sans réimprimer une partie déjà reçue).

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

**Exception : l'impression est ouverte à tous les sites.** Les appels suivants sont acceptés depuis **n'importe quelle
origine** : `WebThermalPrinter.getPrinters()` (liste des imprimantes), `print` et les tickets envoyés par les sites
(section 3 bis).
Restent réservés aux origines autorisées : `setDefault` (changer l'imprimante par défaut), et tous les autres appels
(fichiers, série, caméra, cache). Un site qui n'est pas autorisé ne peut donc pas diriger les tickets vers une autre adresse.

---

## 3 bis. Tickets envoyés par un site (imprimante par défaut)

Le site peut demander une impression **sans que l'utilisateur ait à imprimer lui-même**. Le ticket part sur l'imprimante
par défaut du bridge. Deux façons, selon ce que votre serveur renvoie :

**a) Appel `fetch` ou `XMLHttpRequest`** : la réponse porte l'en-tête `X-Printer`. Le corps est le ticket JSON.

```
HTTP/1.1 200 OK
Content-Type: application/json
X-Printer: 1

{"commands":[{"type":"text","data":"Ticket n° 42","align":"center","bold":true},{"type":"cut","mode":"partial"}]}
```

```js
fetch("/api/encaisser", { method: "POST" }).then(function (r) { return r.json(); });
// le bridge voit X-Printer, imprime le corps, la page reçoit la réponse normalement
```

Si le site est sur **une autre origine** que la page, le serveur doit aussi autoriser la lecture de l'en-tête :
`Access-Control-Expose-Headers: X-Printer`. Sinon le navigateur cache l'en-tête et rien ne s'imprime.

**b) Navigation (chargement d'une page)** : un document ne donne pas ses en-têtes au JavaScript. Le serveur met donc le
ticket dans la page, dans un bloc de script de type `application/x-bridge-print+json` :

```html
<script type="application/x-bridge-print+json">
  {"commands":[{"type":"text","data":"Ticket n° 42","align":"center","bold":true},{"type":"cut","mode":"partial"}]}
</script>
```

Le bridge imprime le ticket une fois, au chargement de la page. Un rechargement de la page réimprime : faites générer un
ticket différent à chaque chargement, ou ne laissez pas l'utilisateur recharger cette page.

### Quelle imprimante ?

- **Imprimante par défaut** : enregistrée dans `config.json` (champ `printer`) et réglable dans la fenêtre réglages
  (mode dev, section 5). Les tickets partent sans aucun clic.
- **Aucune imprimante par défaut** (première impression, ou après réinstallation) : une fenêtre s'ouvre et liste les
  imprimantes USB et Bluetooth détectées, plus un champ pour une imprimante réseau (IP et port, 9100 par défaut).
  Le choix est enregistré, et le ticket est imprimé. Annuler n'imprime rien.
- **Imprimante absente** (débranchée, éteinte) : un message d'erreur s'affiche en bas de l'écran, rien n'est imprimé.

### Sécurité et limites

- N'importe quel site peut **imprimer** et lire la liste des imprimantes, mais **ne peut pas changer** l'imprimante par
  défaut : `setDefault` est réservé aux origines autorisées. Si un site non autorisé tente de choisir l'imprimante dans
  la modal, l'enregistrement est refusé et un message s'affiche.
- Il n'y a pas de limite de fréquence ni de limite de nombre de tickets. Un site autorisé ou non peut donc envoyer
  beaucoup de tickets à l'imprimante par défaut.
- Un corps qui n'est pas un ticket valide n'imprime rien (le JSON est vérifié avant l'envoi).
- Testé dans Chrome réel (pages de test, vrai réseau, CORS) : `fetch` avec en-tête, bloc de navigation, cas sans
  en-tête, cas sans imprimante, autre site, modal de choix. Testé jusqu'à l'envoi des octets sur un socket réel.
  **Non testé** : une vraie imprimante, `XMLHttpRequest`, et le refus de `setDefault` dans l'application native.
  Procédure : `tests/manuel/SCENARIOS.md`.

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
  "filesRoot": "",
  "printer": { "type": "network", "host": "192.168.1.50", "port": 9100 }
}
```
`filesRoot` vide = dossier par défaut `files` dans le même dossier de données. `printer` = imprimante par défaut :
`{"type": "usb", "address": "usb:0416:5011"}`, `{"type": "bluetooth", "address": "…"}` ou `{"type": "network", "host", "port"}` ;
`null` = aucune (la première impression demande de choisir). Un fichier illisible est ignoré (et signalé dans les logs).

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
3. Le clic ouvre la fenêtre **Réglages du bridge** : page de départ, origines autorisées, dossier des fichiers,
   imprimante par défaut (liste des imprimantes détectées ou adresse IP) et bouton **Imprimer un test**.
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
| Page « Pas de connexion » | Le serveur du site est injoignable | Normal : la page revient toute seule dès que le site répond. |
| Impression qui échoue en « usb write » après plusieurs secondes | Imprimante débranchée pendant l'envoi | Vérifier le câble et le hub USB ; le bridge réessaie 20 s avant d'échouer. |
| Une imprimante disparaît puis réapparaît | Hub USB instable (tablettes) | Normal : l'imprimante reste affichée pendant 8 s après sa disparition. |
| Caméra refusée | Autorisation système | macOS : Réglages Système → Confidentialité → Caméra. Windows : Paramètres → Confidentialité → Caméra. |
| `WebFS` : « path not allowed » | Chemin avec `..` ou absolu hors dossier | Utiliser un chemin relatif (`ventes/a.txt`). |
| Appel sans réponse / erreur « not allowed from … » | Origine non autorisée | Ajouter l'origine dans les réglages (section 3). Le message d'erreur est renvoyé à la page. |
| Ticket `X-Printer` d'un autre site non imprimé | En-tête caché par le navigateur | Le serveur doit renvoyer `Access-Control-Expose-Headers: X-Printer`. |
| Ticket non imprimé, aucune modal | Pas d'imprimante par défaut et réponse sans en-tête | Vérifier l'en-tête `X-Printer` ou le bloc `application/x-bridge-print+json`. |
| « Enregistrement impossible » dans la modal | Le site n'est pas une origine autorisée (changer l'imprimante est réservé) | Ajouter le site dans les origines autorisées (réglages), ou choisir l'imprimante depuis les réglages. |
| « Impression impossible : no-printer » | Aucune imprimante par défaut | Choisir une imprimante dans les réglages (mode dev) ou à la première impression. |

**Où voir les erreurs** : le fichier **`bridge.log`** dans le dossier de données (même dossier que `config.json`, voir section 4).
Il contient la page de départ, les origines, les appels refusés et les erreurs de fenêtre. Il est remis à zéro au-delà de 1 Mo.
Sous macOS et Linux, les mêmes lignes s'affichent aussi dans le terminal.

---

## 8. Limites connues

- Pas de signature de code Windows ni de notarisation macOS : des avertissements système sont normaux à l'installation.
- Le journal `bridge.log` n'est pas envoyé automatiquement : il faut le récupérer sur la machine.
- Bluetooth : Linux seulement. Port série : Linux et macOS seulement.
- `WebSerial.listen` ne ferme pas le port côté système (il arrête seulement l'écoute côté page).
- Pas de mise à jour automatique : il faut réinstaller la nouvelle version.
- `clearClientCertPreferences` ne fait rien.
- Impressions ouvertes à tous les sites, sans limite de fréquence ni de nombre de tickets (section 3 bis).
- Le mode dev (⚙ et fenêtre réglages) n'est pas testé à l'écran dans l'application native : seule la page réglages est testée.

---

## 9. Pour les développeurs

```
cargo test                          # tests (Linux : apt install libwebkit2gtk-4.1-dev libgtk-3-dev libudev-dev)
python3 tests/manuel/check_pages.py # déclencheurs de tickets (Chrome headless)
python3 tests/manuel/server.py &    # serveur de test, puis :
pip install websocket-client && python3 tests/manuel/browser_check.py   # vraie Chrome, vraies pages (12 contrôles)
cargo build --release
BRIDGE_DEV=1 cargo run -- https://votre-app.exemple.com
```

- `src/` : le navigateur (`main.rs`), la configuration (`config.rs`), et la bibliothèque `bridge` (imprimantes, série, fichiers).
- `assets/` : le script injecté dans les pages (`shim.js`, `js_bridge.js`), la page de test, la page hors ligne et la page réglages.
- `packaging/` : création des paquets (`make-macos.sh`, `make-deb.sh`, `windows.iss`).
- `tests/manuel/` : serveur de test, contrôles Chrome et procédure de test à la main (`SCENARIOS.md`).
- `.github/workflows/release.yml` : compile et publie. Un tag `vX.Y.Z` publie la release :
  `git tag vX.Y.Z && git push origin vX.Y.Z` (mettre aussi `version` dans `Cargo.toml`). Un lancement manuel compile sans publier.
- Signature Windows : si les secrets `WIN_CERT_PFX_B64` et `WIN_CERT_PASSWORD` sont définis, l'exe et l'installeur sont signés.
