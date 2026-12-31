# Astral Menu

A bundle of client mods for Horizon in a single `.hmod` — a bit like Lunar Client or OneClient group their mods, but the Horizon way: Horizon has no ClickGUI screen for WebAssembly mods, so each module gets its own key (Options > Controls) and its own settings on the mod's page (Options > Mods > Astral Menu), plus a small HUD listing what is on.

Modules so far:

- **Zoom** (ported from [Zoooom](https://github.com/Axtraa/zoooom)): hold a key (Z by default) to zoom in, turn the mouse wheel while holding it to zoom further in or out (1.25x to 10x); the arms are not drawn while zooming.
- **Fullbright**: press a key (B by default) to toggle full brightness. This is Horizon's own switch (the same one as in Video Settings): Horizon holds it off on other people's servers, and there is nothing the mod can do about that — your setting is kept and applied as soon as you are back in a world of your own.
- **HUD**: a small box in a corner of the screen listing the modules that are on (and the current zoom factor), movable to any corner.

## Install

Copy `astral_menu.hmod` (built by GitHub Actions, see the repo's Actions tab) into the game folder's `horizon-mods/` (in the launcher: **Open folder** in the instance's ⋮ menu), and enable it with a line `mod.astral_menu:true` in `horizon-mods.txt`. It is a WebAssembly mod. Note: it replaces Zoooom (same zoom, settings now under `astral_menu/` — your Zoooom settings are not carried over), and running both at once would fight over the Zoom key.

## Settings

- **Keys:** Options > Controls, under Astral Menu. Kept as `key.astral_menu.…` in `horizon-mods.txt`.
- **Options > Mods > Astral Menu > Config:** each module on/off, starting zoom (2x to 10x, default 4x), smooth zoom, slower turning, hide the HUD while zooming, middle click resets, the Fullbright state, and the HUD on/off and its corner. Kept in `horizon-mods/.horizon-mod-data/astral_menu/`.

**Multiplayer.** Some servers disallow zoom, hidden HUDs or other client features, and an anticheat may flag them: check the server's rules before you use this mod on a server you don't run.

## Build

With [`cargo horizon-mod`](https://github.com/horizon-rust/horizon/tree/main/docs/modding):

```sh
cargo test                       # the zoom / fullbright / HUD logic
cargo horizon-mod build --wasm   # target/horizon-mod/astral_menu.hmod
cargo horizon-mod check
```

## Licence

MIT, see [LICENSE](LICENSE).
