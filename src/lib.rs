//! Astral Menu: several client mods in one Horizon mod, the way Lunar Client or OneClient bundle
//! theirs: Zoom (ported from Zoooom) and FullBright, each with its own key in Options > Controls
//! and its own settings on this mod's page in Options > Mods. The menu key (Right Shift by
//! default) opens this mod's own screen (`mod_screen_open`): a OneClient-shaped panel over the
//! world (sidebar, module cards, one detail page per module), drawn in `screen_render_post`,
//! whose rows flip the same settings the Options > Mods page shows, grouped in sections there.
//! There is deliberately no status HUD listing the modules: a future real HUD module (FPS,
//! coordinates…) will draw in a corner instead, and only then.
//! Settings live in `horizon-mods/.horizon-mod-data/astral_menu/`, the keys as `key.astral_menu.…`
//! lines in `horizon-mods.txt`, and the mod itself is switched by `mod.astral_menu:true` there.
use std::sync::Mutex;

use mod_api::{
    ClientHost, ClientOption, ClientOptionValue, ClientTickPostEvent, ClientTickPreEvent, Flow,
    Hooks, Identifier, KeyConflictContext, KeyRegistration, ModPostEffect, ModPostEffectsEvent,
    MouseButtonPreEvent, MouseScrollingEvent, RegistrationContext, Registrar, RenderGuiPreEvent,
    RenderHandEvent, ScreenMouseButtonPressedPreEvent, ScreenRenderPostEvent,
    SettingChangedEvent, SettingSpec, SettingValue, ZoomEvent,
};

/// The mod's id: its settings folder and its keys' lines.
pub const ID: &str = "astral_menu";

/// Every setting the player picks on the mod's page in Options > Mods, grouped by module:
/// `zoom` switches the Zoom module off (its sub-settings only apply while it is on), `fullbright`
/// is the FullBright module's state (the key flips it, the page shows it).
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
        SettingSpec::toggle("fullbright_gamma", "astral_menu.setting.fullbright_gamma", true)
            .tooltip("astral_menu.setting.fullbright_gamma.tooltip"),
        SettingSpec::range("fullbright_boost", "astral_menu.setting.fullbright_boost", 1.0, 3.0, 0.5, 2.0)
            .tooltip("astral_menu.setting.fullbright_boost.tooltip"),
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

/// The ClickGUI (OneClient-shaped): this mod's own screen (`mod_screen_open`) — a dark panel
/// with a sidebar (title, nav), a grid of module cards with category pills on the Mods page,
/// and a detail page per module holding its settings rows. Layouts are pure functions of the
/// panel rect, the view and filter, and the settings' values, so drawing and clicks agree.
mod menu {
    use mod_api::ClientHost;

    /// The menu key's id within the mod, and its default (Right Shift, Lunar's).
    pub const KEY: &str = "menu";
    pub const DEFAULT_KEY: &str = "key.keyboard.right.shift";

    /// Colours (ARGB), OneClient's dark blues: panel, sidebar, card gradient, accent.
    pub const PANEL: u32 = 0xFF1B_1F26;
    pub const SIDEBAR: u32 = 0xFF14_171C;
    pub const CARD_TOP: u32 = 0xFF26_2C38;
    pub const CARD_BOTTOM: u32 = 0xFF1A_1F28;
    pub const ACCENT: u32 = 0xFF3B_6BFF;
    pub const PILL_OFF: u32 = 0xFF26_2C38;
    pub const BAR_OFF: u32 = 0xFF2A_2F3A;
    pub const HOVER: u32 = 0x22FF_FFFF;
    pub const INK: u32 = 0xFFFF_FFFF;
    pub const DIM: u32 = 0xFF9A_A0A6;
    pub const ON: u32 = 0xFF7C_FC9A;
    pub const OFF: u32 = 0xFF9A_A0A6;
    /// The panel's size, sidebar width, padding and a detail row's height, in GUI pixels.
    pub const PANEL_W: f32 = 460.0;
    pub const PANEL_H: f32 = 272.0;
    pub const SIDEBAR_W: f32 = 104.0;
    pub const PAD: f32 = 12.0;
    pub const ROW_H: f32 = 18.0;
    /// The cards' size and gap, in GUI pixels.
    pub const CARD_W: f32 = 118.0;
    pub const CARD_H: f32 = 92.0;
    pub const GAP: f32 = 10.0;
    /// The left mouse button's GLFW index.
    pub const LEFT: i32 = 0;

    /// A module of the bundle, as the grid and the detail pages show it.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum Module {
        /// Zoom: hold a key, wheel to zoom more.
        #[default]
        Zoom,
        /// Fullbright: Horizon's own switch, toggled by key.
        Fullbright,
    }

    impl Module {
        pub fn label(self) -> &'static str {
            match self {
                Module::Zoom => "Zoom",
                Module::Fullbright => "Fullbright",
            }
        }

        /// The card's big glyph, drawn scaled in the card's icon area.
        pub fn glyph(self) -> &'static str {
            match self {
                Module::Zoom => "Z",
                Module::Fullbright => "FB",
            }
        }

        /// The card's one-line description under the glyph.
        pub fn blurb(self) -> &'static str {
            match self {
                Module::Zoom => "Hold to zoom, wheel for more",
                Module::Fullbright => "Max brightness, toggled by key",
            }
        }
    }

    /// Every module, in grid order.
    pub const MODULES: [Module; 2] = [Module::Zoom, Module::Fullbright];

    /// Where the panel is: the Mods grid, or one module's detail page.
    #[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
    pub enum View {
        #[default]
        Grid,
        Detail(Module),
    }

    /// The settings' values a panel is laid out from: read fresh for the drawing and for a click.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Values {
        pub zoom: bool,
        pub zoom_level: f64,
        pub zoom_smooth: bool,
        pub zoom_sensitivity: bool,
        pub zoom_hide_hud: bool,
        pub zoom_middle_reset: bool,
        pub fullbright: bool,
        pub fullbright_gamma: bool,
        pub fullbright_boost: f64,
    }

    impl Values {
        pub fn read(host: &dyn ClientHost) -> Self {
            Self {
                zoom: host.setting_bool("zoom").unwrap_or(true),
                zoom_level: host
                    .setting_f64("zoom_level")
                    .unwrap_or(super::zoom::LEVEL_DEFAULT)
                    .clamp(super::zoom::LEVEL_MIN, super::zoom::LEVEL_MAX),
                zoom_smooth: host.setting_bool("zoom_smooth").unwrap_or(true),
                zoom_sensitivity: host.setting_bool("zoom_sensitivity").unwrap_or(true),
                zoom_hide_hud: host.setting_bool("zoom_hide_hud").unwrap_or(false),
                zoom_middle_reset: host.setting_bool("zoom_middle_reset").unwrap_or(false),
                fullbright: host.setting_bool("fullbright").unwrap_or(false),
                fullbright_gamma: host.setting_bool("fullbright_gamma").unwrap_or(true),
                fullbright_boost: host
                    .setting_f64("fullbright_boost")
                    .unwrap_or(2.0)
                    .clamp(1.0, 3.0),
            }
        }

        /// Whether the toggle setting `key` is on.
        pub fn toggle(&self, key: &str) -> bool {
            match key {
                "zoom" => self.zoom,
                "zoom_smooth" => self.zoom_smooth,
                "zoom_sensitivity" => self.zoom_sensitivity,
                "zoom_hide_hud" => self.zoom_hide_hud,
                "zoom_middle_reset" => self.zoom_middle_reset,
                "fullbright" => self.fullbright,
                "fullbright_gamma" => self.fullbright_gamma,
                _ => false,
            }
        }

        /// Whether module `module` is on (its card's name bar is accent-coloured then).
        pub fn enabled(&self, module: Module) -> bool {
            match module {
                Module::Zoom => self.zoom,
                Module::Fullbright => self.fullbright,
            }
        }
    }

    /// What a click on a detail row does.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum Action {
        /// Flips the named toggle setting.
        Toggle(&'static str),
        /// Steps the named range setting: the row's left third steps down, its right third up.
        Range(&'static str),
    }

    /// One drawn detail row and the rect a click must land in.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Row {
        pub rect: [f32; 4],
        pub action: Action,
        pub label: &'static str,
    }

    /// What a click on the panel's chrome (anything but a detail row) does.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum ZoneKind {
        /// A module card: open its detail page.
        Card(Module),
        /// A category pill: show only its modules (0 all, 1 Zoom, 2 Fullbright).
        Pill(usize),
        /// The detail page's back link: to the grid.
        Back,
        /// The × at the panel's top right: close the screen next tick.
        Close,
        /// The sidebar's Settings: open the mod's page in Options > Mods (next tick).
        OpenSettings,
        /// The sidebar's Mods: back to the grid.
        NavMods,
    }

    /// A clickable rect of the panel's chrome.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Zone {
        pub rect: [f32; 4],
        pub kind: ZoneKind,
    }

    /// Whether `point` ([x, y] GUI pixels) is inside `rect` ([x, y, w, h]).
    pub fn inside(point: [f32; 2], rect: [f32; 4]) -> bool {
        point[0] >= rect[0]
            && point[0] < rect[0] + rect[2]
            && point[1] >= rect[1]
            && point[1] < rect[1] + rect[3]
    }

    /// The panel centred in `screen` ([x, y, w, h]), shrunk to fit it.
    pub fn panel_rect(screen: [f32; 4]) -> [f32; 4] {
        let w = PANEL_W.min(screen[2].max(0.0));
        let h = PANEL_H.min(screen[3].max(0.0));
        let x = screen[0] + ((screen[2] - w) / 2.0).max(0.0);
        let y = screen[1] + ((screen[3] - h) / 2.0).max(0.0);
        [x, y, w, h]
    }

    /// The sidebar's rect within `panel`, and the main area's.
    pub fn sidebar_rect(panel: [f32; 4]) -> [f32; 4] {
        [panel[0], panel[1], SIDEBAR_W.min(panel[2]), panel[3]]
    }

    pub fn main_rect(panel: [f32; 4]) -> [f32; 4] {
        let sidebar = SIDEBAR_W.min(panel[2]);
        [panel[0] + sidebar, panel[1], (panel[2] - sidebar).max(0.0), panel[3]]
    }

    /// The × zone at the panel's top right.
    pub fn close_zone(panel: [f32; 4]) -> Zone {
        Zone {
            rect: [panel[0] + panel[2] - 24.0, panel[1] + 8.0, 16.0, 16.0],
            kind: ZoneKind::Close,
        }
    }

    /// The sidebar's zones: Mods (active) and Settings.
    pub fn nav_zones(panel: [f32; 4]) -> [Zone; 2] {
        let sidebar = sidebar_rect(panel);
        [
            Zone {
                rect: [sidebar[0] + 8.0, sidebar[1] + 44.0, (sidebar[2] - 16.0).max(0.0), 22.0],
                kind: ZoneKind::NavMods,
            },
            Zone {
                rect: [sidebar[0] + 8.0, sidebar[1] + 70.0, (sidebar[2] - 16.0).max(0.0), 22.0],
                kind: ZoneKind::OpenSettings,
            },
        ]
    }

    /// The category pills' labels and widths, in order (0 all, 1 Zoom, 2 Fullbright).
    pub const PILLS: [(usize, &str, f32); 3] =
        [(0, "All", 36.0), (1, "Zoom", 52.0), (2, "Fullbright", 84.0)];

    /// The pills' zones under the title, left to right.
    pub fn pill_zones(panel: [f32; 4]) -> Vec<Zone> {
        let main = main_rect(panel);
        let mut zones = Vec::new();
        let mut x = main[0] + PAD;
        for &(index, _, width) in &PILLS {
            zones.push(Zone {
                rect: [x, panel[1] + 36.0, width, 18.0],
                kind: ZoneKind::Pill(index),
            });
            x += width + GAP;
        }
        zones
    }

    /// Whether `module` shows under pill `filter`.
    pub fn shown(module: Module, filter: usize) -> bool {
        match filter {
            1 => module == Module::Zoom,
            2 => module == Module::Fullbright,
            _ => true,
        }
    }

    /// The cards' zones on the grid, for the modules `filter` shows, left to right, wrapping.
    pub fn card_zones(panel: [f32; 4], filter: usize) -> Vec<Zone> {
        let main = main_rect(panel);
        let avail = (main[2] - 2.0 * PAD).max(0.0);
        let cols = ((avail + GAP) / (CARD_W + GAP)) as usize;
        let cols = cols.max(1);
        let mut zones = Vec::new();
        for (i, module) in MODULES.iter().copied().filter(|m| shown(*m, filter)).enumerate() {
            let col = (i % cols) as f32;
            let row = (i / cols) as f32;
            zones.push(Zone {
                rect: [
                    main[0] + PAD + col * (CARD_W + GAP),
                    panel[1] + 66.0 + row * (CARD_H + GAP),
                    CARD_W,
                    CARD_H,
                ],
                kind: ZoneKind::Card(module),
            });
        }
        zones
    }

    /// A module detail page's chrome zones: back link, ×, sidebar nav.
    pub fn detail_zones(panel: [f32; 4]) -> Vec<Zone> {
        let main = main_rect(panel);
        let mut zones = vec![Zone {
            rect: [main[0] + PAD, panel[1] + 10.0, 76.0, 18.0],
            kind: ZoneKind::Back,
        }];
        zones.extend(nav_zones(panel));
        zones.push(close_zone(panel));
        zones
    }

    /// The grid page's chrome zones: pills, cards, ×, sidebar nav.
    pub fn grid_zones(panel: [f32; 4], filter: usize) -> Vec<Zone> {
        let mut zones = pill_zones(panel);
        zones.extend(card_zones(panel, filter));
        zones.extend(nav_zones(panel));
        zones.push(close_zone(panel));
        zones
    }

    /// One module's settings rows, top to bottom: its own settings only while it is on.
    pub fn module_rows(
        module: Module,
        x: f32,
        top: f32,
        width: f32,
        values: &Values,
    ) -> Vec<Row> {
        let mut rows = Vec::new();
        let mut y = top;
        let mut push = |rows: &mut Vec<Row>, action: Action, label: &'static str| {
            rows.push(Row { rect: [x, y, width, ROW_H], action, label });
            y += ROW_H;
        };
        match module {
            Module::Zoom => {
                push(&mut rows, Action::Toggle("zoom"), "Zoom module");
                if values.zoom {
                    push(&mut rows, Action::Range("zoom_level"), "Starting zoom");
                    push(&mut rows, Action::Toggle("zoom_smooth"), "Smooth zoom");
                    push(&mut rows, Action::Toggle("zoom_sensitivity"), "Slower turning");
                    push(&mut rows, Action::Toggle("zoom_hide_hud"), "Hide HUD while zooming");
                    push(&mut rows, Action::Toggle("zoom_middle_reset"), "Middle click resets");
                }
            }
            Module::Fullbright => {
                push(&mut rows, Action::Toggle("fullbright"), "Fullbright");
                if values.fullbright {
                    push(
                        &mut rows,
                        Action::Toggle("fullbright_gamma"),
                        "Gamma max on servers",
                    );
                    push(&mut rows, Action::Range("fullbright_boost"), "Gamma boost");
                }
            }
        }
        rows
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
    /// The panel's current page (grid or a module's detail), and the grid's pill filter.
    menu_view: menu::View,
    menu_filter: usize,
    /// The sidebar's Settings asked (in a hook that only reads) to open the mod's page in
    /// Options > Mods; the next tick, which holds `&mut`, does it.
    menu_open_settings: bool,
    /// What the FullBright module last got the game to take.
    fb_sync: fullbright::Sync,
    /// A FullBright value asked for outside the tick (the ClickGUI, the settings page): the
    /// next tick applies it directly, without re-reading the setting.
    fb_pending: Option<bool>,
    /// The vanilla Brightness value the gamma fallback replaced, while it is raised.
    fb_gamma_saved: Option<f64>,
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
            self.restore_gamma(host);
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
        self.tick_gamma(host, wanted);
    }

    /// Puts the vanilla Brightness back, if the gamma fallback raised it.
    fn restore_gamma(&self, host: &mut dyn ClientHost) {
        let saved = self.state().fb_gamma_saved;
        if let Some(saved) = saved {
            self.state().fb_gamma_saved = None;
            let _ = host.set_client_option(
                ClientOption::Brightness,
                ClientOptionValue::Float(saved),
            );
        }
    }

    /// The gamma fallback: where the game holds its own FullBright off (a remote server), the
    /// wanted FullBright cannot show, so raise vanilla Brightness to its maximum instead —
    /// saving the player's value first, and restoring it when FullBright shows again, is
    /// turned off, or the fallback is disabled.
    fn tick_gamma(&self, host: &mut dyn ClientHost, wanted: bool) {
        let enabled = host.setting_bool("fullbright_gamma").unwrap_or(true);
        if wanted && enabled && !host.fullbright() {
            // Probe: refused means held (a remote server); taken means it shows next tick.
            if host.set_fullbright(true) {
                self.state().fb_sync.settled(true, true);
                self.restore_gamma(host);
            } else {
                let saved = self.state().fb_gamma_saved;
                if saved.is_none() {
                    let current = f64::from(host.graphics_options().brightness);
                    self.state().fb_gamma_saved = Some(current);
                    let _ = host.set_client_option(
                        ClientOption::Brightness,
                        ClientOptionValue::Float(1.0),
                    );
                }
            }
            return;
        }
        self.restore_gamma(host);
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
        let open_settings = self.state().menu_open_settings;
        if open_settings {
            self.state().menu_open_settings = false;
            if host.mod_screen() == Some(ID) {
                host.mod_screen_close(ID);
            }
            let _ = host.open_mod_settings(ID);
        }
        let down = host.is_down(ID, menu::KEY);
        let was_down = self.state().menu_down;
        if down && !was_down {
            if host.mod_screen() == Some(ID) {
                host.mod_screen_close(ID);
            } else if host.on(ID) && host.playing() {
                self.state().menu_view = menu::View::Grid;
                let _ = host.mod_screen_open(ID);
            }
        }
        self.state().menu_down = down;
    }

    /// Applies a click on the panel: chrome zones navigate (cards, pills, back, sidebar),
    /// a detail row's action writes its setting (the tick then applies FullBright, the next
    /// frame redraws). True when the click was outside the panel and the screen should close
    /// — done by the caller, whose hook may not hold `&mut`.
    fn menu_click(&self, host: &dyn ClientHost, screen: [f32; 4], mouse: [f32; 2]) -> bool {
        let values = menu::Values::read(host);
        let view = self.state().menu_view;
        let filter = self.state().menu_filter;
        let panel = menu::panel_rect(screen);
        if !menu::inside(mouse, panel) {
            return true;
        }
        let zones = match view {
            menu::View::Grid => menu::grid_zones(panel, filter),
            menu::View::Detail(_) => menu::detail_zones(panel),
        };
        for zone in &zones {
            if !menu::inside(mouse, zone.rect) {
                continue;
            }
            match zone.kind {
                menu::ZoneKind::Close => return true,
                menu::ZoneKind::OpenSettings => {
                    self.state().menu_open_settings = true;
                    return false;
                }
                menu::ZoneKind::NavMods | menu::ZoneKind::Back => {
                    self.state().menu_view = menu::View::Grid;
                    return false;
                }
                menu::ZoneKind::Pill(index) => {
                    self.state().menu_filter = index;
                    return false;
                }
                menu::ZoneKind::Card(module) => {
                    self.state().menu_view = menu::View::Detail(module);
                    return false;
                }
            }
        }
        let menu::View::Detail(module) = view else {
            return false;
        };
        let main = menu::main_rect(panel);
        let rows =
            menu::module_rows(module, main[0] + menu::PAD, panel[1] + 58.0, main[2] - 2.0 * menu::PAD, &values);
        let Some(row) = rows.iter().find(|row| menu::inside(mouse, row.rect)) else {
            return false;
        };
        match row.action {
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
                    let (min, max, default) = if key == "fullbright_boost" {
                        (1.0, 3.0, 2.0)
                    } else {
                        (zoom::LEVEL_MIN, zoom::LEVEL_MAX, zoom::LEVEL_DEFAULT)
                    };
                    let value =
                        (host.setting_f64(key).unwrap_or(default) + step).clamp(min, max).round();
                    let text = if value.fract() == 0.0 {
                        format!("{value:.0}")
                    } else {
                        value.to_string()
                    };
                    host.set_setting(ID, key, &text);
                }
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
            ("fullbright_gamma", "astral_menu.category.fullbright"),
            ("fullbright_boost", "astral_menu.category.fullbright"),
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
        let _ = r.show_setting_when_choice("fullbright_gamma", "fullbright", SettingValue::Toggle(true));
        let _ = r.show_setting_when_choice("fullbright_boost", "fullbright", SettingValue::Toggle(true));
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

    /// The gamma-boost post chain, requested for this frame only while FullBright is wanted
    /// but the game holds it off (a remote server) — its shader lifts the picture past what
    /// the vanilla Brightness slider allows, with the boost as the chain's private parameter.
    fn mod_post_effects(&self, host: &dyn ClientHost, event: &mut ModPostEffectsEvent<'_>) {
        if !host.on(ID) || host.fullbright() {
            return;
        }
        if !host.setting_bool(fullbright::SETTING).unwrap_or(false) {
            return;
        }
        let boost = host.setting_f64("fullbright_boost").unwrap_or(2.0).clamp(1.0, 3.0);
        if boost <= 1.0 {
            return;
        }
        if let Ok(id) = Identifier::parse("astral_menu:gamma_boost") {
            event.effects.push(ModPostEffect::new(id, [(1.0 / boost) as f32, 0.0, 0.0, 1.0]));
        }
    }

    /// Our ClickGUI over the world, OneClient-shaped: sidebar with title and nav, then either
    /// the Mods grid (category pills over module cards) or one module's detail page.
    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        if event.screen.id != "mod" || host.mod_screen() != Some(ID) {
            return;
        }
        let values = menu::Values::read(host);
        let view = self.state().menu_view;
        let filter = self.state().menu_filter;
        let panel = menu::panel_rect(event.screen.rect);
        let mouse = event.screen.mouse;
        let sidebar = menu::sidebar_rect(panel);
        let main = menu::main_rect(panel);
        let draw = &mut *event.draw;

        draw.fill(panel, menu::PANEL);
        draw.fill(sidebar, menu::SIDEBAR);
        draw.text_scaled("ASTRAL", [sidebar[0] + 10.0, sidebar[1] + 12.0], menu::ACCENT, true, 1.5);
        for zone in menu::nav_zones(panel) {
            let hovered = menu::inside(mouse, zone.rect);
            let (label, active) = match zone.kind {
                menu::ZoneKind::NavMods => ("Mods", true),
                _ => ("Settings", false),
            };
            if active {
                draw.fill(zone.rect, menu::ACCENT);
            } else if hovered {
                draw.fill(zone.rect, menu::HOVER);
            }
            draw.text(
                label,
                [zone.rect[0] + 8.0, zone.rect[1] + 6.0],
                if active { menu::INK } else { menu::DIM },
                true,
            );
        }
        draw.text(
            "0.2.0",
            [sidebar[0] + 10.0, sidebar[1] + sidebar[3] - 14.0],
            menu::DIM,
            true,
        );
        let close = menu::close_zone(panel);
        draw.text("X", [close.rect[0] + 3.0, close.rect[1] + 3.0], menu::DIM, true);

        match view {
            menu::View::Grid => {
                draw.text("Mods", [main[0] + menu::PAD, panel[1] + 10.0], menu::INK, true);
                for zone in menu::pill_zones(panel) {
                    let menu::ZoneKind::Pill(index) = zone.kind else { continue };
                    let label = menu::PILLS
                        .iter()
                        .find(|(i, _, _)| *i == index)
                        .map(|(_, label, _)| *label)
                        .unwrap_or("");
                    let active = index == filter;
                    draw.fill(zone.rect, if active { menu::ACCENT } else { menu::PILL_OFF });
                    if !active && menu::inside(mouse, zone.rect) {
                        draw.fill(zone.rect, menu::HOVER);
                    }
                    draw.text(label, [zone.rect[0] + 8.0, zone.rect[1] + 5.0], menu::INK, true);
                }
                for zone in menu::card_zones(panel, filter) {
                    let menu::ZoneKind::Card(module) = zone.kind else { continue };
                    let rect = zone.rect;
                    draw.fill_gradient(rect, menu::CARD_TOP, menu::CARD_BOTTOM);
                    let scale = if module == menu::Module::Zoom { 2.5 } else { 1.8 };
                    let glyph_w = draw.text_width(module.glyph()) * scale;
                    draw.text_scaled(
                        module.glyph(),
                        [rect[0] + (rect[2] - glyph_w) / 2.0, rect[1] + 14.0],
                        menu::INK,
                        true,
                        scale,
                    );
                    let blurb = module.blurb();
                    draw.text(
                        blurb,
                        [rect[0] + (rect[2] - draw.text_width(blurb)) / 2.0, rect[1] + 52.0],
                        menu::DIM,
                        true,
                    );
                    let bar = [rect[0], rect[1] + rect[3] - 20.0, rect[2], 20.0];
                    draw.fill(
                        bar,
                        if values.enabled(module) { menu::ACCENT } else { menu::BAR_OFF },
                    );
                    let name = module.label();
                    draw.text(
                        name,
                        [bar[0] + (bar[2] - draw.text_width(name)) / 2.0, bar[1] + 6.0],
                        menu::INK,
                        true,
                    );
                    if menu::inside(mouse, rect) {
                        draw.fill(rect, menu::HOVER);
                    }
                }
            }
            menu::View::Detail(module) => {
                draw.text("< Mods", [main[0] + menu::PAD, panel[1] + 13.0], menu::DIM, true);
                draw.text_scaled(
                    module.label(),
                    [main[0] + menu::PAD, panel[1] + 32.0],
                    menu::INK,
                    true,
                    1.5,
                );
                let rows = menu::module_rows(
                    module,
                    main[0] + menu::PAD,
                    panel[1] + 58.0,
                    main[2] - 2.0 * menu::PAD,
                    &values,
                );
                for row in &rows {
                    if menu::inside(mouse, row.rect) {
                        draw.fill(row.rect, menu::HOVER);
                    }
                    match row.action {
                        menu::Action::Toggle(key) => {
                            draw.text(
                                row.label,
                                [row.rect[0], row.rect[1] + 4.0],
                                menu::INK,
                                true,
                            );
                            let (value, color) = if values.toggle(key) {
                                ("ON", menu::ON)
                            } else {
                                ("OFF", menu::OFF)
                            };
                            let at =
                                row.rect[0] + row.rect[2] - menu::PAD - draw.text_width(value);
                            draw.text(value, [at, row.rect[1] + 4.0], color, true);
                        }
                        menu::Action::Range(key) => {
                            draw.text(
                                row.label,
                                [row.rect[0], row.rect[1] + 4.0],
                                menu::INK,
                                true,
                            );
                            let value = if key == "fullbright_boost" {
                                format!("{:.1}x", values.fullbright_boost)
                            } else {
                                format!("{:.0}x", values.zoom_level)
                            };
                            let at =
                                row.rect[0] + row.rect[2] - menu::PAD - draw.text_width(&value);
                            let third = row.rect[2] / 3.0;
                            for (arrow, zone_x) in [("<", 0.0), (">", 2.0 * third)] {
                                let centre = row.rect[0] + zone_x + third / 2.0;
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
            }
        }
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
    fn the_menu_panel_is_centred_and_clamped() {
        assert_eq!(
            menu::panel_rect([0.0, 0.0, 640.0, 360.0]),
            [(640.0 - menu::PANEL_W) / 2.0, (360.0 - menu::PANEL_H) / 2.0, menu::PANEL_W, menu::PANEL_H]
        );
        assert_eq!(menu::panel_rect([0.0, 0.0, 300.0, 200.0]), [0.0, 0.0, 300.0, 200.0]);
    }

    #[test]
    fn the_grid_cards_follow_the_pill_filter() {
        let panel = menu::panel_rect([0.0, 0.0, 640.0, 360.0]);
        let cards = |filter: usize| {
            menu::card_zones(panel, filter)
                .iter()
                .filter(|zone| matches!(zone.kind, menu::ZoneKind::Card(_)))
                .count()
        };
        assert_eq!(cards(0), 2, "All shows both modules");
        assert_eq!(cards(1), 1, "Zoom pill shows Zoom only");
        assert_eq!(cards(2), 1, "Fullbright pill shows Fullbright only");
        let zones = menu::card_zones(panel, 0);
        assert!(zones.iter().all(|zone| menu::inside([zone.rect[0], zone.rect[1]], panel)));
    }

    #[test]
    fn detail_rows_follow_the_module_switch() {
        let on = menu::Values {
            zoom: true,
            zoom_level: 4.0,
            zoom_smooth: true,
            zoom_sensitivity: true,
            zoom_hide_hud: false,
            zoom_middle_reset: false,
            fullbright: true,
            fullbright_gamma: true,
            fullbright_boost: 2.0,
        };
        let off = menu::Values { zoom: false, ..on };
        assert_eq!(menu::module_rows(menu::Module::Zoom, 0.0, 0.0, 100.0, &on).len(), 6);
        assert_eq!(menu::module_rows(menu::Module::Zoom, 0.0, 0.0, 100.0, &off).len(), 1);
        assert_eq!(menu::module_rows(menu::Module::Fullbright, 0.0, 0.0, 100.0, &on).len(), 3);
        let off = menu::Values { fullbright: false, ..on };
        assert_eq!(menu::module_rows(menu::Module::Fullbright, 0.0, 0.0, 100.0, &off).len(), 1);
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
    }
}
