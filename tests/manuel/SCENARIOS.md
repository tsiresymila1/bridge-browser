# Tests manuels : tickets et imprimante

Ce qui est testé automatiquement, à lancer avant tout test manuel :

```
cargo test                                  # envoi réel d'octets sur un socket, imprimante injoignable
python3 tests/manuel/check_pages.py         # déclencheurs de tickets (Chrome headless, shim.js réel)
python3 tests/manuel/server.py &            # serveur de test (à lancer avant le script suivant)
python3 tests/manuel/browser_check.py       # vraie Chrome, vraies pages, vrai réseau et CORS (10 + 2 contrôles)
```

`browser_check.py` remplace seulement le pont natif (`window.ipc`) par un simulateur qui enregistre chaque appel.
Tout le reste est réel : pages, `fetch`, en-têtes, CORS, `shim.js`, `js_bridge.js`, DOM et captures d'écran.
Il ne couvre pas : le clic réel dans la fenêtre Rust, la vérification d'origine côté Rust (T8), et une vraie imprimante.
Ces points se testent avec les scénarios ci-dessous.

## Préparation

Dans trois terminaux, depuis la racine du projet `bridge-browser` :

```
# 1. faux imprimante réseau : enregistre ce qu'elle reçoit (port 9100)
nc -l 9100 > /tmp/ticket.bin

# 2. serveur de test : site principal :8000 et autre site :8001
python3 tests/manuel/server.py

# 3. bridge en mode dev, avec une configuration de test (ne touche pas à tes vrais réglages)
export BRIDGE_CONFIG=/tmp/bbtest-config.json BRIDGE_DEV=1
rm -f /tmp/bbtest-config.json
./target/release/bridge-browser http://127.0.0.1:8000/
```

Après chaque impression, `/tmp/ticket.bin` doit commencer par les octets `1b 40` (ESC @, réinitialisation) :
`xxd /tmp/ticket.bin | head -1`. Pour repartir de zéro : `rm /tmp/ticket.bin` puis relancer `nc`.

## Scénarios

| # | Action | Attendu |
|---|---|---|
| T1 | La fenêtre s'ouvre sur la page de test | Bouton ⚙ en bas à droite ; le texte affiche « reçu … caractères » |
| T2 | ⚙ → Imprimante : « Imprimante réseau (IP) », IP `127.0.0.1`, port `9100` → Enregistrer → « Imprimer un test » | Message « Test envoyé » ; `ticket.bin` commence par `1b 40` |
| T3 | Page de test (`/`) : au chargement, elle appelle `/ticket` (en-tête X-Printer) | Un ticket de plus dans `ticket.bin`, sans fenêtre |
| T4 | Ouvrir `http://127.0.0.1:8000/ticket-noheader` puis appeler `fetch('/ticket-noheader')` depuis la console | Rien d'imprimé |
| T5 | Ouvrir `http://127.0.0.1:8000/nav` | Un ticket imprimé au chargement, une seule fois |
| T6 | ⚙ → Imprimante : « — aucune — » → Enregistrer. Recharger `/`, puis `fetch('/ticket')` | Une fenêtre « Choisir l'imprimante » apparaît. Choisir « IP » `127.0.0.1` port `9100` → le ticket est imprimé et le réglage est enregistré (vérifier `/tmp/bbtest-config.json`) |
| T7 | Ouvrir `http://localhost:8001/` (autre site, origine non autorisée) | « reçu … » (le site lit le ticket) ; un ticket est imprimé (les impressions sont ouvertes à tous les sites) |
| T8 | Sur `http://localhost:8001/`, appeler `WebFS.listDir("/")` depuis la console | Refusé : « not allowed from http://localhost:8001 … » |
| T8b | Sur `http://localhost:8001/` (sans imprimante par défaut) : appeler `WebThermalPrinter.getPrinters()` puis `setDefault` | `getPrinters` répond la liste ; `setDefault` est refusé : « not allowed from http://localhost:8001 … » (le réglage ne change pas) |
| T9 | ⚙ → Imprimante réseau, IP `127.0.0.1`, port `9` → « Imprimer un test » | Message d'erreur en rouge ; rien dans `ticket.bin` |
| T10 | Lire `bridge.log` dans le dossier de données | Contient les appels refusés (T8) et les erreurs (T9) |

## Si un test échoue

- `bridge.log` (dossier de données) : appels refusés, erreurs d'impression, erreurs de fenêtre.
- `ticket.bin` vide ou absent : l'impression n'est pas arrivée. Vérifier que `nc` écoute toujours sur 9100.
- Console de la page : clic droit → Inspecter, si disponible.
