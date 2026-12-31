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
    ClientHost, ClientOption, ClientOptionValue, ClientTickPostEvent, ClientTickPreEvent,
    DrawContext, Flow,
    Hooks, Identifier, KeyConflictContext, KeyRegistration, ModPostEffect, ModPostEffectsEvent,
    MouseButtonPreEvent, MouseScrollingEvent, RegistrationContext, Registrar, RenderGuiPreEvent,
    RenderHandEvent, ScreenCharTypedPreEvent, ScreenKeyPressedPreEvent,
    ScreenMouseButtonPressedPreEvent, ScreenMouseScrolledPreEvent, ScreenRenderPostEvent,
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

/// The visual identity, OneClient ergonomics under Horizon Launcher colours: dark slate
/// surfaces, thin translucent borders, one electric accent. Everything the menu draws reads
/// its colours, radii and spacing from here, so the exact Horizon hexes live in one place.
mod theme {
    /// Horizon Launcher's accent (electric violet-blue): active nav, name bars, underlines.
    pub const ACCENT: u32 = 0xFF6C_5CE7;
    /// The main panel's slate, near-opaque (the game behind is blurred by the screen itself).
    pub const BG: u32 = 0xF211_1318;
    /// The sidebar's darker slate.
    pub const SIDEBAR: u32 = 0xFF14_171C;
    /// Raised surfaces: cards, search box, profile card.
    pub const SURFACE: u32 = 0xFF16_1922;
    pub const CARD: u32 = 0xFF1D_2129;
    pub const CARD_HOVER: u32 = 0xFF24_2934;
    /// Translucent white borders (20% and 33% white).
    pub const BORDER: u32 = 0x33FF_FFFF;
    pub const BORDER_STRONG: u32 = 0x55FF_FFFF;
    /// A translucent white wash for hovered rows and cards.
    pub const HOVER_STRIPE: u32 = 0x22FF_FFFF;
    /// Text: primary, secondary, faint.
    pub const INK: u32 = 0xFFF2_F4F8;
    pub const DIM: u32 = 0xFF9A_A3B2;
    pub const FAINT: u32 = 0xFF5F_6875;
    /// A disabled name bar, a switch track off, a slider track.
    pub const OFF: u32 = 0xFF2C_3138;
    /// Corner radii: panel, cards, pills/buttons, small chips.
    pub const RADIUS_PANEL: f32 = 10.0;
    pub const RADIUS_CARD: f32 = 8.0;
    pub const RADIUS_BTN: f32 = 6.0;
    pub const RADIUS_CHIP: f32 = 4.0;
    /// Layout: panel size, sidebar width, padding and gaps.
    pub const PANEL_W: f32 = 560.0;
    pub const PANEL_H: f32 = 304.0;
    pub const SIDEBAR_W: f32 = 132.0;
    pub const PAD: f32 = 12.0;
    pub const GAP: f32 = 10.0;
}

/// The ClickGUI (OneClient-shaped, Horizon-coloured): this mod's own screen
/// (`mod_screen_open`) with a sidebar, a searchable/sortable grid of module cards under
/// category tabs, and one detail page per module. Layouts are pure functions of the panel
/// rect, the view/filter/search/sort and the settings' values, so drawing and clicks agree;
/// the screen hook only adds animation (open fade/scale, page slides, tab underline, blends).
mod menu {
    use mod_api::{ClientHost, DrawContext};

    /// The menu key's id within the mod, and its default (Right Shift, Lunar's).
    pub const KEY: &str = "menu";
    pub const DEFAULT_KEY: &str = "key.keyboard.right.shift";
    /// The left mouse button's GLFW index.
    pub const LEFT: i32 = 0;
    /// How much of the panel the sidebar takes, and a detail row's height.
    pub const ROW_H: f32 = 24.0;
    /// The cards' height and the name bar's, in GUI pixels.
    pub const CARD_H: f32 = 96.0;
    pub const BAR_H: f32 = 20.0;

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
        /// Its grid position in `MODULES`, for per-module state arrays (favorites, blends).
        pub fn index(self) -> usize {
            match self {
                Module::Zoom => 0,
                Module::Fullbright => 1,
            }
        }

        pub fn label(self) -> &'static str {
            match self {
                Module::Zoom => "Zoom",
                Module::Fullbright => "Fullbright",
            }
        }

        /// The card's one-line description, shown truncated on the card and whole here again
        /// on the detail page.
        pub fn blurb(self) -> &'static str {
            match self {
                Module::Zoom => "Hold a key to zoom in, the wheel zooms further.",
                Module::Fullbright => "Full brightness at a keypress, even on servers.",
            }
        }
    }

    /// Every module, in recommended (grid) order.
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

    /// The range settings' (min, max, step, default), by key.
    pub fn range_params(key: &str) -> (f64, f64, f64, f64) {
        if key == "fullbright_boost" {
            (1.0, 3.0, 0.5, 2.0)
        } else {
            (super::zoom::LEVEL_MIN, super::zoom::LEVEL_MAX, 1.0, super::zoom::LEVEL_DEFAULT)
        }
    }

    /// What a click on a detail row does.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub enum Action {
        /// Flips the named toggle setting.
        Toggle(&'static str),
        /// Sets the named range setting from the slider track's clicked fraction.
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
        /// A module card's body: open its detail page.
        Card(Module),
        /// A card's name bar: flip the module on/off in place.
        CardToggle(Module),
        /// A card's top-right star: favorite it or not.
        Favorite(Module),
        /// A category tab: filter the grid (0 all, 1 favorites, 2 visuals, 3 utility).
        Tab(usize),
        /// The sort button: cycle recommended / A-Z / Z-A.
        Sort,
        /// The search box: focus it for typing.
        Search,
        /// The header's back arrow: to the grid.
        Back,
        /// The header's forward arrow: back to the last detail page.
        Forward,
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

    /// `color` with its alpha multiplied by `factor` (0..=1): the open/close fade.
    pub fn fade(color: u32, factor: f32) -> u32 {
        let alpha = ((color >> 24) as f32 * factor.clamp(0.0, 1.0)).round() as u32;
        (alpha.min(255) << 24) | (color & 0x00FF_FFFF)
    }

    /// `a` blended toward `b` by `t` (0 = `a`, 1 = `b`), per channel: the name bars' and
    /// switches' colour interpolation.
    pub fn lerp_color(a: u32, b: u32, t: f32) -> u32 {
        let t = t.clamp(0.0, 1.0);
        let mut out = 0u32;
        for shift in [24, 16, 8, 0] {
            let ca = ((a >> shift) & 0xFF) as f32;
            let cb = ((b >> shift) & 0xFF) as f32;
            out |= ((ca + (cb - ca) * t).round() as u32).min(255) << shift;
        }
        out
    }

    /// `1 - (1 - t)^4`: the ease the open, slide and underline animations run on.
    pub fn ease_out_quart(t: f32) -> f32 {
        let t = t.clamp(0.0, 1.0);
        1.0 - (1.0 - t).powi(4)
    }

    /// The rects that paint a rounded rect ([x, y, w, h], radius `r`): two bands plus
    /// quarter-circle strips in the corners, in GUI pixels. Pure, so it is tested once and
    /// drawn everywhere the panel needs a soft corner.
    pub fn rounded_fill_rects(rect: [f32; 4], r: f32) -> Vec<[f32; 4]> {
        let [x, y, w, h] = rect;
        if w <= 0.0 || h <= 0.0 {
            return Vec::new();
        }
        let r = r.max(0.0).min(w / 2.0).min(h / 2.0);
        if r == 0.0 {
            return vec![rect];
        }
        let mut rects = vec![
            [x + r, y, w - 2.0 * r, h],
            [x, y + r, w, h - 2.0 * r],
        ];
        let steps = 3;
        let s = r / steps as f32;
        for j in 0..steps {
            let mid = (j as f32 + 0.5) * s;
            let inset = r - (r * r - (r - mid) * (r - mid)).sqrt();
            let row_y = j as f32 * s;
            let row_h = s;
            // Top-left, top-right, bottom-left, bottom-right corner strips.
            rects.push([x + inset, y + row_y, r - inset, row_h]);
            rects.push([x + w - r, y + row_y, r - inset, row_h]);
            rects.push([x + inset, y + h - r + row_y, r - inset, row_h]);
            rects.push([x + w - r, y + h - r + row_y, r - inset, row_h]);
        }
        rects
    }

    /// Fills a rounded rect (and a 1px border of `border` around `color` when asked).
    pub fn fill_rounded(
        draw: &mut dyn DrawContext,
        rect: [f32; 4],
        radius: f32,
        border: Option<u32>,
        color: u32,
    ) {
        if let Some(border) = border {
            for part in rounded_fill_rects(rect, radius) {
                draw.fill(part, border);
            }
            let inner = [rect[0] + 1.0, rect[1] + 1.0, rect[2] - 2.0, rect[3] - 2.0];
            for part in rounded_fill_rects(inner, (radius - 1.0).max(0.0)) {
                draw.fill(part, color);
            }
        } else {
            for part in rounded_fill_rects(rect, radius) {
                draw.fill(part, color);
            }
        }
    }

    /// The panel centred in `screen` ([x, y, w, h]), shrunk to fit it.
    pub fn panel_rect(screen: [f32; 4]) -> [f32; 4] {
        let w = super::theme::PANEL_W.min(screen[2].max(0.0));
        let h = super::theme::PANEL_H.min(screen[3].max(0.0));
        let x = screen[0] + ((screen[2] - w) / 2.0).max(0.0);
        let y = screen[1] + ((screen[3] - h) / 2.0).max(0.0);
        [x, y, w, h]
    }

    /// The sidebar's rect within `panel`, and the main area's.
    pub fn sidebar_rect(panel: [f32; 4]) -> [f32; 4] {
        [panel[0], panel[1], super::theme::SIDEBAR_W.min(panel[2]), panel[3]]
    }

    pub fn main_rect(panel: [f32; 4]) -> [f32; 4] {
        let sidebar = super::theme::SIDEBAR_W.min(panel[2]);
        [panel[0] + sidebar, panel[1], (panel[2] - sidebar).max(0.0), panel[3]]
    }

    /// The × zone at the panel's top right.
    pub fn close_zone(panel: [f32; 4]) -> Zone {
        Zone {
            rect: [panel[0] + panel[2] - 26.0, panel[1] + 8.0, 18.0, 18.0],
            kind: ZoneKind::Close,
        }
    }

    /// The header's back and forward arrow zones.
    pub fn nav_arrow_zones(panel: [f32; 4]) -> [Zone; 2] {
        let main = main_rect(panel);
        [
            Zone {
                rect: [main[0] + super::theme::PAD, panel[1] + 8.0, 18.0, 18.0],
                kind: ZoneKind::Back,
            },
            Zone {
                rect: [main[0] + super::theme::PAD + 22.0, panel[1] + 8.0, 18.0, 18.0],
                kind: ZoneKind::Forward,
            },
        ]
    }

    /// The header search box's zone: right of the title, left of the sort button.
    pub fn search_zone(panel: [f32; 4]) -> Zone {
        let close = close_zone(panel);
        let sort_w = 104.0;
        let search_w = 150.0;
        Zone {
            rect: [
                close.rect[0] - 8.0 - sort_w - 8.0 - search_w,
                panel[1] + 8.0,
                search_w,
                18.0,
            ],
            kind: ZoneKind::Search,
        }
    }

    /// The sort button's zone, between the search box and the ×.
    pub fn sort_zone(panel: [f32; 4]) -> Zone {
        let search = search_zone(panel);
        Zone {
            rect: [search.rect[0] + search.rect[2] + 8.0, panel[1] + 8.0, 104.0, 18.0],
            kind: ZoneKind::Sort,
        }
    }

    /// The sort modes' labels, in click order: recommended, A-Z, Z-A.
    pub const SORTS: [&str; 3] = ["Recommended order", "A-Z", "Z-A"];

    /// The sidebar's zones: quick search, Mods (active), Settings.
    pub fn nav_zones(panel: [f32; 4]) -> [Zone; 3] {
        let sidebar = sidebar_rect(panel);
        let w = (sidebar[2] - 16.0).max(0.0);
        [
            Zone {
                rect: [sidebar[0] + 8.0, sidebar[1] + 64.0, w, 22.0],
                kind: ZoneKind::Search,
            },
            Zone {
                rect: [sidebar[0] + 8.0, sidebar[1] + 114.0, w, 24.0],
                kind: ZoneKind::NavMods,
            },
            Zone {
                rect: [sidebar[0] + 8.0, sidebar[1] + 142.0, w, 24.0],
                kind: ZoneKind::OpenSettings,
            },
        ]
    }

    /// The category tabs: index, label, fixed zone width (the count is drawn beside).
    pub const TABS: [(usize, &str, f32); 4] = [
        (0, "All", 58.0),
        (1, "Favorites", 92.0),
        (2, "Visuals", 76.0),
        (3, "Utility", 76.0),
    ];

    /// The tabs' zones under the header, left to right.
    pub fn tab_zones(panel: [f32; 4]) -> Vec<Zone> {
        let main = main_rect(panel);
        let mut zones = Vec::new();
        let mut x = main[0] + super::theme::PAD;
        for &(index, _, width) in &TABS {
            zones.push(Zone {
                rect: [x, panel[1] + 34.0, width, 18.0],
                kind: ZoneKind::Tab(index),
            });
            x += width + super::theme::GAP;
        }
        zones
    }

    /// Whether `module` shows under tab `filter` (favorites are `favs[module.index()]`).
    pub fn tab_shown(module: Module, filter: usize, favs: [bool; 2]) -> bool {
        match filter {
            1 => favs[module.index()],
            2 => module == Module::Fullbright,
            3 => module == Module::Zoom,
            _ => true,
        }
    }

    /// How many modules tab `filter` holds, for its counter.
    pub fn tab_count(filter: usize, favs: [bool; 2]) -> usize {
        MODULES.iter().filter(|m| tab_shown(**m, filter, favs)).count()
    }

    /// The modules the grid shows: tab-filtered, search-filtered (label or blurb, case
    /// insensitive), then ordered (0 recommended, 1 A-Z, 2 Z-A).
    pub fn visible_modules(
        filter: usize,
        search: &str,
        sort: usize,
        favs: [bool; 2],
    ) -> Vec<Module> {
        let needle = search.to_lowercase();
        let mut modules: Vec<Module> = MODULES
            .iter()
            .copied()
            .filter(|m| tab_shown(*m, filter, favs))
            .filter(|m| {
                needle.is_empty()
                    || m.label().to_lowercase().contains(&needle)
                    || m.blurb().to_lowercase().contains(&needle)
            })
            .collect();
        match sort {
            1 => modules.sort_by_key(|m| m.label().to_lowercase()),
            2 => modules.sort_by_key(|m| std::cmp::Reverse(m.label().to_lowercase())),
            _ => {}
        }
        modules
    }

    /// The cards' zones for `modules` (already filtered/ordered), up to 4 per row, wrapping:
    /// per card its favorite star, its name-bar toggle, then its body. `scroll` lifts them.
    pub fn card_zones(panel: [f32; 4], modules: &[Module], scroll: f32) -> Vec<Zone> {
        let main = main_rect(panel);
        let avail = (main[2] - 2.0 * super::theme::PAD).max(0.0);
        let gap = super::theme::GAP;
        let mut cols = ((avail + gap) / (92.0 + gap)) as usize;
        cols = cols.clamp(1, 4);
        let card_w = (avail - (cols - 1) as f32 * gap) / cols as f32;
        let top = panel[1] + 62.0 - scroll;
        let mut zones = Vec::new();
        for (i, module) in modules.iter().enumerate() {
            let col = (i % cols) as f32;
            let row = (i / cols) as f32;
            let rect = [
                main[0] + super::theme::PAD + col * (card_w + gap),
                top + row * (CARD_H + gap),
                card_w,
                CARD_H,
            ];
            zones.push(Zone {
                rect: [rect[0] + rect[2] - 22.0, rect[1] + 4.0, 18.0, 18.0],
                kind: ZoneKind::Favorite(*module),
            });
            zones.push(Zone {
                rect: [rect[0], rect[1] + rect[3] - BAR_H, rect[2], BAR_H],
                kind: ZoneKind::CardToggle(*module),
            });
            zones.push(Zone { rect, kind: ZoneKind::Card(*module) });
        }
        zones
    }

    /// How tall the card grid's content is for `count` shown modules at `panel`'s width.
    pub fn grid_content_height(panel: [f32; 4], count: usize) -> f32 {
        if count == 0 {
            return 0.0;
        }
        let main = main_rect(panel);
        let avail = (main[2] - 2.0 * super::theme::PAD).max(0.0);
        let gap = super::theme::GAP;
        let mut cols = ((avail + gap) / (92.0 + gap)) as usize;
        cols = cols.clamp(1, 4);
        let rows = count.div_ceil(cols) as f32;
        rows * CARD_H + (rows - 1.0) * gap
    }

    /// The grid page's chrome zones: header arrows/search/sort/×, sidebar nav, tabs, cards.
    pub fn grid_zones(panel: [f32; 4], modules: &[Module], scroll: f32) -> Vec<Zone> {
        let mut zones = vec![
            close_zone(panel),
            sort_zone(panel),
            search_zone(panel),
        ];
        zones.extend(nav_arrow_zones(panel));
        zones.extend(nav_zones(panel));
        zones.extend(tab_zones(panel));
        zones.extend(card_zones(panel, modules, scroll));
        zones
    }

    /// A module detail page's chrome zones: header arrows/search/sort/× and sidebar nav.
    pub fn detail_zones(panel: [f32; 4]) -> Vec<Zone> {
        let mut zones = vec![
            close_zone(panel),
            sort_zone(panel),
            search_zone(panel),
        ];
        zones.extend(nav_arrow_zones(panel));
        zones.extend(nav_zones(panel));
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

    /// The slider track's rect within a range row: right-aligned, `width` wide.
    pub fn slider_track(row: [f32; 4], width: f32) -> [f32; 4] {
        [
            row[0] + row[2] - width,
            row[1] + (row[3] - 4.0) / 2.0,
            width,
            4.0,
        ]
    }

    /// The value a click at `mouse_x` on `track` means for a range of `params`
    /// (min, max, step, default): the fraction along the track, quantized to the step.
    pub fn slider_value(
        mouse_x: f32,
        track: [f32; 4],
        params: (f64, f64, f64, f64),
    ) -> f64 {
        let (min, max, step, _) = params;
        if track[2] <= 0.0 {
            return min;
        }
        let frac = ((mouse_x - track[0]) / track[2]).clamp(0.0, 1.0) as f64;
        let raw = min + frac * (max - min);
        ((raw / step).round() * step).clamp(min, max)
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
    /// The panel's current page (grid or a module's detail), its tab filter and sort mode.
    menu_view: menu::View,
    menu_filter: usize,
    menu_sort: usize,
    /// The header search box's text and whether it has the keyboard focus.
    menu_search: String,
    menu_search_focus: bool,
    /// Per-module favorites (the cards' stars), by `Module::index`.
    menu_favs: [bool; 2],
    /// The last detail page opened, for the header's forward arrow.
    menu_last_module: menu::Module,
    /// The grid's scroll offset and where the wheel wants it.
    menu_scroll: f32,
    menu_scroll_target: f32,
    menu_scroll_max: f32,
    /// Animation clocks: open progress, last frame time, page-transition start, tab underline.
    anim_open: f32,
    anim_last_ms: u64,
    view_from: menu::View,
    view_ms: u64,
    pill_x: f32,
    pill_init: bool,
    /// Per-module name-bar blends (0 off, 1 on), eased toward the setting each frame.
    blend_zoom: f32,
    blend_fb: f32,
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
                self.state().anim_open = 0.0;
                self.state().pill_init = false;
                self.state().view_ms = 0;
                self.state().menu_scroll = 0.0;
                self.state().menu_scroll_target = 0.0;
                let now = host.millis();
                self.state().anim_last_ms = now;
                let _ = host.mod_screen_open(ID);
            }
        }
        self.state().menu_down = down;
    }

    /// Changes the panel's page, remembering where it came from for the slide transition
    /// (and the module, for the header's forward arrow).
    fn goto_view(&self, view: menu::View, now: u64) {
        let mut state = self.state();
        if state.menu_view != view {
            state.view_from = state.menu_view;
            state.menu_view = view;
            state.view_ms = now;
            if let menu::View::Detail(module) = view {
                state.menu_last_module = module;
            }
        }
    }

    /// Applies a click on the panel: chrome zones navigate, flip favorites, focus the search
    /// or toggle a module from its card's name bar; a detail row writes its setting. True
    /// when the click was outside the panel and the screen should close — done by the
    /// caller, whose hook may not hold `&mut`. Any click outside the search box unfocuses it.
    fn menu_click(&self, host: &dyn ClientHost, screen: [f32; 4], mouse: [f32; 2]) -> bool {
        let values = menu::Values::read(host);
        let view = self.state().menu_view;
        let filter = self.state().menu_filter;
        let sort = self.state().menu_sort;
        let favs = self.state().menu_favs;
        let search = self.state().menu_search.clone();
        let last_module = self.state().menu_last_module;
        let scroll = self.state().menu_scroll;
        let panel = menu::panel_rect(screen);
        if !menu::inside(mouse, panel) {
            self.state().menu_search_focus = false;
            return true;
        }
        let zones = match view {
            menu::View::Grid => {
                let visible = menu::visible_modules(filter, &search, sort, favs);
                menu::grid_zones(panel, &visible, scroll)
            }
            menu::View::Detail(_) => menu::detail_zones(panel),
        };
        let mut focused_search = false;
        for zone in &zones {
            if !menu::inside(mouse, zone.rect) {
                continue;
            }
            match zone.kind {
                menu::ZoneKind::Close => return true,
                menu::ZoneKind::Search => focused_search = true,
                menu::ZoneKind::OpenSettings => {
                    self.state().menu_open_settings = true;
                    self.state().menu_search_focus = false;
                    return false;
                }
                menu::ZoneKind::NavMods | menu::ZoneKind::Back => {
                    let now = host.millis();
                    self.goto_view(menu::View::Grid, now);
                }
                menu::ZoneKind::Forward => {
                    let now = host.millis();
                    self.goto_view(menu::View::Detail(last_module), now);
                }
                menu::ZoneKind::Tab(index) => {
                    self.state().menu_filter = index;
                }
                menu::ZoneKind::Sort => {
                    self.state().menu_sort = (sort + 1) % menu::SORTS.len();
                    self.state().menu_scroll_target = 0.0;
                }
                menu::ZoneKind::Favorite(module) => {
                    let mut state = self.state();
                    state.menu_favs[module.index()] = !state.menu_favs[module.index()];
                }
                menu::ZoneKind::Card(module) => {
                    let now = host.millis();
                    self.goto_view(menu::View::Detail(module), now);
                }
                menu::ZoneKind::CardToggle(module) => {
                    let key = match module {
                        menu::Module::Zoom => "zoom",
                        menu::Module::Fullbright => fullbright::SETTING,
                    };
                    let on = !host.setting_bool(key).unwrap_or(false);
                    host.set_setting(ID, key, if on { "true" } else { "false" });
                    if module == menu::Module::Fullbright {
                        self.state().fb_pending = Some(on);
                    }
                }
            }
            break;
        }
        self.state().menu_search_focus = focused_search;
        if !matches!(view, menu::View::Detail(_)) {
            return false;
        }
        let menu::View::Detail(module) = view else {
            return false;
        };
        let main = menu::main_rect(panel);
        let rows = menu::module_rows(
            module,
            main[0] + theme::PAD,
            panel[1] + 96.0,
            main[2] - 2.0 * theme::PAD,
            &values,
        );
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
                let params = menu::range_params(key);
                let track = menu::slider_track(row.rect, 150.0);
                if mouse[0] >= track[0] - 4.0 {
                    let value = menu::slider_value(mouse[0], track, params);
                    host.set_setting(ID, key, &value.to_string());
                }
            }
        }
        false
    }

}

/// Truncates `text` with `..` until it fits `max_w` GUI pixels under `draw`.
fn truncated(draw: &dyn DrawContext, text: &str, max_w: f32) -> String {
    let mut out = text.to_owned();
    while out.chars().count() > 3 && draw.text_width(&out) > max_w {
        out.pop();
    }
    if out.len() < text.len() {
        out.push_str("..");
    }
    out
}

/// A module's card icon, drawn from fills: a magnifier for Zoom, a sun for Fullbright.
/// `bg` is the card colour behind the ring's hole.
fn draw_module_icon(
    draw: &mut dyn DrawContext,
    module: menu::Module,
    cx: f32,
    cy: f32,
    color: u32,
    bg: u32,
) {
    match module {
        menu::Module::Zoom => {
            menu::fill_rounded(draw, [cx - 11.0, cy - 13.0, 22.0, 22.0], 11.0, None, color);
            menu::fill_rounded(draw, [cx - 7.5, cy - 9.5, 15.0, 15.0], 7.5, None, bg);
            draw.fill([cx + 7.0, cy + 5.0, 6.0, 6.0], color);
            draw.fill([cx + 12.0, cy + 10.0, 5.0, 5.0], color);
            draw.fill([cx + 16.0, cy + 14.0, 4.0, 4.0], color);
        }
        menu::Module::Fullbright => {
            menu::fill_rounded(draw, [cx - 6.0, cy - 6.0, 12.0, 12.0], 3.0, None, color);
            for (dx, dy, w, h) in [
                (-1.5, -17.0, 3.0, 7.0),
                (-1.5, 10.0, 3.0, 7.0),
                (-17.0, -1.5, 7.0, 3.0),
                (10.0, -1.5, 7.0, 3.0),
                (-13.0, -13.0, 4.0, 4.0),
                (9.0, -13.0, 4.0, 4.0),
                (-13.0, 9.0, 4.0, 4.0),
                (9.0, 9.0, 4.0, 4.0),
            ] {
                draw.fill([cx + dx, cy + dy, w, h], color);
            }
        }
    }
}

/// One page of the panel's main area (grid or a module's detail), shifted by `dx` and
/// faded by `alpha` during a page transition. The sidebar and header are drawn by the
/// caller; click zones always use the unshifted layout.
#[allow(clippy::too_many_arguments)]
fn draw_page(
    draw: &mut dyn DrawContext,
    panel: [f32; 4],
    view: menu::View,
    values: &menu::Values,
    visible: &[menu::Module],
    filter: usize,
    favs: [bool; 2],
    blends: [f32; 2],
    pill_x: f32,
    mouse: [f32; 2],
    scroll: f32,
    alpha: f32,
    dx: f32,
) {
    let fp = [panel[0] + dx, panel[1], panel[2], panel[3]];
    let main = menu::main_rect(fp);
    let c = |color: u32| menu::fade(color, alpha);
    match view {
        menu::View::Grid => {
            for zone in menu::tab_zones(fp) {
                let menu::ZoneKind::Tab(index) = zone.kind else { continue };
                let label = menu::TABS.iter().find(|(i, _, _)| *i == index).map(|(_, l, _)| *l).unwrap_or("");
                let active = index == filter;
                draw.text(
                    label,
                    [zone.rect[0], zone.rect[1] + 4.0],
                    c(if active { theme::INK } else { theme::DIM }),
                    true,
                );
                let count = menu::tab_count(index, favs).to_string();
                draw.text(
                    &count,
                    [zone.rect[0] + draw.text_width(label) + 5.0, zone.rect[1] + 5.0],
                    c(theme::FAINT),
                    true,
                );
            }
            if let Some(active) = menu::tab_zones(fp)
                .iter()
                .find(|z| z.kind == menu::ZoneKind::Tab(filter))
            {
                menu::fill_rounded(
                    draw,
                    [pill_x + dx, fp[1] + 52.0, active.rect[2], 2.0],
                    1.0,
                    None,
                    c(theme::ACCENT),
                );
            }
            let zones = menu::card_zones(fp, visible, scroll);
            if visible.is_empty() {
                let text = "No mods found";
                draw.text(
                    text,
                    [
                        main[0] + (main[2] - draw.text_width(text)) / 2.0,
                        fp[1] + 150.0,
                    ],
                    c(theme::DIM),
                    true,
                );
            }
            for zone in &zones {
                let menu::ZoneKind::Card(module) = zone.kind else { continue };
                let rect = zone.rect;
                let hovered = menu::inside(mouse, rect);
                let base = if hovered { theme::CARD_HOVER } else { theme::CARD };
                menu::fill_rounded(
                    draw,
                    rect,
                    theme::RADIUS_CARD,
                    Some(c(if hovered { theme::BORDER_STRONG } else { theme::BORDER })),
                    c(base),
                );
                let cx = rect[0] + rect[2] / 2.0;
                draw_module_icon(draw, module, cx, rect[1] + 32.0, c(theme::INK), c(base));
                let blurb = truncated(draw, module.blurb(), rect[2] - 14.0);
                draw.text(
                    &blurb,
                    [rect[0] + (rect[2] - draw.text_width(&blurb)) / 2.0, rect[1] + 58.0],
                    c(theme::DIM),
                    true,
                );
                let bar = [rect[0] + 6.0, rect[1] + rect[3] - menu::BAR_H - 6.0, rect[2] - 12.0, menu::BAR_H - 4.0];
                let bar_color = menu::lerp_color(theme::OFF, theme::ACCENT, blends[module.index()]);
                menu::fill_rounded(draw, bar, 7.0, None, c(bar_color));
                let name = module.label();
                draw.text(
                    name,
                    [bar[0] + (bar[2] - draw.text_width(name)) / 2.0, bar[1] + 5.0],
                    c(theme::INK),
                    true,
                );
                if hovered {
                    menu::fill_rounded(draw, rect, theme::RADIUS_CARD, None, c(theme::HOVER_STRIPE));
                }
            }
            for zone in &zones {
                let menu::ZoneKind::Favorite(module) = zone.kind else { continue };
                if favs[module.index()] {
                    let star = "*";
                    let w = draw.text_width(star) * 1.6;
                    draw.text_scaled(
                        star,
                        [zone.rect[0] + (zone.rect[2] - w) / 2.0, zone.rect[1] + 1.0],
                        c(theme::ACCENT),
                        true,
                        1.6,
                    );
                } else {
                    menu::fill_rounded(
                        draw,
                        [zone.rect[0] + 4.0, zone.rect[1] + 4.0, 10.0, 10.0],
                        2.0,
                        Some(c(theme::FAINT)),
                        c(theme::CARD),
                    );
                }
            }
            let content_h = menu::grid_content_height(fp, visible.len());
            let viewport_h = fp[3] - 62.0 - 12.0;
            let max_scroll = (content_h - viewport_h).max(0.0);
            if max_scroll > 0.0 {
                let track = [main[0] + main[2] - 5.0, fp[1] + 62.0, 3.0, viewport_h];
                menu::fill_rounded(draw, track, 1.5, None, c(theme::BORDER));
                let thumb_h = (viewport_h * viewport_h / content_h).max(18.0);
                let thumb_y = track[1] + (viewport_h - thumb_h) * (scroll / max_scroll);
                menu::fill_rounded(draw, [track[0], thumb_y, 3.0, thumb_h], 1.5, None, c(theme::FAINT));
            }
        }
        menu::View::Detail(module) => {
            draw.text_scaled(
                module.label(),
                [main[0] + theme::PAD, fp[1] + 40.0],
                c(theme::INK),
                true,
                1.5,
            );
            let blurb = truncated(draw, module.blurb(), main[2] - 2.0 * theme::PAD);
            draw.text(&blurb, [main[0] + theme::PAD, fp[1] + 66.0], c(theme::DIM), true);
            let rows = menu::module_rows(
                module,
                main[0] + theme::PAD,
                fp[1] + 88.0,
                main[2] - 2.0 * theme::PAD,
                values,
            );
            for row in &rows {
                if menu::inside(mouse, row.rect) {
                    menu::fill_rounded(draw, row.rect, theme::RADIUS_BTN, None, c(theme::HOVER_STRIPE));
                }
                match row.action {
                    menu::Action::Toggle(key) => {
                        draw.text(row.label, [row.rect[0], row.rect[1] + 7.0], c(theme::INK), true);
                        let t = match key {
                            "zoom" => blends[0],
                            "fullbright" => blends[1],
                            _ => {
                                if values.toggle(key) { 1.0 } else { 0.0 }
                            }
                        };
                        let track = [row.rect[0] + row.rect[2] - 42.0, row.rect[1] + 5.0, 34.0, 14.0];
                        menu::fill_rounded(
                            draw,
                            track,
                            7.0,
                            None,
                            c(menu::lerp_color(theme::OFF, theme::ACCENT, t)),
                        );
                        let knob_x = track[0] + 2.0 + t * (track[2] - 14.0);
                        menu::fill_rounded(
                            draw,
                            [knob_x, track[1] + 2.0, 10.0, 10.0],
                            5.0,
                            None,
                            c(theme::INK),
                        );
                    }
                    menu::Action::Range(key) => {
                        draw.text(row.label, [row.rect[0], row.rect[1] + 7.0], c(theme::INK), true);
                        let (min, max, _, _) = menu::range_params(key);
                        let value = if key == "fullbright_boost" {
                            values.fullbright_boost
                        } else {
                            values.zoom_level
                        };
                        let text = if key == "fullbright_boost" {
                            format!("{value:.1}x")
                        } else {
                            format!("{value:.0}x")
                        };
                        let track = menu::slider_track(row.rect, 150.0);
                        let frac = ((value - min) / (max - min)) as f32;
                        menu::fill_rounded(draw, track, 2.0, None, c(theme::OFF));
                        draw.fill([track[0], track[1], track[2] * frac, track[3]], c(theme::ACCENT));
                        menu::fill_rounded(
                            draw,
                            [
                                track[0] + track[2] * frac - 5.0,
                                row.rect[1] + (row.rect[3] - 10.0) / 2.0,
                                10.0,
                                10.0,
                            ],
                            5.0,
                            None,
                            c(theme::INK),
                        );
                        draw.text(
                            &text,
                            [track[0] - draw.text_width(&text) - 8.0, row.rect[1] + 7.0],
                            c(theme::INK),
                            true,
                        );
                    }
                }
            }
        }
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

    /// Our ClickGUI over the world, OneClient-shaped under Horizon colours: blurred game
    /// behind, a sidebar (ASTRAL badge, quick search, grouped nav, profile card), a header
    /// (back/forward, title, search, sort, close) and the current page sliding/fading in.
    /// Animations advance here from the game's millisecond clock, under one short lock.
    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent<'_>) {
        if event.screen.id != "mod" || host.mod_screen() != Some(ID) {
            return;
        }
        let _ = host.apply_screen_blur();
        let values = menu::Values::read(host);
        let panel0 = menu::panel_rect(event.screen.rect);
        let mouse = event.screen.mouse;
        let now = host.millis();
        let visible_now = {
            let state = self.state();
            menu::visible_modules(state.menu_filter, &state.menu_search, state.menu_sort, state.menu_favs)
        };
        let snapshot = {
            let mut s = self.state();
            let dt = if s.anim_last_ms == 0 {
                0.016
            } else {
                (now.saturating_sub(s.anim_last_ms).min(100)) as f32 / 1000.0
            };
            s.anim_last_ms = now;
            s.anim_open = (s.anim_open + dt / 0.22).min(1.0);
            let k = (dt * 10.0).min(1.0);
            s.blend_zoom += ((if values.zoom { 1.0 } else { 0.0 }) - s.blend_zoom) * k;
            s.blend_fb += ((if values.fullbright { 1.0 } else { 0.0 }) - s.blend_fb) * k;
            s.menu_scroll += (s.menu_scroll_target - s.menu_scroll) * (dt * 14.0).min(1.0);
            let content_h = menu::grid_content_height(panel0, visible_now.len());
            let max_scroll = (content_h - (panel0[3] - 62.0 - 12.0)).max(0.0);
            s.menu_scroll_max = max_scroll;
            s.menu_scroll_target = s.menu_scroll_target.clamp(0.0, max_scroll);
            let tab_target = menu::tab_zones(panel0)
                .iter()
                .find(|z| z.kind == menu::ZoneKind::Tab(s.menu_filter))
                .map_or(0.0, |z| z.rect[0]);
            if !s.pill_init {
                s.pill_x = tab_target;
                s.pill_init = true;
            } else {
                s.pill_x += (tab_target - s.pill_x) * (dt * 12.0).min(1.0);
            }
            let view_t = if s.view_ms == 0 {
                1.0
            } else {
                (now.saturating_sub(s.view_ms) as f32 / 240.0).clamp(0.0, 1.0)
            };
            (
                s.menu_view,
                s.view_from,
                view_t,
                s.menu_filter,
                s.menu_sort,
                s.menu_search.clone(),
                s.menu_search_focus,
                s.menu_favs,
                s.anim_open,
                s.pill_x,
                [s.blend_zoom, s.blend_fb],
                s.menu_scroll,
            )
        };
        let (view, view_from, view_t, filter, sort, search, focus, favs, anim_open, pill_x, blends, scroll) =
            snapshot;
        let open_ease = menu::ease_out_quart(anim_open);
        let scale = 0.95 + 0.05 * open_ease;
        let (pw, ph) = (panel0[2] * scale, panel0[3] * scale);
        let panel = [
            panel0[0] + (panel0[2] - pw) / 2.0,
            panel0[1] + (panel0[3] - ph) / 2.0,
            pw,
            ph,
        ];
        let c = |color: u32| menu::fade(color, open_ease);
        let draw = &mut *event.draw;
        let sidebar = menu::sidebar_rect(panel);
        let main = menu::main_rect(panel);

        menu::fill_rounded(draw, panel, theme::RADIUS_PANEL, Some(c(theme::BORDER)), c(theme::BG));
        let sidebar_card = [
            sidebar[0] + 6.0,
            sidebar[1] + 6.0,
            (sidebar[2] - 12.0).max(0.0),
            (sidebar[3] - 12.0).max(0.0),
        ];
        menu::fill_rounded(
            draw,
            sidebar_card,
            theme::RADIUS_PANEL,
            Some(c(theme::BORDER)),
            c(theme::SIDEBAR),
        );
        draw.text_scaled(
            "ASTRAL",
            [sidebar[0] + 14.0, sidebar[1] + 14.0],
            c(theme::ACCENT),
            true,
            1.5,
        );
        let badge = [sidebar[0] + 14.0, sidebar[1] + 36.0, 56.0, 13.0];
        menu::fill_rounded(draw, badge, theme::RADIUS_CHIP, Some(c(theme::BORDER_STRONG)), c(theme::SURFACE));
        draw.text("HORIZON", [badge[0] + 5.0, badge[1] + 3.0], c(theme::DIM), true);
        for zone in menu::nav_zones(panel) {
            let hovered = menu::inside(mouse, zone.rect);
            match zone.kind {
                menu::ZoneKind::Search => {
                    menu::fill_rounded(
                        draw,
                        zone.rect,
                        theme::RADIUS_BTN,
                        Some(c(if focus { theme::ACCENT } else { theme::BORDER })),
                        c(theme::SURFACE),
                    );
                    let label: String = if search.is_empty() {
                        "Search".to_owned()
                    } else {
                        search.clone()
                    };
                    let label = truncated(&*draw, &label, (zone.rect[2] - 52.0).max(0.0));
                    draw.text(
                        &label,
                        [zone.rect[0] + 8.0, zone.rect[1] + 6.0],
                        c(if search.is_empty() { theme::DIM } else { theme::INK }),
                        true,
                    );
                    let mut chip_x = zone.rect[0] + zone.rect[2] - 8.0;
                    for (text, w) in [("K", 14.0), ("Ctrl", 26.0)] {
                        chip_x -= w;
                        let chip = [chip_x, zone.rect[1] + 4.0, w, 14.0];
                        menu::fill_rounded(draw, chip, theme::RADIUS_CHIP, Some(c(theme::BORDER)), c(theme::CARD));
                        draw.text(text, [chip[0] + 3.0, chip[1] + 3.0], c(theme::DIM), true);
                        chip_x -= 4.0;
                    }
                }
                menu::ZoneKind::NavMods => {
                    menu::fill_rounded(draw, zone.rect, theme::RADIUS_BTN, None, c(theme::ACCENT));
                    draw.fill([zone.rect[0] + 5.0, zone.rect[1] + 9.0, 4.0, 4.0], c(theme::INK));
                    draw.text("Mods", [zone.rect[0] + 16.0, zone.rect[1] + 7.0], c(theme::INK), true);
                }
                menu::ZoneKind::OpenSettings => {
                    if hovered {
                        menu::fill_rounded(draw, zone.rect, theme::RADIUS_BTN, None, c(theme::HOVER_STRIPE));
                    }
                    draw.fill(
                        [zone.rect[0] + 5.0, zone.rect[1] + 9.0, 4.0, 4.0],
                        c(theme::DIM),
                    );
                    draw.text(
                        "Settings",
                        [zone.rect[0] + 16.0, zone.rect[1] + 7.0],
                        c(if hovered { theme::INK } else { theme::DIM }),
                        true,
                    );
                }
                _ => {}
            }
        }
        draw.text(
            "MODS & OPTIONS",
            [sidebar[0] + 14.0, sidebar[1] + 100.0],
            c(theme::FAINT),
            true,
        );
        let profile = [
            sidebar[0] + 14.0,
            sidebar[1] + sidebar[3] - 58.0,
            (sidebar[2] - 28.0).max(0.0),
            44.0,
        ];
        menu::fill_rounded(draw, profile, theme::RADIUS_BTN, Some(c(theme::BORDER)), c(theme::SURFACE));
        menu::fill_rounded(
            draw,
            [profile[0] + 6.0, profile[1] + 8.0, 28.0, 28.0],
            theme::RADIUS_BTN,
            None,
            c(theme::ACCENT),
        );
        let a_w = draw.text_width("A") * 1.6;
        draw.text_scaled(
            "A",
            [profile[0] + 6.0 + (28.0 - a_w) / 2.0, profile[1] + 14.0],
            c(theme::INK),
            true,
            1.6,
        );
        draw.text("Astral Menu", [profile[0] + 42.0, profile[1] + 10.0], c(theme::INK), true);
        draw.text("Horizon 26.4.1", [profile[0] + 42.0, profile[1] + 24.0], c(theme::DIM), true);

        let [back_zone, forward_zone] = menu::nav_arrow_zones(panel);
        let back_color = if view == menu::View::Grid { theme::FAINT } else { theme::INK };
        let fwd_color = if view == menu::View::Grid { theme::INK } else { theme::FAINT };
        draw.text("<", [back_zone.rect[0] + 5.0, back_zone.rect[1] + 4.0], c(back_color), true);
        draw.text(">", [forward_zone.rect[0] + 5.0, forward_zone.rect[1] + 4.0], c(fwd_color), true);
        let title = match view {
            menu::View::Grid => "Mods",
            menu::View::Detail(module) => module.label(),
        };
        draw.text_scaled(
            title,
            [main[0] + theme::PAD + 44.0, panel[1] + 9.0],
            c(theme::INK),
            true,
            1.3,
        );
        let search_box = menu::search_zone(panel);
        menu::fill_rounded(
            draw,
            search_box.rect,
            theme::RADIUS_BTN,
            Some(c(if focus { theme::ACCENT } else { theme::BORDER })),
            c(theme::SURFACE),
        );
        let shown = if search.is_empty() {
            if focus { "|".to_owned() } else { "Search mods...".to_owned() }
        } else if focus {
            format!("{search}|")
        } else {
            search.clone()
        };
        let shown = truncated(&*draw, &shown, (search_box.rect[2] - 12.0).max(0.0));
        draw.text(
            &shown,
            [search_box.rect[0] + 8.0, search_box.rect[1] + 5.0],
            c(if search.is_empty() { theme::DIM } else { theme::INK }),
            true,
        );
        let sort_box = menu::sort_zone(panel);
        menu::fill_rounded(
            draw,
            sort_box.rect,
            theme::RADIUS_BTN,
            Some(c(theme::BORDER)),
            c(theme::SURFACE),
        );
        let sort_label = truncated(&*draw, menu::SORTS[sort], 92.0);
        draw.text(&sort_label, [sort_box.rect[0] + 8.0, sort_box.rect[1] + 5.0], c(theme::INK), true);
        let close = menu::close_zone(panel);
        draw.text(
            "X",
            [close.rect[0] + 4.0, close.rect[1] + 4.0],
            c(if menu::inside(mouse, close.rect) { theme::INK } else { theme::DIM }),
            true,
        );

        let ease = menu::ease_out_quart(view_t);
        if view_t < 1.0 && view_from != view {
            let dir = if matches!(view, menu::View::Detail(_)) { -1.0 } else { 1.0 };
            draw_page(
                draw,
                panel,
                view_from,
                &values,
                &visible_now,
                filter,
                favs,
                blends,
                pill_x,
                mouse,
                scroll,
                open_ease * (1.0 - ease),
                dir * (1.0 - ease) * 24.0,
            );
            draw_page(
                draw,
                panel,
                view,
                &values,
                &visible_now,
                filter,
                favs,
                blends,
                pill_x,
                mouse,
                scroll,
                open_ease * ease,
                -dir * (1.0 - ease) * 24.0,
            );
        } else {
            draw_page(
                draw,
                panel,
                view,
                &values,
                &visible_now,
                filter,
                favs,
                blends,
                pill_x,
                mouse,
                scroll,
                open_ease,
                0.0,
            );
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
    /// Typing into the menu's search box while it has focus.
    fn screen_char_typed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenCharTypedPreEvent<'_>,
    ) -> Flow {
        if event.screen.id != "mod" || host.mod_screen() != Some(ID) {
            return Flow::Continue;
        }
        if !self.state().menu_search_focus {
            return Flow::Continue;
        }
        if !event.c.is_control() {
            let mut state = self.state();
            if state.menu_search.chars().count() < 32 {
                state.menu_search.push(event.c);
            }
        }
        Flow::Cancel
    }

    /// Ctrl+K / Ctrl+F focuses the search box; while it has focus, Backspace deletes and
    /// Escape only unfocuses; otherwise Escape goes back a page (the game closes on the grid).
    fn screen_key_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenKeyPressedPreEvent<'_>,
    ) -> Flow {
        if event.screen.id != "mod" || host.mod_screen() != Some(ID) {
            return Flow::Continue;
        }
        let ctrl = event.modifiers & 2 != 0;
        if ctrl && (event.key == "key.keyboard.k" || event.key == "key.keyboard.f") {
            self.state().menu_search_focus = true;
            return Flow::Cancel;
        }
        let focus = self.state().menu_search_focus;
        if focus && event.key == "key.keyboard.backspace" {
            let mut state = self.state();
            state.menu_search.pop();
            return Flow::Cancel;
        }
        if event.key == "key.keyboard.escape" {
            if focus {
                self.state().menu_search_focus = false;
                return Flow::Cancel;
            }
            let view = self.state().menu_view;
            if matches!(view, menu::View::Detail(_)) {
                let now = host.millis();
                self.goto_view(menu::View::Grid, now);
                return Flow::Cancel;
            }
        }
        Flow::Continue
    }

    /// The wheel over the grid scrolls it (smoothed in the drawing).
    fn screen_mouse_scrolled_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseScrolledPreEvent<'_>,
    ) -> Flow {
        if event.screen.id != "mod" || host.mod_screen() != Some(ID) {
            return Flow::Continue;
        }
        let view = self.state().menu_view;
        if view != menu::View::Grid {
            return Flow::Continue;
        }
        let panel = menu::panel_rect(event.screen.rect);
        if !menu::inside(event.screen.mouse, menu::main_rect(panel)) {
            return Flow::Continue;
        }
        let current = self.state().menu_scroll_target;
        let max = self.state().menu_scroll_max;
        self.state().menu_scroll_target =
            (current - event.scroll[1] as f32 * 28.0).clamp(0.0, max);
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
            [
                (640.0 - theme::PANEL_W) / 2.0,
                (360.0 - theme::PANEL_H) / 2.0,
                theme::PANEL_W,
                theme::PANEL_H
            ]
        );
        assert_eq!(menu::panel_rect([0.0, 0.0, 300.0, 200.0]), [0.0, 0.0, 300.0, 200.0]);
    }

    #[test]
    fn visible_modules_follow_tab_search_and_sort() {
        let none = [false, false];
        assert_eq!(menu::visible_modules(0, "", 0, none), [menu::Module::Zoom, menu::Module::Fullbright]);
        assert_eq!(menu::visible_modules(2, "", 0, none), [menu::Module::Fullbright], "Visuals");
        assert_eq!(menu::visible_modules(3, "", 0, none), [menu::Module::Zoom], "Utility");
        assert!(menu::visible_modules(1, "", 0, none).is_empty(), "Favorites, none yet");
        assert_eq!(
            menu::visible_modules(1, "", 0, [true, false]),
            [menu::Module::Zoom]
        );
        assert_eq!(menu::visible_modules(0, "bright", 0, none), [menu::Module::Fullbright]);
        assert_eq!(menu::visible_modules(0, "ZOOM", 0, none), [menu::Module::Zoom]);
        assert_eq!(
            menu::visible_modules(0, "", 1, none),
            [menu::Module::Fullbright, menu::Module::Zoom],
            "A-Z"
        );
        assert_eq!(
            menu::visible_modules(0, "", 2, none),
            [menu::Module::Zoom, menu::Module::Fullbright],
            "Z-A"
        );
        assert_eq!(menu::tab_count(0, none), 2);
        assert_eq!(menu::tab_count(1, [true, true]), 2);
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
        let off_fb = menu::Values { fullbright: false, ..on };
        assert_eq!(menu::module_rows(menu::Module::Fullbright, 0.0, 0.0, 100.0, &off_fb).len(), 1);
    }

    #[test]
    fn the_menu_hit_tests_and_steps_by_thirds() {
        assert!(menu::inside([5.0, 5.0], [0.0, 0.0, 10.0, 10.0]));
        assert!(!menu::inside([10.0, 5.0], [0.0, 0.0, 10.0, 10.0]));
        assert!(!menu::inside([5.0, -1.0], [0.0, 0.0, 10.0, 10.0]));
    }

    #[test]
    fn sliders_quantize_to_their_step() {
        let track = [0.0, 0.0, 100.0, 4.0];
        let zoom = menu::range_params("zoom_level");
        assert_eq!(menu::slider_value(0.0, track, zoom), 2.0);
        assert_eq!(menu::slider_value(50.0, track, zoom), 6.0);
        assert_eq!(menu::slider_value(100.0, track, zoom), 10.0);
        assert_eq!(menu::slider_value(13.0, track, zoom), 3.0);
        assert_eq!(menu::slider_value(-20.0, track, zoom), 2.0);
        let boost = menu::range_params("fullbright_boost");
        assert_eq!(menu::slider_value(25.0, track, boost), 1.5);
        assert_eq!(menu::slider_value(100.0, track, boost), 3.0);
    }

    #[test]
    fn rounded_rects_stay_inside_and_fade_and_lerp() {
        let rects = menu::rounded_fill_rects([10.0, 10.0, 50.0, 30.0], 8.0);
        assert!(!rects.is_empty());
        for rect in &rects {
            assert!(rect[0] >= 10.0 && rect[1] >= 10.0);
            assert!(rect[0] + rect[2] <= 60.0 && rect[1] + rect[3] <= 40.0);
            assert!(rect[2] > 0.0 && rect[3] > 0.0);
        }
        assert_eq!(menu::rounded_fill_rects([0.0, 0.0, 0.0, 10.0], 4.0).len(), 0);
        assert_eq!(menu::fade(0xFF11_2233, 0.0), 0x0011_2233);
        assert_eq!(menu::fade(0xFF11_2233, 1.0), 0xFF11_2233);
        assert_eq!(menu::lerp_color(0xFF00_0000, 0xFF3B_6BFF, 0.0), 0xFF00_0000);
        assert_eq!(menu::lerp_color(0xFF00_0000, 0xFF3B_6BFF, 1.0), 0xFF3B_6BFF);
        assert_eq!(menu::ease_out_quart(0.0), 0.0);
        assert_eq!(menu::ease_out_quart(1.0), 1.0);
    }
}
