//! Astral Menu: several client mods in one Horizon mod, the way Lunar Client or OneClient bundle
//! theirs: Zoom (ported from Zoooom) and FullBright, each with its own key in Options > Controls
//! and its own settings on this mod's page in Options > Mods, plus a small HUD listing what is on.
//! The menu key (Right Shift by default) opens this mod's own screen (`mod_screen_open`): a
//! clickable panel over the world, drawn in `screen_render_post`, whose rows flip the same
//! settings the Options > Mods page shows, grouped in sections there.
//! Settings live in `horizon-mods/.horizon-mod-data/astral_menu/`, the keys as `key.astral_menu.…`
//! lines in `horizon-mods.txt`, and the mod itself is switched by `mod.astral_menu:true` there.
use std::sync::Mutex;

use mod_api::{
    ClientHost, ClientTickPostEvent, ClientTickPreEvent, Flow, Hooks, KeyConflictContext,
    KeyRegistration, MouseButtonPreEvent, MouseScrollingEvent, RegistrationContext, Registrar,
    RenderGuiPostEvent, RenderGuiPreEvent, RenderHandEvent, ScreenMouseButtonPressedPreEvent,
    ScreenRenderPostEvent, SettingChangedEvent, SettingSpec, SettingValue, ZoomEvent,
};

/// The mod's id: its settings folder and its keys' lines.
pub const ID: &str = "astral_menu";

/// Every setting the player picks on the mod's page in Options > Mods, grouped by module:
/// `zoom` switches the Zoom module off (its sub-settings only apply while it is on), `fullbright`
/// is the FullBright module's state (the key flips it, the page shows it), `hud` and `hud_corner`
/// place the list of what is on.
pub fn settings() -> [SettingSpec; 9] {
    [
        SettingSpec::toggle("zoom", "astral_menu.setting.zoom", true)
            .tooltip("astral_menu.setting.zoom.tooltip"),
        SettingSpec::range(
            "zoom_level",
            "astral_menu.setting.zoom_level",
            zoom::LEVEL_MIN,
            zoom::LEVEL_MAX,
            1.0,
            zoom::LEVEL_DEFAULT,
        )
        .tooltip("astral_menu.setting.zoom_level.tooltip"),
        SettingSpec::toggle("zoom_smooth", "astral_menu.setting.zoom_smooth", true)
            .tooltip("astral_menu.setting.zoom_smooth.tooltip"),
        SettingSpec::toggle("zoom_sensitivity", "astral_menu.setting.zoom_sensitivity", true)
            .tooltip("astral_menu.setting.zoom_sensitivity.tooltip"),
        SettingSpec::toggle("zoom_hide_hud", "astral_menu.setting.zoom_hide_hud", false)
            .tooltip("astral_menu.setting.zoom_hide_hud.tooltip"),
        SettingSpec::toggle("zoom_middle_reset", "astral_menu.setting.zoom_middle_reset", false)
            .tooltip("astral_menu.setting.zoom_middle_reset.tooltip"),
        SettingSpec::toggle("fullbright", "astral_menu.setting.fullbright", false)
            .tooltip("astral_menu.setting.fullbright.tooltip"),
        SettingSpec::toggle("hud", "astral_menu.setting.hud", true)
            .tooltip("astral_menu.setting.hud.tooltip"),
        SettingSpec::choice(
            "hud_corner",
            "astral_menu.setting.hud_corner",
            hud::CORNERS.map(|(_, name)| format!("astral_menu.corner.{name}")),
            0,
        )
        .tooltip("astral_menu.setting.hud_corner.tooltip"),
    ]
}

/// Zoom, ported from Zoooom: hold the key (Z by default) to zoom in, turn the mouse wheel while
/// holding it to zoom further in or out (1.25x to 10x); the arms are not drawn while zooming.
mod zoom {
    /// The zoom key's id within the mod.
    pub const KEY: &str = "zoom";
    pub const DEFAULT_KEY: &str = "key.keyboard.z";
    /// The starting zoom's range, and its default.
    pub const LEVEL_MIN: f64 = 2.0;
    pub const LEVEL_MAX: f64 = 10.0;
    pub const LEVEL_DEFAULT: f64 = 4.0;
    /// The wheel's limits.
    const MIN: f32 = 1.25;
    const MAX: f32 = 10.0;
    /// The middle mouse button.
    const MIDDLE: i32 = 2;
    /// Each wheel step multiplies the zoom by this.
    const STEP: f32 = 1.25;

    /// The settings in effect for one hold of the key.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Settings {
        pub level: f32,
        pub smooth: bool,
        pub sensitivity: bool,
        pub hide_hud: bool,
        pub middle_reset: bool,
    }

    impl Default for Settings {
        fn default() -> Self {
            Self {
                level: LEVEL_DEFAULT as f32,
                smooth: true,
                sensitivity: true,
                hide_hud: false,
                middle_reset: false,
            }
        }
    }

    /// The key's state: the zoom while it is held, none when it is up.
    #[derive(Debug, Default)]
    pub struct State {
        held: Option<(f32, Settings)>,
    }

    /// The key as the game reads it now.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Key {
        pub down: bool,
        /// The settings a hold starts with, when one may start now (playing, no screen open, the
        /// module on); none otherwise.
        pub start: Option<Settings>,
    }

    fn starting_zoom(settings: &Settings) -> f32 {
        settings.level.clamp(MIN, MAX)
    }

    impl State {
        /// Whether a press would start a hold now: the key is up in this state.
        pub fn idle(&self) -> bool {
            self.held.is_none()
        }

        /// Follows the key: a hold starts at `key.start`'s starting zoom; letting go ends it.
        pub fn key(&mut self, key: Key) {
            if !key.down {
                self.held = None;
            } else if self.held.is_none()
                && let Some(settings) = key.start
            {
                self.held = Some((starting_zoom(&settings), settings));
            }
        }

        /// Scaled wheel steps (up is positive, fractions from a touchpad included): true when the
        /// key is held and they zoom.
        pub fn wheel(&mut self, steps: f32) -> bool {
            let Some((zoom, _)) = &mut self.held else {
                return false;
            };
            *zoom = (*zoom * STEP.powf(steps)).clamp(MIN, MAX);
            true
        }

        /// A wheel event: the key as it is at this event first, so a press or release since the last
        /// tick counts, then the wheel. True when it zooms instead of moving the hotbar.
        pub fn scroll(&mut self, key: Key, steps: f32) -> bool {
            self.key(key);
            self.wheel(steps)
        }

        /// A press of the middle button: back to the starting zoom, when the key is held and the
        /// player turned this on. True when it does that instead of picking a block.
        pub fn middle(&mut self) -> bool {
            match &mut self.held {
                Some((zoom, settings)) if settings.middle_reset => {
                    *zoom = starting_zoom(settings);
                    true
                }
                _ => false,
            }
        }

        /// Whether the HUD is away: only while the key is held, and only if the player turned it on.
        pub fn hides_hud(&self) -> bool {
            self.held.is_some_and(|(_, settings)| settings.hide_hud)
        }

        /// Whether the first-person arms/hands are away: always while the key is held, so they
        /// don't fill the zoomed view (the held item goes with the hand it is in).
        pub fn hides_hands(&self) -> bool {
            self.held.is_some()
        }

        /// The zoom in effect, none when the key is up.
        pub fn view(&self) -> Option<mod_api::Zoom> {
            let (factor, settings) = self.held?;
            Some(mod_api::Zoom {
                factor,
                smooth: settings.smooth,
                turn: if settings.sensitivity { 1.0 / factor } else { 1.0 },
            })
        }
    }

    /// The middle mouse button's index, for the hook that reads it.
    pub const MIDDLE_BUTTON: i32 = MIDDLE;
}

/// FullBright: Horizon's own switch (`ClientHost::fullbright` / `set_fullbright`), held off by
/// the game on other people's servers. This module keeps the game's switch and this mod's
/// `fullbright` setting on the same value, whichever of the two the player flips: the key
/// (B by default) and the settings page write the setting, each tick applies it to the game.
mod fullbright {
    /// The toggle key's id within the mod, and its default.
    pub const KEY: &str = "fullbright";
    pub const DEFAULT_KEY: &str = "key.keyboard.b";
    /// The setting that holds the module's state.
    pub const SETTING: &str = "fullbright";

    /// Whether this tick's key reading is a fresh press: a click landed and the key was not
    /// already down (holding it, or the keyboard's repeats of a held key, toggles once).
    pub fn pressed(clicked: bool, was_down: bool) -> bool {
        clicked && !was_down
    }

    /// What this module last got the game to take, so a value already in effect is not set again
    /// every tick, and a refusal (the game holding FullBright off on another's server) is retried
    /// until it takes.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub struct Sync {
        applied: Option<bool>,
    }

    impl Sync {
        /// The value to set on the game, when what is wanted is not what was last taken.
        pub fn next(&self, wanted: bool) -> Option<bool> {
            (self.applied != Some(wanted)).then_some(wanted)
        }

        /// Records whether setting `on` took.
        pub fn settled(&mut self, on: bool, ok: bool) {
            if ok {
                self.applied = Some(on);
            }
        }

        /// The value to set when the mod is turned off: off, but only when this module turned it
        /// on (the player may have switched the game's own FullBright on themselves).
        pub fn release(&self) -> Option<bool> {
            (self.applied == Some(true)).then_some(false)
        }
    }
}

/// The HUD box listing what is on, in a corner of the screen.
mod hud {
    use mod_api::Corner;

    /// Translucent black box (`0x78000000`), opaque white text, light yellow for FullBright.
    pub const BACKGROUND: u32 = 0x7800_0000;
    pub const INK: u32 = 0xFFFF_FFFF;
    pub const ACCENT: u32 = 0xFFFF_E082;
    /// A line's height and the box's padding, in GUI pixels.
    pub const LINE: f32 = 11.0;
    pub const PADDING: f32 = 2.0;
    /// The corners in the order of the `hud_corner` setting's options.
    pub const CORNERS: [(Corner, &str); 4] = [
        (Corner::TopLeft, "top_left"),
        (Corner::TopRight, "top_right"),
        (Corner::BottomLeft, "bottom_left"),
        (Corner::BottomRight, "bottom_right"),
    ];

    /// The box around lines whose widest is `width` GUI pixels: `[w, h]`.
    pub fn box_size(width: f32, lines: usize) -> [f32; 2] {
        [width + 2.0 * PADDING, lines as f32 * LINE + 2.0 * PADDING]
    }

    /// What the box says: the modules that are on, Zoom with its factor while the key is held.
    /// Text is drawn later, in English like the other mods' HUDs; the names are the modules'.
    pub fn lines(
        zoom_on: bool,
        zoom_factor: Option<f32>,
        fullbright_on: bool,
    ) -> Vec<(String, u32)> {
        let mut lines = Vec::new();
        if zoom_on {
            let text = match zoom_factor {
                Some(factor) => format!("Zoom x{factor:.1}"),
                None => "Zoom".to_owned(),
            };
            lines.push((text, INK));
        }
        if fullbright_on {
            lines.push(("FullBright".to_owned(), ACCENT));
        }
        lines
    }
}

/// The ClickGUI: this mod's own screen (`mod_screen_open`), a panel of clickable rows over the
/// world. The layout is a pure function of the screen's rect and the settings' values, so the
/// drawing and the click handling agree on every rect; rows appear only while their module does.
mod menu {
    use mod_api::ClientHost;

    /// The menu key's id within the mod, and its default (Right Shift, Lunar's).
    pub const KEY: &str = "menu";
    pub const DEFAULT_KEY: &str = "key.keyboard.right.shift";

    /// Panel colours (ARGB): dark blue-grey panel, lighter header, green ON / grey OFF.
    pub const BACKGROUND: u32 = 0xE612_1418;
    pub const HEADER: u32 = 0xFF2A_2F3A;
    pub const HOVER: u32 = 0x33FF_FFFF;
    pub const INK: u32 = 0xFFFF_FFFF;
    pub const ON: u32 = 0xFF7C_FC9A;
    pub const OFF: u32 = 0xFF9A_A0A6;
    /// The panel's width, and its rows' heights and padding, in GUI pixels.
    pub const PANEL_W: f32 = 210.0;
    pub const TITLE_H: f32 = 20.0;
    pub const HEADER_H: f32 = 15.0;
    pub const ROW_H: f32 = 16.0;
    pub const FOOTER_H: f32 = 15.0;
    pub const PAD: f32 = 6.0;
    /// The left mouse button's GLFW index.
    pub const LEFT: i32 = 0;

    /// The settings' values a panel is laid out from: read fresh for the drawing and for a click.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Values {
        pub zoom: bool,
        pub zoom_level: f64,
        pub fullbright: bool,
        pub hud: bool,
        pub hud_corner: usize,
    }

    impl Values {
        pub fn read(host: &dyn ClientHost) -> Self {
            Self {
                zoom: host.setting_bool("zoom").unwrap_or(true),
                zoom_level: host
                    .setting_f64("zoom_level")
                    .unwrap_or(super::zoom::LEVEL_DEFAULT)
                    .clamp(super::zoom::LEVEL_MIN, super::zoom::LEVEL_MAX),
                fullbright: host.setting_bool("fullbright").unwrap_or(false),
                hud: host.setting_bool("hud").unwrap_or(true),
                hud_corner: host
                    .setting_choice("hud_corner")
                    .map_or(0, |i| i as usize)
                    .min(super::hud::CORNERS.len() - 1),
            }
        }

        /// Whether the toggle setting `key` is on.
        pub fn toggle(&self, key: &str) -> bool {
            match key {
                "zoom" => self.zoom,
                "fullbright" => self.fullbright,
                "hud" => self.hud,
                _ => false,
            }
        }
    }

    /// What a click on a row does.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum Action {
        /// A section heading: draws, never acts.
        Header,
        /// Flips the named toggle setting.
        Toggle(&'static str),
        /// Steps the named range setting: the row's left third steps down, its right third up.
        Range(&'static str),
        /// Advances the named choice setting to its next option.
        Cycle(&'static str),
    }

    /// One drawn row and the rect a click must land in.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Row {
        pub rect: [f32; 4],
        pub action: Action,
        pub label: &'static str,
    }

    /// Whether `point` ([x, y] GUI pixels) is inside `rect` ([x, y, w, h]).
    pub fn inside(point: [f32; 2], rect: [f32; 4]) -> bool {
        point[0] >= rect[0]
            && point[0] < rect[0] + rect[2]
            && point[1] >= rect[1]
            && point[1] < rect[1] + rect[3]
    }

    /// The rows under the title, top to bottom, for these `values`: a module's own settings only
    /// while the module is on.
    pub fn rows(width: f32, top: f32, values: &Values) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut y = top;
        let mut push = |rows: &mut Vec<Row>, action: Action, label: &'static str, height: f32| {
            rows.push(Row { rect: [0.0, y, width, height], action, label });
            y += height;
        };
        push(&mut rows, Action::Header, "Zoom", HEADER_H);
        push(&mut rows, Action::Toggle("zoom"), "Zoom module", ROW_H);
        if values.zoom {
            push(&mut rows, Action::Range("zoom_level"), "Starting zoom", ROW_H);
            push(&mut rows, Action::Toggle("zoom_smooth"), "Smooth zoom", ROW_H);
            push(&mut rows, Action::Toggle("zoom_sensitivity"), "Slower turning", ROW_H);
            push(&mut rows, Action::Toggle("zoom_hide_hud"), "Hide HUD while zooming", ROW_H);
            push(&mut rows, Action::Toggle("zoom_middle_reset"), "Middle click resets", ROW_H);
        }
        push(&mut rows, Action::Header, "Fullbright", HEADER_H);
        push(&mut rows, Action::Toggle("fullbright"), "Fullbright", ROW_H);
        push(&mut rows, Action::Header, "HUD", HEADER_H);
        push(&mut rows, Action::Toggle("hud"), "Show active modules", ROW_H);
        if values.hud {
            push(&mut rows, Action::Cycle("hud_corner"), "Corner", ROW_H);
        }
        rows
    }

    /// The panel centred in `screen` ([x, y, w, h]) and its rows laid out in it, for `values`.
    pub fn layout(screen: [f32; 4], values: &Values) -> ([f32; 4], Vec<Row>) {
        let probe = rows(PANEL_W - 2.0 * PAD, 0.0, values);
        let height = TITLE_H
            + probe.iter().map(|row| row.rect[3]).sum::<f32>()
            + FOOTER_H;
        let x = screen[0] + ((screen[2] - PANEL_W) / 2.0).max(0.0);
        let y = screen[1] + ((screen[3] - height) / 2.0).max(0.0);
        let mut rows = rows(PANEL_W - 2.0 * PAD, y + TITLE_H, values);
        for row in &mut rows {
            row.rect[0] = x + PAD;
        }
        ([x, y, PANEL_W, height], rows)
    }

    /// The step a click at `mouse` on a range row means: left third down, right third up.
    pub fn range_step(mouse: [f32; 2], rect: [f32; 4]) -> f64 {
        if mouse[0] < rect[0] + rect[2] / 3.0 {
            -1.0
        } else if mouse[0] >= rect[0] + 2.0 * rect[2] / 3.0 {
            1.0
        } else {
            0.0
        }
    }

    /// The choice row's shown value: the corner's name in plain words.
    pub fn corner_label(index: usize) -> &'static str {
        match index.min(super::hud::CORNERS.len() - 1) {
            0 => "Top left",
            1 => "Top right",
            2 => "Bottom left",
            _ => "Bottom right",
        }
    }
}

#[derive(Default)]
struct State {
    zoom: zoom::State,
    /// Whether the FullBright key was down last tick (see `fullbright::pressed`).
    fb_down: bool,
    /// Whether the menu key was down last tick (its edge opens or closes our screen).
    menu_down: bool,
    /// A click outside the panel asked (in a hook that only reads) for the screen to close;
    /// the next tick, which holds `&mut`, closes it.
    menu_close: bool,
    /// What the FullBright module last got the game to take.
    fb_sync: fullbright::Sync,
    /// A FullBright value asked for outside the tick (the ClickGUI, the settings page): the
    /// next tick applies it directly, without re-reading the setting.
    fb_pending: Option<bool>,
}

#[derive(Default)]
struct Menu {
    // Never held across a host call: a host call can fire another of this mod's hooks.
    state: Mutex<State>,
}

impl Menu {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Reads the zoom key, and the settings only when a hold may start.
    fn read_zoom_key(&self, host: &dyn ClientHost) -> zoom::Key {
        let down = host.is_down(ID, zoom::KEY);
        // Its own statement: the lock is let go before the host calls below.
        let idle = self.state().zoom.idle();
        let start = (down
            && idle
            && host.playing()
            && host.on(ID)
            && host.setting_bool("zoom").unwrap_or(true))
        .then(|| zoom::Settings {
            level: host.setting_f64("zoom_level").unwrap_or(zoom::LEVEL_DEFAULT) as f32,
            smooth: host.setting_bool("zoom_smooth").unwrap_or(true),
            sensitivity: host.setting_bool("zoom_sensitivity").unwrap_or(true),
            hide_hud: host.setting_bool("zoom_hide_hud").unwrap_or(false),
            middle_reset: host.setting_bool("zoom_middle_reset").unwrap_or(false),
        });
        zoom::Key { down, start }
    }

    fn follow_zoom_key(&self, host: &dyn ClientHost) {
        let key = self.read_zoom_key(host);
        self.state().zoom.key(key);
    }

    /// One tick of the FullBright module: the toggle key flips the setting, then the setting is
    /// applied to the game's own FullBright switch. Needs `&mut` for both host calls.
    fn tick_fullbright(&self, host: &mut dyn ClientHost) {
        if !host.on(ID) {
            // The mod is off: this module's FullBright goes off, as soon as it may.
            // Read under the lock, apply outside it: the lock is never held across a host
            // call, and never taken again while a guard from a condition is still alive
            // (the wasm mutex refuses recursive acquisition and stops the mod).
            let release = self.state().fb_sync.release();
            if let Some(off) = release {
                let ok = host.set_fullbright(off);
                self.state().fb_sync.settled(off, ok);
            }
            self.state().fb_down = false;
            return;
        }
        // A value asked for where only `&dyn` was held (ClickGUI click, settings page): apply
        // it now, directly, rather than trusting a re-read of the setting this tick.
        let pending = self.state().fb_pending.take();
        if let Some(on) = pending {
            let ok = host.set_fullbright(on);
            self.state().fb_sync.settled(on, ok);
        }
        // The keyboard's repeats of a held key are clicks too.
        let mut clicked = false;
        while host.consume_click(ID, fullbright::KEY) {
            clicked = true;
        }
        let down = host.is_down(ID, fullbright::KEY);
        let was_down = self.state().fb_down;
        if fullbright::pressed(clicked, was_down) && host.playing() {
            let on = !host.setting_bool(fullbright::SETTING).unwrap_or(false);
            host.set_setting(ID, fullbright::SETTING, if on { "true" } else { "false" });
            // Apply the flip we just asked for, this tick, instead of waiting for the sync
            // below to agree with a re-read.
            let ok = host.set_fullbright(on);
            self.state().fb_sync.settled(on, ok);
        }
        self.state().fb_down = down;
        let wanted = host.setting_bool(fullbright::SETTING).unwrap_or(false);
        let next = self.state().fb_sync.next(wanted);
        if let Some(on) = next {
            let ok = host.set_fullbright(on);
            self.state().fb_sync.settled(on, ok);
        }
    }

    /// One tick of the menu key: a fresh press opens our screen, pressed again while it is open
    /// it closes (Escape closes it too, by the game). The reading is by edge, like the zoom key's.
    fn tick_menu_key(&self, host: &mut dyn ClientHost) {
        let close = self.state().menu_close;
        if close {
            self.state().menu_close = false;
        }
        if close && host.mod_screen() == Some(ID) {
            host.mod_screen_close(ID);
        }
        let down = host.is_down(ID, menu::KEY);
        let was_down = self.state().menu_down;
        if down && !was_down {
            if host.mod_screen() == Some(ID) {
                host.mod_screen_close(ID);
            } else if host.on(ID) && host.playing() {
                let _ = host.mod_screen_open(ID);
            }
        }
        self.state().menu_down = down;
    }

    /// Applies a click on the panel: a row's action writes its setting (the tick then applies
    /// FullBright, the next frame redraws). True when the click was outside the panel and the
    /// screen should close — done by the caller, whose hook may not hold `&mut`.
    fn menu_click(&self, host: &dyn ClientHost, screen: [f32; 4], mouse: [f32; 2]) -> bool {
        let values = menu::Values::read(host);
        let (panel, rows) = menu::layout(screen, &values);
        if !menu::inside(mouse, panel) {
            return true;
        }
        let Some(row) = rows.iter().find(|row| menu::inside(mouse, row.rect)) else {
            return false;
        };
        match row.action {
            menu::Action::Header => {}
            menu::Action::Toggle(key) => {
                let on = !host.setting_bool(key).unwrap_or(false);
                host.set_setting(ID, key, if on { "true" } else { "false" });
                if key == fullbright::SETTING {
                    self.state().fb_pending = Some(on);
                }
            }
            menu::Action::Range(key) => {
                let step = menu::range_step(mouse, row.rect);
                if step != 0.0 {
                    let value = (host
                        .setting_f64(key)
                        .unwrap_or(zoom::LEVEL_DEFAULT)
                        + step)
                        .clamp(zoom::LEVEL_MIN, zoom::LEVEL_MAX)
                        .round();
                    let text = if value.fract() == 0.0 {
                        format!("{value:.0}")
                    } else {
                        value.to_string()
                    };
                    host.set_setting(ID, key, &text);
                }
            }
            menu::Action::Cycle(key) => {
                let options = if key == "hud_corner" { hud::CORNERS.len() } else { 1 };
                let next = (host.setting_choice(key).map_or(0, |i| i as usize) + 1) % options;
                host.set_setting(ID, key, &next.to_string());
            }
        }
        false
    }
}

#[mod_api::horizon_mod]
impl Hooks for Menu {
    fn register(&self, r: &mut dyn Registrar, _: &RegistrationContext) {
        r.register_key_mapping(
            KeyRegistration::new(zoom::KEY, zoom::DEFAULT_KEY)
                .label("key.astral_menu.zoom")
                .category("astral_menu.key.category")
                .context(KeyConflictContext::InGame),
        );
        r.register_key_mapping(
            KeyRegistration::new(fullbright::KEY, fullbright::DEFAULT_KEY)
                .label("key.astral_menu.fullbright")
                .category("astral_menu.key.category")
                .context(KeyConflictContext::InGame),
        );
        r.register_key_mapping(
            KeyRegistration::new(menu::KEY, menu::DEFAULT_KEY)
                .label("key.astral_menu.menu")
                .category("astral_menu.key.category")
                .context(KeyConflictContext::InGame),
        );
        for setting in settings() {
            // Only a malformed spec is refused, and the tests check every spec.
            let _ = r.register_setting(setting);
        }
        // The settings page draws each module under its own heading, and a module's own
        // settings only while the module is on.
        for (key, category) in [
            ("zoom", "astral_menu.category.zoom"),
            ("zoom_level", "astral_menu.category.zoom"),
            ("zoom_smooth", "astral_menu.category.zoom"),
            ("zoom_sensitivity", "astral_menu.category.zoom"),
            ("zoom_hide_hud", "astral_menu.category.zoom"),
            ("zoom_middle_reset", "astral_menu.category.zoom"),
            ("fullbright", "astral_menu.category.fullbright"),
            ("hud", "astral_menu.category.hud"),
            ("hud_corner", "astral_menu.category.hud"),
        ] {
            let _ = r.categorize_setting(key, category);
        }
        for key in [
            "zoom_level",
            "zoom_smooth",
            "zoom_sensitivity",
            "zoom_hide_hud",
            "zoom_middle_reset",
        ] {
            let _ = r.show_setting_when_choice(key, "zoom", SettingValue::Toggle(true));
        }
        let _ = r.show_setting_when_choice("hud_corner", "hud", SettingValue::Toggle(true));
    }

    fn client_tick_pre(&self, host: &mut dyn ClientHost, _: &mut ClientTickPreEvent) {
        self.tick_fullbright(host);
        self.tick_menu_key(host);
    }

    // The zoom hook is asked only while playing; the tick also sees a release behind a screen.
    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        self.follow_zoom_key(host);
    }

    fn zoom(&self, host: &dyn ClientHost, _: &mut ZoomEvent) -> Option<mod_api::Zoom> {
        self.follow_zoom_key(host);
        self.state().zoom.view()
    }

    /// While the zoom key is held, the wheel zooms instead of moving the hotbar.
    fn mouse_scrolling(&self, host: &mut dyn ClientHost, event: &mut MouseScrollingEvent) -> Flow {
        let key = self.read_zoom_key(host);
        if self.state().zoom.scroll(key, event.scroll[1] as f32) {
            Flow::Cancel
        } else {
            Flow::Continue
        }
    }

    fn mouse_button_pre(&self, host: &mut dyn ClientHost, event: &mut MouseButtonPreEvent) -> Flow {
        if i32::from(event.button) != zoom::MIDDLE_BUTTON {
            return Flow::Continue;
        }
        let key = self.read_zoom_key(host);
        let mut state = self.state();
        state.zoom.key(key);
        if state.zoom.middle() { Flow::Cancel } else { Flow::Continue }
    }

    fn render_gui_pre(&self, _: &dyn ClientHost, _: &mut RenderGuiPreEvent) -> Flow {
        if self.state().zoom.hides_hud() { Flow::Cancel } else { Flow::Continue }
    }

    /// While the zoom key is held, the first-person arms/hands are not drawn.
    fn render_hand(&self, host: &dyn ClientHost, _: &mut RenderHandEvent<'_, '_>) -> Flow {
        self.follow_zoom_key(host);
        if self.state().zoom.hides_hands() { Flow::Cancel } else { Flow::Continue }
    }

    /// The box of what is on, in its corner; nothing when the HUD is off or nothing is on.
    fn render_gui_post(&self, host: &dyn ClientHost, event: &mut RenderGuiPostEvent<'_>) {
        if !host.on(ID) || !host.setting_bool("hud").unwrap_or(true) {
            return;
        }
        let zoom_on = host.setting_bool("zoom").unwrap_or(true);
        let factor = self.state().zoom.view().map(|z| z.factor);
        let lines = hud::lines(zoom_on, factor, host.fullbright());
        if lines.is_empty() {
            return;
        }
        let corner = hud::CORNERS[host
            .setting_choice("hud_corner")
            .map_or(0, |i| i as usize)
            .min(hud::CORNERS.len() - 1)]
        .0;
        if !host.native_corner_shown(corner) {
            return;
        }
        let draw = &mut *event.draw;
        let widest = lines.iter().map(|(text, _)| draw.text_width(text)).fold(0.0, f32::max);
        let [w, h] = hud::box_size(widest, lines.len());
        let (x, y) = event.corners.place(corner, w, h);
        draw.fill([x, y, w, h], hud::BACKGROUND);
        for (i, (text, color)) in lines.iter().enumerate() {
            draw.text(
                text,
                [x + hud::PADDING, y + hud::PADDING + i as f32 * hud::LINE],
                *color,
                true,
            );
        }
    }

    /// The player changed one of our settings on its page: the new value is kept already, so
    /// FullBright's is applied now, directly.
    fn setting_changed(&self, host: &mut dyn ClientHost, event: &mut SettingChangedEvent<'_>) {
        if event.mod_id != ID {
            return;
        }
        if event.key == fullbright::SETTING
            && let Some(on) = host.setting_bool(fullbright::SETTING)
        {
            let ok = host.set_fullbright(on);
            self.state().fb_sync.settled(on, ok);
        }
    }

    /// Our ClickGUI over the world: the panel on our own screen, its rows from the settings.
    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        if event.screen.id != "mod" || host.mod_screen() != Some(ID) {
            return;
        }
        let values = menu::Values::read(host);
        let (panel, rows) = menu::layout(event.screen.rect, &values);
        let mouse = event.screen.mouse;
        let draw = &mut *event.draw;
        draw.fill(panel, menu::BACKGROUND);
        draw.text(
            "Astral Menu",
            [panel[0] + menu::PAD, panel[1] + 5.0],
            menu::INK,
            true,
        );
        for row in &rows {
            let hovered = menu::inside(mouse, row.rect);
            match row.action {
                menu::Action::Header => {
                    draw.fill(row.rect, menu::HEADER);
                    draw.text(
                        row.label,
                        [row.rect[0], row.rect[1] + 3.0],
                        menu::INK,
                        true,
                    );
                }
                menu::Action::Toggle(key) | menu::Action::Cycle(key) => {
                    if hovered {
                        draw.fill(row.rect, menu::HOVER);
                    }
                    draw.text(
                        row.label,
                        [row.rect[0], row.rect[1] + 4.0],
                        menu::INK,
                        true,
                    );
                    let (value, color) = match row.action {
                        menu::Action::Toggle(_) => {
                            if values.toggle(key) {
                                ("ON", menu::ON)
                            } else {
                                ("OFF", menu::OFF)
                            }
                        }
                        _ => (menu::corner_label(values.hud_corner), menu::INK),
                    };
                    let at = row.rect[0] + row.rect[2] - menu::PAD - draw.text_width(value);
                    draw.text(value, [at, row.rect[1] + 4.0], color, true);
                }
                menu::Action::Range(_) => {
                    if hovered {
                        draw.fill(row.rect, menu::HOVER);
                    }
                    draw.text(
                        row.label,
                        [row.rect[0], row.rect[1] + 4.0],
                        menu::INK,
                        true,
                    );
                    let value = format!("{:.0}x", values.zoom_level);
                    let at = row.rect[0] + row.rect[2] - menu::PAD - draw.text_width(&value);
                    let third = row.rect[2] / 3.0;
                    for (arrow, zone) in [("<", 0.0), (">", 2.0 * third)] {
                        let centre = row.rect[0] + zone + third / 2.0;
                        draw.text(
                            arrow,
                            [centre - draw.text_width(arrow) / 2.0, row.rect[1] + 4.0],
                            menu::INK,
                            true,
                        );
                    }
                    draw.text(&value, [at, row.rect[1] + 4.0], menu::INK, true);
                }
            }
        }
        let footer_top = panel[1] + panel[3] - menu::FOOTER_H;
        draw.text(
            "Right Shift / Esc: close",
            [panel[0] + menu::PAD, footer_top + 3.0],
            menu::OFF,
            true,
        );
    }

    /// A click on our screen: a row acts, outside the panel closes (the next tick closes it:
    /// this hook only reads). Left button only.
    fn screen_mouse_button_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseButtonPressedPreEvent<'_>,
    ) -> Flow {
        if event.screen.id != "mod" || host.mod_screen() != Some(ID) {
            return Flow::Continue;
        }
        if event.button != menu::LEFT {
            return Flow::Continue;
        }
        let (rect, mouse) = (event.screen.rect, event.screen.mouse);
        if self.menu_click(host, rect, mouse) {
            self.state().menu_close = true;
        }
        Flow::Cancel
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_setting_is_one_the_game_takes() {
        for setting in settings() {
            assert_eq!(setting.check(), Ok(()), "{}", setting.key);
        }
    }

    /// The zoom key down while playing, a hold starting at `level`.
    fn press(level: f32) -> zoom::Key {
        zoom::Key {
            down: true,
            start: Some(zoom::Settings {
                level,
                ..zoom::Settings::default()
            }),
        }
    }
    /// The zoom key down where no hold may start (a screen open).
    const BEHIND_SCREEN: zoom::Key = zoom::Key {
        down: true,
        start: None,
    };
    const UP: zoom::Key = zoom::Key { down: false, start: None };

    fn factor(s: &zoom::State) -> Option<f32> {
        s.view().map(|z| z.factor)
    }

    #[test]
    fn zoom_holds_zooms_with_the_wheel_and_lets_go() {
        let mut s = zoom::State::default();
        s.key(BEHIND_SCREEN);
        assert_eq!(s.view(), None, "not while a screen is open");
        assert!(!s.wheel(1.0));
        s.key(press(4.0));
        assert_eq!(
            s.view(),
            Some(mod_api::Zoom {
                factor: 4.0,
                smooth: true,
                turn: 0.25
            })
        );
        assert!(s.wheel(1.0));
        assert_eq!(factor(&s), Some(5.0));
        assert!(s.wheel(40.0));
        assert_eq!(factor(&s), Some(10.0));
        assert!(s.wheel(-40.0));
        assert_eq!(factor(&s), Some(1.25));
        // Held on: the hold keeps its zoom, not the starting one.
        s.key(press(8.0));
        assert_eq!(factor(&s), Some(1.25));
        s.key(UP);
        assert_eq!(s.view(), None);
        assert!(!s.wheel(1.0));
    }

    #[test]
    fn zoom_hands_are_away_only_while_held() {
        let mut s = zoom::State::default();
        assert!(!s.hides_hands());
        s.key(press(4.0));
        assert!(s.hides_hands());
        let mut s2 = zoom::State::default();
        s2.key(BEHIND_SCREEN);
        assert!(!s2.hides_hands());
        s.key(UP);
        assert!(!s.hides_hands());
    }

    #[test]
    fn a_fresh_press_toggles_once() {
        assert!(fullbright::pressed(true, false));
        assert!(!fullbright::pressed(true, true), "held: the repeats are not new presses");
        assert!(!fullbright::pressed(false, false));
        assert!(!fullbright::pressed(false, true));
    }

    #[test]
    fn fullbright_applies_what_is_wanted_once_and_retries_a_refusal() {
        let mut sync = fullbright::Sync::default();
        // Wanted on, refused (held off on another's server): asked again next tick.
        assert_eq!(sync.next(true), Some(true));
        sync.settled(true, false);
        assert_eq!(sync.next(true), Some(true));
        // Taken: not set again until the wanted value changes.
        sync.settled(true, true);
        assert_eq!(sync.next(true), None);
        assert_eq!(sync.next(false), Some(false));
        sync.settled(false, true);
        assert_eq!(sync.next(false), None);
    }

    #[test]
    fn fullbright_releases_only_what_it_turned_on() {
        let mut sync = fullbright::Sync::default();
        assert_eq!(sync.release(), None, "never applied: nothing of ours to undo");
        sync.settled(true, true);
        assert_eq!(sync.release(), Some(false));
        sync.settled(false, true);
        assert_eq!(sync.release(), None);
    }

    #[test]
    fn the_hud_lists_what_is_on() {
        assert!(hud::lines(false, None, false).is_empty());
        assert_eq!(
            hud::lines(true, None, true),
            vec![
                ("Zoom".to_owned(), hud::INK),
                ("FullBright".to_owned(), hud::ACCENT)
            ]
        );
        assert_eq!(
            hud::lines(true, Some(5.0), false),
            vec![("Zoom x5.0".to_owned(), hud::INK)]
        );
        assert_eq!(hud::box_size(30.0, 1), [34.0, 15.0]);
        assert_eq!(hud::box_size(30.0, 2), [34.0, 26.0]);
    }

    #[test]
    fn the_menu_lays_out_only_what_is_on() {
        let all_on = menu::Values {
            zoom: true,
            zoom_level: 4.0,
            fullbright: true,
            hud: true,
            hud_corner: 0,
        };
        let (panel, rows) = menu::layout([0.0, 0.0, 320.0, 240.0], &all_on);
        assert_eq!(panel[2], menu::PANEL_W);
        assert_eq!(panel[0], (320.0 - menu::PANEL_W) / 2.0);
        // 3 headers + module toggles + zoom's 5 own rows + the corner row.
        assert_eq!(rows.len(), 3 + 3 + 5 + 1);
        assert!(rows.iter().all(|row| menu::inside([row.rect[0], row.rect[1]], panel)));

        let bare = menu::Values { zoom: false, hud: false, ..all_on };
        let (_, rows) = menu::layout([0.0, 0.0, 320.0, 240.0], &bare);
        assert_eq!(rows.len(), 3 + 3, "headers and the three module toggles alone");
        assert!(rows.iter().all(|row| row.action != menu::Action::Cycle("hud_corner")));
    }

    #[test]
    fn the_menu_hit_tests_and_steps_by_thirds() {
        assert!(menu::inside([5.0, 5.0], [0.0, 0.0, 10.0, 10.0]));
        assert!(!menu::inside([10.0, 5.0], [0.0, 0.0, 10.0, 10.0]));
        assert!(!menu::inside([5.0, -1.0], [0.0, 0.0, 10.0, 10.0]));
        let rect = [100.0, 0.0, 90.0, 16.0];
        assert_eq!(menu::range_step([101.0, 8.0], rect), -1.0);
        assert_eq!(menu::range_step([145.0, 8.0], rect), 0.0);
        assert_eq!(menu::range_step([189.0, 8.0], rect), 1.0);
        assert_eq!(menu::corner_label(0), "Top left");
        assert_eq!(menu::corner_label(99), "Bottom right");
    }
}
