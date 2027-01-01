# Astral Menu

A bundle of client mods for Horizon in a single `.hmod` — a bit like Lunar Client or OneClient group their mods: press the menu key (Right Shift by default) for a OneClient-shaped menu over the world (Horizon-coloured sidebar, searchable sortable card grid under category tabs, one detail page per module with switches and sliders, animated open/page/tab transitions), each module also gets its own key (Options > Controls) and its settings on the mod's page (Options > Mods > Astral Menu, grouped in sections per module). There is no status HUD listing the modules on purpose: when a real HUD module lands (FPS counter, coordinates…), it will draw in a corner, and only HUD modules will.

Modules so far:

- **Zoom** (ported from [Zoooom](https://github.com/Axtraa/zoooom)): hold a key (Z by default) to zoom in, turn the mouse wheel while holding it to zoom further in or out (1.25x to 10x); the arms are not drawn while zooming.
- **Fullbright**: press a key (B by default) to toggle full brightness. This is Horizon's own switch (the same one as in Video Settings): Horizon holds it off on other people's servers (remote servers such as Hypixel included — the game forces the renderer back to regular light there, for every mod), and there is nothing a mod can do about that through the API. With **Gamma max on servers** on (default), the mod then raises the vanilla Brightness option to its maximum instead, restoring your previous brightness when you leave the server or turn Fullbright off. On top of that, **Gamma boost** (1.0 to 3.0, default 1.5) runs a small post-effect shader (`pow(color, 1/boost)`) over the world in exactly that situation — past what the slider allows, still client-side only. Not quite the native fullbright, but much brighter caves everywhere.

## Install

Copy `astral_menu.hmod` (built by GitHub Actions, see the repo's Actions tab) into the game folder's `horizon-mods/` (in the launcher: **Open folder** in the instance's ⋮ menu), and enable it with a line `mod.astral_menu:true` in `horizon-mods.txt`. It is a WebAssembly mod. Note: it replaces Zoooom (same zoom, settings now under `astral_menu/` — your Zoooom settings are not carried over), and running both at once would fight over the Zoom key.

## Settings

- **Menu:** Right Shift opens the menu (click a card for its settings, its name bar to flip it in place, the star to favorite it; Ctrl+K focuses search; Esc goes back a page; the sidebar's Settings opens the full settings page). The panel and the settings page write the same settings.
- **Keys:** Options > Controls, under Astral Menu. Kept as `key.astral_menu.…` in `horizon-mods.txt`.
- **Options > Mods > Astral Menu > Config:** each module on/off, starting zoom (2x to 10x, default 4x), smooth zoom, slower turning, hide the HUD while zooming, middle click resets, and the Fullbright state. Kept in `horizon-mods/.horizon-mod-data/astral_menu/`.

**Multiplayer.** Some servers disallow zoom, hidden HUDs or other client features, and an anticheat may flag them: check the server's rules before you use this mod on a server you don't run.

## Build

With [`cargo horizon-mod`](https://github.com/horizon-rust/horizon/tree/main/docs/modding):

```sh
cargo test                       # the zoom / fullbright / menu logic
cargo horizon-mod build --wasm   # target/horizon-mod/astral_menu.hmod
cargo horizon-mod check
```

## Licence

MIT, see [LICENSE](LICENSE).
