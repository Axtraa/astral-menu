# Astral Menu

Un bundle de mods client pour Horizon, dans un seul `.hmod` — un peu comme Lunar Client ou OneClient regroupent leurs mods, mais à la sauce Horizon : Horizon n'a pas d'écran « ClickGUI » pour les mods WASM, donc chaque module a sa touche (Options > Controls) et ses réglages sur la page du mod (Options > Mods > Astral Menu), plus un petit HUD qui liste ce qui est activé.

Modules actuels :

- **Zoom** (porté de [Zoooom](https://github.com/Axtraa/zoooom)) : maintiens la touche (Z par défaut) pour zoomer, molette pendant le maintien pour zoomer plus ou moins (1,25x à 10x), les bras ne sont pas dessinés pendant le zoom.
- **Fullbright** : une touche (B par défaut) pour activer/désactiver la luminosité maximale. C'est l'interrupteur natif d'Horizon (le même que dans Paramètres vidéo) : Horizon le désactive sur les serveurs des autres, le mod n'y peut rien — ton réglage est conservé et appliqué dès que tu reviens dans ton monde.
- **HUD** : une boîte en coin d'écran qui liste les modules actifs (et le facteur de zoom en cours), déplaçable dans les 4 coins.

## Install

Copie `astral_menu.hmod` (construit par GitHub Actions, onglet Actions du repo) dans le dossier `horizon-mods/` du dossier du jeu (dans le lanceur : **Open folder** dans le menu ⋮ de l'instance), et active-le avec une ligne `mod.astral_menu:true` dans `horizon-mods.txt`. C'est un mod WebAssembly.

## Réglages

- **Touches :** Options > Controls, sous « Astral Menu ». Conservées en `key.astral_menu.…` dans `horizon-mods.txt`.
- **Options > Mods > Astral Menu > Config :** activation de chaque module, zoom de départ (2x à 10x, défaut 4x), zoom fluide, rotation plus lente, masquer le HUD pendant le zoom, clic molette = reset, état du Fullbright, HUD on/off et son coin. Conservés dans `horizon-mods/.horizon-mod-data/astral_menu/`.

Note : ce mod remplace Zoooom (même Zoom, nouveaux réglages sous `astral_menu/` — tes anciens réglages Zoooom ne sont pas repris, et les deux mods en même temps se marcheraient dessus pour la touche Zoom).

**Multijoueur.** Certains serveurs interdisent le zoom, les HUD masqués ou d'autres fonctionnalités client, et un anticheat peut les détecter : vérifie les règles du serveur avant d'utiliser ce mod sur un serveur que tu ne gères pas.

## Build

Avec [`cargo horizon-mod`](https://github.com/horizon-rust/horizon/tree/main/docs/modding) :

```sh
cargo test                       # la logique zoom / fullbright / HUD
cargo horizon-mod build --wasm   # target/horizon-mod/astral_menu.hmod
cargo horizon-mod check
```

## Licence

MIT, voir [LICENSE](LICENSE).
