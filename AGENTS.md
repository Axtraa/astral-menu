# Astral Menu — agent notes

Rust/WASM Horizon (Minecraft) client mod, single crate: all logic in `src/lib.rs`
(modules `zoom`, `fullbright`, `theme`, `menu`), built to `astral_menu.hmod`.
User-facing replies in French; code, comments, commits and docs in English.

## Build & test

- No local Rust toolchain is expected. Builds run on GitHub Actions
  (`.github/workflows/build.yml`): build → `cargo horizon-mod check` → upload
  artifact `astral_menu.hmod` → `cargo test`. Push to trigger; iterate on CI logs
  (`gh run view <id> --log-failed`).
- Commands (README): `cargo test` (pure logic in `#[cfg(test)]`; needs
  `.horizon/sdk/` fetched first by any `cargo horizon-mod` command),
  `cargo horizon-mod build --wasm`, `cargo horizon-mod check`.
- Pure logic is extracted into testable functions (`zoom::State`, `fullbright::Sync`,
  `menu::visible_modules`, layouts, `slider_value`, colour helpers) — keep new logic
  in that shape so it is unit-tested without a game.
- `astral_menu.hmod` at the repo root is a downloaded artifact, untracked. Don't commit it.

## SDK pin (the #1 gotcha)

- The SDK rev is pinned in **two** places that must match: `Cargo.toml`
  `[package.metadata.horizon] sdk` and the `rev=` in `.github/workflows/build.yml`.
  Currently `b7fad5b…` (Horizon Nightly 2026-12-31).
- The built `.hmod` declares `made_for` that rev and links host calls by name+hash.
  When the user updates their launcher Nightly, re-pin **both** to that build's commit
  and rebuild, or hooks silently misbehave. `cargo horizon-mod update` moves the pin.

## The mutex rule (cost us a day)

State is a wasm `Mutex` that **panics on recursive acquisition and stops the whole mod group**
(log: `cannot recursively acquire mutex … stopped its group`). Therefore:

- Never re-lock while a guard from an `if let`/`if` condition is still in scope — read into
  a plain local in its own statement first, then act.
- Never hold the lock across a host call (host calls can re-enter this mod's hooks).
- Pattern used everywhere: short own statements like `let x = self.state().field;` /
  `let next = self.state().sync.next(w); if let Some(on) = next { … }`.

## Hooks: host mutability differs per hook

Examples that compiled: `client_tick_pre`/`setting_changed` get `&mut dyn ClientHost`;
`screen_mouse_button_pressed_pre`, `screen_render_post`, `mod_post_effects` get `&dyn`.
When a call needs `&mut` (e.g. `mod_screen_close`, `open_mod_settings`, `set_fullbright`)
inside a `&dyn` hook, store a pending flag in `State` and apply it next tick.
`#[mod_api::horizon_mod]` subscribes exactly the hooks implemented in the one `impl Hooks`.

## Modules & settings

- Mod id `astral_menu`; settings in `horizon-mods/.horizon-mod-data/astral_menu/`;
  keys as `key.astral_menu.*` in `horizon-mods.txt`; enable line `mod.astral_menu:true`.
- Zoom is ported from the user's Zoooom (`/home/lucas/Dev/Zoooom`) — behaviour/settings
  names changed here (`zoom_level`, …), don't "restore" the old names.
- Settings pages: `categorize_setting` groups by module; `show_setting_when_choice`
  hides sub-settings while their module is off. `set_setting` invalidates the game's
  typed-read cache; the settings page also fires `setting_changed` (use it to react).
- The ClickGUI is the mod's own screen: `mod_screen_open(ID)` (Right Shift key),
  drawn in `screen_render_post`, clicks in `screen_mouse_button_pressed_pre`.
  There is deliberately **no** status HUD for Zoom/Fullbright.

## Fullbright on remote servers (Hypixel etc.)

Horizon holds its native Fullbright off (`fullbright_held`, recomputed every tick) on
any remote server — indirect workarounds in the mod, in order:

1. `set_fullbright` (native switch) — works solo/LAN-host only.
2. Gamma fallback: `set_client_option(Brightness, 1.0)`, saving/restoring the player's
   previous value (`fb_gamma_saved`).
3. Gamma-boost post-effect chain: `assets/astral_menu/post_effect/gamma_boost.json` +
   `assets/astral_menu/shaders/post/gamma_boost.fsh`, requested per frame via
   `mod_post_effects` only while Fullbright is wanted but not shown.
   Chain gotchas learned from the game log: the `blit` pass needs its `BlitConfig`
   uniforms declared; samplers are named `<sampler_name>Sampler` (`InSampler`);
   the reserved block is `layout(std140) uniform HorizonModEffect { vec4 Cue; };`.

## Deploy & debug (user's machine is Windows, this shell is WSL2)

- Game folder: `/mnt/c/Users/lucas/AppData/Roaming/horizon/` — mods go in
  `horizon-mods/`, enable line in `horizon-mods.txt` beside it.
- After a green CI run: download the artifact (`gh run download <id> --name astral_menu.hmod`)
  and copy it over that folder's `astral_menu.hmod`; verify with `md5sum`.
- Game log: `…/horizon/logs/latest.log` — grep `astral|panicked|gamma_boost|post effect`
  first when "nothing works". A stopped mod group = instant total failure, check there first.
- Keyboard is AZERTY: `key.keyboard.z` is the physical US-Z position (bottom-row W);
  the user's bindings live in `horizon-mods.txt` (e.g. fullbright = J). Don't "fix" defaults blindly.

## Commits

Conventional Commits, short subject (`feat: …`, `fix: …`). Never commit/push unless asked;
the user's global rules in `~/.config/opencode/AGENTS.md` apply (pre-push diff review).
