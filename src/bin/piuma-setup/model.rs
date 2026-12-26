//! The editor's own mirror of `piuma.json`: plain structs with defaults,
//! the serializer/deserializer keeping the file's exact shape (absent
//! keys stay absent) and the source-type name mapping shared by the
//! pickers, the labels and the save path.
use std::collections::BTreeMap;
use std::path::PathBuf;

use serde_json::{Map, Value as JsonValue};
use std::cell::RefCell;

thread_local! {
    /// Bridges the layout array built with the panel block to the root
    /// object (`panels` is a Config field, not a panel field).
    static ROOT_PANELS_PLACEHOLDER: RefCell<Option<JsonValue>> = const { RefCell::new(None) };
}

use crate::config;
use crate::controls::sorted_rules;
use crate::state::{config_dir, PiumaSetup};


/// The `panel.wallpaper` block (roadmap2 #1): whether the bar draws the
/// desktop background itself, and whether it is an image (cover fit) or
/// a solid colour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WallpaperCfg {
    pub enabled: bool,
    pub mode: String,
    pub path: String,
    pub color: String,
}

impl Default for WallpaperCfg {
    fn default() -> Self {
        // Absent fields fall back exactly like the bar's serde defaults.
        Self { enabled: false, mode: "image".to_string(), path: String::new(), color: String::new() }
    }
}

/// The `panel.screen_corners` block (roadmap angoli-schermo): the
/// rounded-corner masks drawn over every screen corner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreenCornersCfg {
    pub enable: bool,
    pub color: String,
    pub radius: u32,
}

impl Default for ScreenCornersCfg {
    fn default() -> Self {
        // The first edit's defaults = what the bar falls back to when a
        // field is missing (config.rs): on, black, 32 px.
        ScreenCornersCfg { enable: true, color: "#000000".to_string(), radius: 32 }
    }
}

/// Applies one screen-corners edit, creating the block with its
/// defaults on first use — the bar reads an absent key as "off", so the
/// block only ever appears after the user touched the feature.
pub(crate) fn corners_set(config: &mut PiumaConfig, edit: impl FnOnce(&mut ScreenCornersCfg)) {
    edit(config.screen_corners.get_or_insert_with(ScreenCornersCfg::default));
}

/// The `panel.tweaks` block (Tweaks tab): session settings that patch
/// the compositor at runtime instead of the bar's own look.
#[derive(Debug, Clone, PartialEq)]
pub struct TweaksCfg {
    pub dynamic_gaps: Option<DynamicGapsCfg>,
    pub window_menu: Option<WindowMenuCfg>,
    pub shadows: Option<ShadowsCfg>,
    pub borders: Option<BordersCfg>,
    pub screensaver: Option<ScreensaverCfg>,
    pub video_dim: Option<VideoDimCfg>,
    pub glass: Option<GlassCfg>,
    pub cursor: Option<CursorCfg>,
}

/// `panel.tweaks.cursor`: Hyprland's `cursor:no_warps`. Defaults mirror
/// the bar (off, warps stopped once the tweak is on).
#[derive(Debug, Clone, PartialEq)]
pub struct CursorCfg {
    pub enabled: bool,
    pub no_warps: bool,
}

impl Default for CursorCfg {
    fn default() -> Self {
        Self {
            enabled: false,
            no_warps: true,
        }
    }
}

/// The cursor block, created with the bar's defaults on first use.
pub(crate) fn cursor_mut(config: &mut PiumaConfig) -> &mut CursorCfg {
    config
        .tweaks
        .get_or_insert(TweaksCfg {
            dynamic_gaps: None,
            window_menu: None,
            shadows: None,
            borders: None,
            screensaver: None,
            video_dim: None,
            glass: None,
            cursor: None,
        })
        .cursor
        .get_or_insert_with(CursorCfg::default)
}

/// `panel.tweaks.glass`: compositor blur behind piuma's surfaces and the
/// bar alpha that lets it show. Defaults mirror the bar (off, 0.35).
#[derive(Debug, Clone, PartialEq)]
pub struct GlassCfg {
    pub enabled: bool,
    pub opacity: f32,
}

impl Default for GlassCfg {
    fn default() -> Self {
        Self {
            enabled: false,
            opacity: 0.35,
        }
    }
}

pub(crate) fn glass_mut(config: &mut PiumaConfig) -> &mut GlassCfg {
    config
        .tweaks
        .get_or_insert(TweaksCfg {
            dynamic_gaps: None,
            window_menu: None,
            shadows: None,
            borders: None,
            screensaver: None,
            video_dim: None,
            glass: None,
            cursor: None,
        })
        .glass
        .get_or_insert_with(GlassCfg::default)
}

/// `panel.tweaks.screensaver`: the idle overlay. Defaults mirror the
/// bar (off, 10 minutes).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScreensaverCfg {
    pub enabled: bool,
    pub minutes: u32,
}

impl Default for ScreensaverCfg {
    fn default() -> Self {
        Self {
            enabled: false,
            minutes: 10,
        }
    }
}

/// The screensaver block, created with the bar's defaults on first use.
pub(crate) fn screensaver_mut(config: &mut PiumaConfig) -> &mut ScreensaverCfg {
    config
        .tweaks
        .get_or_insert(TweaksCfg {
            dynamic_gaps: None,
            window_menu: None,
            shadows: None,
            borders: None,
            screensaver: None,
            video_dim: None,
            glass: None,
            cursor: None,
        })
        .screensaver
        .get_or_insert_with(ScreensaverCfg::default)
}

/// `panel.tweaks.video_dim`: dim everything but a playing video's window
/// after the idle delay. Defaults mirror the bar (off, 2 minutes, 60%).
#[derive(Debug, Clone, PartialEq)]
pub struct VideoDimCfg {
    pub enabled: bool,
    pub minutes: u32,
    pub strength: f32,
}

impl Default for VideoDimCfg {
    fn default() -> Self {
        Self {
            enabled: false,
            minutes: 2,
            strength: 0.6,
        }
    }
}

/// The video-dim block, created with the bar's defaults on first use.
pub(crate) fn video_dim_mut(config: &mut PiumaConfig) -> &mut VideoDimCfg {
    config
        .tweaks
        .get_or_insert(TweaksCfg {
            dynamic_gaps: None,
            window_menu: None,
            shadows: None,
            borders: None,
            screensaver: None,
            video_dim: None,
            glass: None,
            cursor: None,
        })
        .video_dim
        .get_or_insert_with(VideoDimCfg::default)
}

/// `panel.tweaks.borders`: Hyprland's window borders. Defaults mirror
/// the bar's serde fallbacks (Hyprland's own values).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BordersCfg {
    pub enabled: bool,
    pub size: i32,
    pub active: String,
    pub inactive: String,
}

/// Hyprland's own border colours (`rgba(33ccffee)` / `rgba(595959aa)`),
/// shown when the block is absent and the live value cannot be read.
pub(crate) const BORDER_ACTIVE: &str = "#33ccffee";
pub(crate) const BORDER_INACTIVE: &str = "#595959aa";

impl Default for BordersCfg {
    fn default() -> Self {
        Self {
            enabled: false,
            size: 1,
            active: BORDER_ACTIVE.to_string(),
            inactive: BORDER_INACTIVE.to_string(),
        }
    }
}

/// The border block, created with the bar's defaults on first use.
pub(crate) fn borders_mut(config: &mut PiumaConfig) -> &mut BordersCfg {
    config
        .tweaks
        .get_or_insert(TweaksCfg {
            dynamic_gaps: None,
            window_menu: None,
            shadows: None,
            borders: None,
            screensaver: None,
            video_dim: None,
            glass: None,
            cursor: None,
        })
        .borders
        .get_or_insert_with(BordersCfg::default)
}

/// `panel.tweaks.shadows`: Hyprland's `decoration:shadow:*`. Defaults
/// mirror the bar's serde fallbacks (Hyprland's own values).
#[derive(Debug, Clone, PartialEq)]
pub struct ShadowsCfg {
    pub enabled: bool,
    pub range: i32,
    pub render_power: i32,
    pub sharp: bool,
    pub color: String,
    pub color_inactive: String,
    pub offset: [i32; 2],
    pub scale: f32,
}

/// Hyprland's own shadow colours (`0x99000000` / `0xffffffff`) in the
/// config's RGBA order: the editor shows them when the block is absent.
pub(crate) const SHADOW_COLOR: &str = "#00000099";
pub(crate) const SHADOW_COLOR_INACTIVE: &str = "#ffffffff";

impl Default for ShadowsCfg {
    fn default() -> Self {
        Self {
            enabled: false,
            range: 10,
            render_power: 1,
            sharp: false,
            color: SHADOW_COLOR.to_string(),
            color_inactive: SHADOW_COLOR_INACTIVE.to_string(),
            offset: [0, 0],
            scale: 1.0,
        }
    }
}

/// The shadow block, created with the bar's defaults on first use: an
/// absent block means nothing is written to Hyprland.
pub(crate) fn shadows_mut(config: &mut PiumaConfig) -> &mut ShadowsCfg {
    config
        .tweaks
        .get_or_insert(TweaksCfg {
            dynamic_gaps: None,
            window_menu: None,
            shadows: None,
            borders: None,
            screensaver: None,
            video_dim: None,
            glass: None,
            cursor: None,
        })
        .shadows
        .get_or_insert_with(ShadowsCfg::default)
}

/// `panel.tweaks.window_menu`: the floating close/float/sticky menu that
/// follows the focused window. Defaults match the bar (off, top-center).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowMenuCfg {
    pub enabled: bool,
    pub position: String,
    pub hide_idle: bool,
    pub hide_after: u32,
}

impl Default for WindowMenuCfg {
    fn default() -> Self {
        Self {
            enabled: false,
            position: "top-center".to_string(),
            hide_idle: false,
            hide_after: 30,
        }
    }
}

/// The positions the bar accepts, in picker order: (config value, label).
pub(crate) const WINDOW_MENU_POSITIONS: [(&str, &str); 6] = [
    ("top-left", "Top left"),
    ("top-center", "Top center"),
    ("top-right", "Top right"),
    ("bottom-left", "Bottom left"),
    ("bottom-center", "Bottom center"),
    ("bottom-right", "Bottom right"),
];

/// The menu's label for a stored position ("top-center" → "Top center").
pub(crate) fn window_menu_label(position: &str) -> &'static str {
    WINDOW_MENU_POSITIONS
        .iter()
        .find(|(key, _)| *key == position)
        .map(|(_, label)| *label)
        .unwrap_or("Top center")
}

/// `panel.tweaks.dynamic_gaps`: shrink Hyprland's `gaps_in` as more
/// windows open. Defaults match the bar's serde fallbacks (off, 4..16).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DynamicGapsCfg {
    pub enabled: bool,
    pub min: i32,
    pub max: i32,
}

impl Default for DynamicGapsCfg {
    fn default() -> Self {
        Self { enabled: false, min: 4, max: 16 }
    }
}

/// Applies one dynamic-gaps edit, creating the blocks (with the bar's
/// defaults) on first use: absent = the tweak does nothing.
pub(crate) fn dynamic_gaps_mut(config: &mut PiumaConfig) -> &mut DynamicGapsCfg {
    config
        .tweaks
        .get_or_insert(TweaksCfg {
            dynamic_gaps: None,
            window_menu: None,
            shadows: None,
            borders: None,
            screensaver: None,
            video_dim: None,
            glass: None,
            cursor: None,
        })
        .dynamic_gaps
        .get_or_insert_with(DynamicGapsCfg::default)
}

/// The window-menu edit, creating the blocks on first use: absent means
/// the menu is off and the bar never opens its socket.
pub(crate) fn window_menu_mut(config: &mut PiumaConfig) -> &mut WindowMenuCfg {
    config
        .tweaks
        .get_or_insert(TweaksCfg {
            dynamic_gaps: None,
            window_menu: None,
            shadows: None,
            borders: None,
            screensaver: None,
            video_dim: None,
            glass: None,
            cursor: None,
        })
        .window_menu
        .get_or_insert_with(WindowMenuCfg::default)
}

/// One extra bar managed by the setup: placement plus the named sections
/// it shows (section definitions stay global).
#[derive(Debug, Clone, Default)]
pub struct PanelDraft {
    pub output: Option<String>,
    pub anchor: Option<String>,
    pub align: Option<String>,
    pub sections: Option<Vec<String>>,
    /// Comma-separated draft mirrored by the text field (not serialized).
    pub sections_text: String,
}

// Configuration structure for GUI - mirrors src/config.rs
#[derive(Debug, Clone)]
pub struct PiumaConfig {
    pub font: Option<String>,
    pub font_size: u32,
    /// Bold panel text (roadmap M2): `None` = key absent (the bar reads
    /// false) — written only when set, so a save never injects the key.
    pub bold: Option<bool>,
    /// Theme resolving the sensors' `icon` names (roadmap N1): `None` =
    /// key absent (the bar falls back to the system icon-theme setting).
    pub icon_theme: Option<String>,
    /// Edge (px) every sensor, tray and taskbar icon draws at; `None` =
    /// key absent (auto: the row's own fit, capped by the bar).
    pub icon_size: Option<u32>,
    /// Freedesktop autostart launch with the bar (roadmap N2): `None` =
    /// key absent (the bar never scans or spawns anything).
    pub autostart: Option<bool>,
    /// The user's per-app autostart selection (`panel.autostart_disabled`):
    /// file names piuma must not launch. Empty = key absent; the bar
    /// prunes stale names before launching, and no autostart file is
    /// ever written — other desktop environments keep their own view.
    pub autostart_disabled: Vec<String>,
    /// GTK theme bridge generation (roadmap N3): `None` = key absent (no
    /// file written or removed).
    pub app_theme: Option<bool>,
    /// Draw each section's title above its sensors (bar default: true).
    pub section_title: Option<bool>,
    /// Value-change animation mode: `None`/`off`, `underline` or `sheen`.
    pub value_effect: Option<String>,
    /// Light/dark variant of the bar and generated app themes: `None`
    /// (absent) = dark, `Some("light")` = light.
    pub theme_mode: Option<String>,
    /// Desktop background the bar draws itself (roadmap2 #1): `None` =
    /// key absent (the bar opens no background window).
    pub wallpaper: Option<WallpaperCfg>,
    /// Bar colours derived from the wallpaper at runtime: `None` = key
    /// absent. Only this switch is persisted — the extracted tones
    /// never reach the file (they live in the bar's memory).
    pub wallpaper_palette: Option<bool>,
    /// Rounded screen corners (roadmap angoli-schermo): `None` = key
    /// absent (the bar draws no masks).
    pub screen_corners: Option<ScreenCornersCfg>,
    pub section_layout: String,
    pub default_section_weight: u32,
    pub default_bg_color: Option<String>,
    pub default_text_color: Option<String>,
    pub anchor: Option<String>,
    pub align: Option<String>,
    /// Monitor the bar binds to (absent/"auto" = focused).
    pub output: Option<String>,
    /// First panel's section subset (absent/empty = every section).
    pub visible_sections: Option<Vec<String>>,
    /// Comma-separated draft mirrored by the text field (not serialized).
    pub root_sections_text: String,
    /// Extra panels after the first one.
    pub panels: Vec<PanelDraft>,
    pub thickness: u32,
    /// `panel.gap`: distance from the screen edge the bar anchors to;
    /// 0 = docked (the historic flush bar).
    pub gap: u32,
    /// `panel.floating_radius`: radius of the floating bar's outer
    /// corners; `None` = key absent (the bar falls back to the
    /// screen-corner radius, then the section one).
    pub floating_radius: Option<u32>,
    pub sensor_defaults: SensorDefaults,
    pub section_defaults: SectionDefaults,
    /// `panel.notifications`: presence gates piuma's D-Bus server, so
    /// `None` and `Some` are meaningful states (the GUI toggle).
    pub notifications: Option<NotificationsCfg>,
    /// `panel.tweaks`: absent = every session tweak off.
    pub tweaks: Option<TweaksCfg>,
    pub sections: Vec<Section>,
}

/// The `panel.notifications` block with resolved values: the editor
/// shows concrete values, so enabling writes every key (identical
/// behaviour to omitting them — these are piuma's runtime defaults:
/// server 5000/20/true, popup white text on black, grey border).
#[derive(Debug, Clone)]
pub struct NotificationsCfg {
    pub default_timeout_ms: u32,
    pub history_size: u32,
    pub replace_existing: bool,
    // Popup card style (mirrors `PopupStyle` in src/main.rs).
    pub font_size: u32,
    pub text_color: String,
    pub text_color_hover: String,
    pub bg_color: String,
    pub bg_color_hover: String,
    pub border_color: String,
    pub border_color_hover: String,
    pub border_width: i32,
    pub border_radius: i32,
    pub border_type: String,
    pub padding: i32,
    /// Popup screen position (roadmap M4): `auto` reproduces the historic
    /// opposite-corner layout; the six explicit keys place the cards.
    pub popup_position: String,
    /// Horizontal screen-edge margin in px (roadmap M4).
    pub popup_margin_h: i32,
    /// Vertical screen-edge margin in px (roadmap M4).
    pub popup_margin_v: i32,
}

/// Server defaults from `src/notifications.rs` (Settings::DEFAULTS) and
/// popup defaults from `src/main.rs` (PopupStyle::default).
impl Default for NotificationsCfg {
    fn default() -> Self {
        Self {
            default_timeout_ms: 5_000,
            history_size: 20,
            replace_existing: true,
            font_size: 12,
            text_color: "#ffffff".to_string(),
            text_color_hover: "#ffffff".to_string(),
            bg_color: "#000000".to_string(),
            bg_color_hover: "#000000".to_string(),
            border_color: "#808080".to_string(),
            border_color_hover: "#808080".to_string(),
            border_width: 1,
            border_radius: 10,
            border_type: "full".to_string(),
            padding: 12,
            popup_position: "auto".to_string(),
            popup_margin_h: 8,
            popup_margin_v: 8,
        }
    }
}

/// Style defaults for every sensor (style fields only, no action).
#[derive(Debug, Clone, Default)]
pub struct SensorDefaults {
    pub text_color: Option<String>,
    pub bg_color: Option<String>,
    pub text_color_hover: Option<String>,
    pub bg_color_hover: Option<String>,
    pub border_color: Option<String>,
    pub border_color_hover: Option<String>,
    pub border_width: Option<i32>,
    pub border_width_hover: Option<i32>,
    pub border_radius: Option<i32>,
    pub border_type: Option<String>,
    pub padding: Option<i32>,
}

/// Style defaults for every section (style fields only, no layout/weight);
/// mirrors `panel.section_defaults` in src/config.rs.
#[derive(Debug, Clone, Default)]
pub struct SectionDefaults {
    pub bg_color: Option<String>,
    pub text_color: Option<String>,
    pub border_color: Option<String>,
    pub border_width: Option<i32>,
    pub border_radius: Option<i32>,
    pub border_type: Option<String>,
    /// Section content inset on a horizontal bar; absent = 4.
    pub content_padding: Option<i32>,
    /// Section content inset on a vertical bar; absent = 2.
    pub content_padding_narrow: Option<i32>,
    /// Only sides NOT flush with a screen edge get rounded borders
    /// (roadmap M3); `None` (absent) = false.
    pub respect_screen_edges: Option<bool>,
}

#[derive(Debug, Clone)]
pub struct Section {
    pub name: Option<String>,
    /// Section layout override; `None` = inherit the panel `section_layout`.
    pub layout: Option<String>,
    pub weight: Option<u32>,
    pub bg_color: Option<String>,
    pub text_color: Option<String>,
    pub border_color: Option<String>,
    pub border_width: Option<i32>,
    pub border_radius: Option<i32>,
    pub border_type: Option<String>,
    /// The section collapses to a dot in the bar (see `collapsible`).
    pub collapsible: bool,
    pub sensors: Vec<Sensor>,
}

#[derive(Debug, Clone)]
pub struct Sensor {
    pub name: Option<String>,
    pub description: Option<String>,
    /// Freedesktop icon name rendered before the sensor (roadmap N1):
    /// `None` = key absent (text only).
    pub icon: Option<String>,
    pub source_type: String,
    pub source_config: SourceConfig,
    pub text_color: Option<String>,
    pub bg_color: Option<String>,
    pub text_color_hover: Option<String>,
    pub bg_color_hover: Option<String>,
    pub border_color: Option<String>,
    pub border_color_hover: Option<String>,
    pub border_width: Option<i32>,
    pub border_width_hover: Option<i32>,
    pub border_radius: Option<i32>,
    pub border_type: Option<String>,
    pub padding: Option<i32>,
    pub action: Option<String>,
    pub draw_graph: bool,
    /// Opt this sensor into the panel's value-change effect.
    pub effect: bool,
    /// `value_display`: `numeric`, `grid`, `bar` or `both`; absent =
    /// `both`.
    pub value_display: Option<String>,
    /// `used_net*` grid reference (`scale_max`): `"12M"`, `"1.5G"`, …
    /// absent = the recent peak.
    pub scale_max: Option<String>,
    /// Threshold colours for the displayed value (`color_rules`), the
    /// highest `min` the reading reaches wins on the bar; `None` = the
    /// sensor's plain `text_color` everywhere (mirrors src/config.rs).
    pub color_rules: Option<Vec<config::ColorRule>>,
}

#[derive(Debug, Clone)]
#[derive(Default)]
pub struct SourceConfig {
    pub command: Option<String>,
    pub env_var: Option<String>,
    pub static_text: Option<String>,
    pub interface: Option<String>,
    pub device: Option<String>,
    pub format: Option<String>,
    /// `workspace_dots`: number of circles (absent = 10).
    pub count: Option<u32>,
    /// `taskbar`: show window titles beside the icons (absent = false).
    pub show_titles: bool,
    /// `command`: minimum seconds between two runs (absent/0 = every
    /// tick); keeps expensive commands off the 1 Hz loop.
    pub interval: Option<u32>,
    /// Raw draft of the interval field (not serialized): the text input
    /// borrows it, so partial input ("3" before the "0") stays visible.
    pub interval_text: String,
}

impl Default for PiumaConfig {
    fn default() -> Self {
        PiumaConfig {
            font: Some("Noto Sans".to_string()),
            font_size: 12,
            bold: None,
            icon_theme: None,
            icon_size: None,
            autostart: None,
            autostart_disabled: Vec::new(),
            app_theme: None,
            wallpaper: None,
            wallpaper_palette: None,
            screen_corners: None,
            section_layout: "horizontal".to_string(),
            section_title: None,
            value_effect: None,
            theme_mode: None,
            default_section_weight: 1,
            default_bg_color: Some("#1a1b26".to_string()),
            default_text_color: Some("#e8e8e8".to_string()),
            anchor: Some("top".to_string()),
            align: Some("center".to_string()),
            output: None,
            visible_sections: None,
            root_sections_text: String::new(),
            panels: Vec::new(),
            thickness: 32,
            gap: 0,
            floating_radius: None,
            sensor_defaults: SensorDefaults::default(),
            section_defaults: SectionDefaults::default(),
            notifications: None,
            tweaks: None,
            sections: vec![Section::default()],
        }
    }
}

impl Default for Section {
    fn default() -> Self {
        Section {
            name: Some("System".to_string()),
            layout: Some("horizontal".to_string()),
            weight: None,
            bg_color: Some("#2d2d3a".to_string()),
            text_color: Some("#ff6b6b".to_string()),
            border_color: None,
            border_width: None,
            border_radius: None,
            border_type: None,
            collapsible: false,
            sensors: vec![Sensor::default()],
        }
    }
}

impl Default for Sensor {
    fn default() -> Self {
        Sensor {
            name: Some("CPU".to_string()),
            description: None,
            icon: None,
            source_type: "perc_cpu".to_string(),
            source_config: SourceConfig::default(),
            text_color: None,
            bg_color: None,
            text_color_hover: None,
            bg_color_hover: None,
            border_color: None,
            border_color_hover: None,
            border_width: None,
            border_width_hover: None,
            border_radius: None,
            border_type: None,
            padding: None,
            action: None,
            draw_graph: false,
            effect: false,
            value_display: None,
            scale_max: None,
            color_rules: None,
        }
    }
}



impl PiumaSetup {
    pub(crate) fn config_to_json(&self) -> JsonValue {
        let mut panel = Map::new();

        if let Some(font) = &self.config.font {
            panel.insert("font".to_string(), JsonValue::String(font.clone()));
        }
        panel.insert("font_size".to_string(), JsonValue::Number(self.config.font_size.into()));
        if let Some(b) = self.config.bold {
            panel.insert("bold".to_string(), JsonValue::Bool(b));
        }
        if let Some(theme) = &self.config.icon_theme {
            panel.insert("icon_theme".to_string(), JsonValue::String(theme.clone()));
        }
        if let Some(size) = self.config.icon_size {
            panel.insert("icon_size".to_string(), JsonValue::Number(size.into()));
        }
        if let Some(a) = self.config.autostart {
            panel.insert("autostart".to_string(), JsonValue::Bool(a));
        }
        if !self.config.autostart_disabled.is_empty() {
            panel.insert(
                "autostart_disabled".to_string(),
                JsonValue::Array(
                    self.config
                        .autostart_disabled
                        .iter()
                        .cloned()
                        .map(JsonValue::String)
                        .collect(),
                ),
            );
        }
        if let Some(t) = self.config.app_theme {
            panel.insert("app_theme".to_string(), JsonValue::Bool(t));
        }
        if let Some(t) = self.config.section_title {
            panel.insert("section_title".to_string(), JsonValue::Bool(t));
        }
        if let Some(effect) = &self.config.value_effect {
            panel.insert("value_effect".to_string(), JsonValue::String(effect.clone()));
        }
        if let Some(mode) = &self.config.theme_mode {
            panel.insert("theme_mode".to_string(), JsonValue::String(mode.clone()));
        }
        // Only the toggle travels to the file: the palette it selects is
        // derived at runtime and never serialized.
        if let Some(p) = self.config.wallpaper_palette {
            panel.insert("wallpaper_palette".to_string(), JsonValue::Bool(p));
        }
        // The wallpaper block is written whole (present = configured,
        // absent = untouched, so a save never injects the key).
        if let Some(w) = &self.config.wallpaper {
            let mut wp = Map::new();
            wp.insert("enabled".to_string(), JsonValue::Bool(w.enabled));
            wp.insert("mode".to_string(), JsonValue::String(w.mode.clone()));
            wp.insert("path".to_string(), JsonValue::String(w.path.clone()));
            if !w.color.is_empty() {
                wp.insert("color".to_string(), JsonValue::String(w.color.clone()));
            }
            panel.insert("wallpaper".to_string(), JsonValue::Object(wp));
        }
        // The corners block follows the same rule (roadmap angoli).
        if let Some(c) = &self.config.screen_corners {
            let mut sc = Map::new();
            sc.insert("enable".to_string(), JsonValue::Bool(c.enable));
            sc.insert("color".to_string(), JsonValue::String(c.color.clone()));
            sc.insert("radius".to_string(), JsonValue::Number(c.radius.into()));
            panel.insert("screen_corners".to_string(), JsonValue::Object(sc));
        }
        // Session tweaks: the block is written only after the user
        // touched the tab (absent = every tweak off).
        if let Some(t) = &self.config.tweaks {
            let mut tw = Map::new();
            if let Some(g) = &t.dynamic_gaps {
                let mut dg = Map::new();
                dg.insert("enabled".to_string(), JsonValue::Bool(g.enabled));
                dg.insert("min".to_string(), JsonValue::Number(g.min.into()));
                dg.insert("max".to_string(), JsonValue::Number(g.max.into()));
                tw.insert("dynamic_gaps".to_string(), JsonValue::Object(dg));
            }
            if let Some(w) = &t.window_menu {
                let mut wm = Map::new();
                wm.insert("enabled".to_string(), JsonValue::Bool(w.enabled));
                wm.insert("position".to_string(), JsonValue::String(w.position.clone()));
                wm.insert("hide_idle".to_string(), JsonValue::Bool(w.hide_idle));
                wm.insert("hide_after".to_string(), JsonValue::Number(w.hide_after.into()));
                tw.insert("window_menu".to_string(), JsonValue::Object(wm));
            }
            if let Some(s) = &t.shadows {
                let mut sh = Map::new();
                sh.insert("enabled".to_string(), JsonValue::Bool(s.enabled));
                sh.insert("range".to_string(), JsonValue::Number(s.range.into()));
                sh.insert("render_power".to_string(), JsonValue::Number(s.render_power.into()));
                sh.insert("sharp".to_string(), JsonValue::Bool(s.sharp));
                sh.insert("color".to_string(), JsonValue::String(s.color.clone()));
                sh.insert("color_inactive".to_string(), JsonValue::String(s.color_inactive.clone()));
                sh.insert(
                    "offset".to_string(),
                    JsonValue::Array(vec![s.offset[0].into(), s.offset[1].into()]),
                );
                sh.insert("scale".to_string(), JsonValue::from(s.scale as f64));
                tw.insert("shadows".to_string(), JsonValue::Object(sh));
            }
            if let Some(b) = &t.borders {
                let mut bd = Map::new();
                bd.insert("enabled".to_string(), JsonValue::Bool(b.enabled));
                bd.insert("size".to_string(), JsonValue::Number(b.size.into()));
                bd.insert("active".to_string(), JsonValue::String(b.active.clone()));
                bd.insert("inactive".to_string(), JsonValue::String(b.inactive.clone()));
                tw.insert("borders".to_string(), JsonValue::Object(bd));
            }
            if let Some(g) = &t.glass {
                let mut gc = Map::new();
                gc.insert("enabled".to_string(), JsonValue::Bool(g.enabled));
                gc.insert("opacity".to_string(), JsonValue::from(g.opacity as f64));
                tw.insert("glass".to_string(), JsonValue::Object(gc));
            }
            if let Some(sv) = &t.screensaver {
                let mut sc = Map::new();
                sc.insert("enabled".to_string(), JsonValue::Bool(sv.enabled));
                sc.insert("minutes".to_string(), JsonValue::Number(sv.minutes.into()));
                tw.insert("screensaver".to_string(), JsonValue::Object(sc));
            }
            if let Some(vd) = &t.video_dim {
                let mut dim = Map::new();
                dim.insert("enabled".to_string(), JsonValue::Bool(vd.enabled));
                dim.insert("minutes".to_string(), JsonValue::Number(vd.minutes.into()));
                dim.insert("strength".to_string(), JsonValue::from(vd.strength as f64));
                tw.insert("video_dim".to_string(), JsonValue::Object(dim));
            }
            if let Some(c) = &t.cursor {
                let mut cur = Map::new();
                cur.insert("enabled".to_string(), JsonValue::Bool(c.enabled));
                cur.insert("no_warps".to_string(), JsonValue::Bool(c.no_warps));
                tw.insert("cursor".to_string(), JsonValue::Object(cur));
            }
            if !tw.is_empty() {
                panel.insert("tweaks".to_string(), JsonValue::Object(tw));
            }
        }
        panel.insert("section_layout".to_string(), JsonValue::String(self.config.section_layout.clone()));
        panel.insert("default_section_weight".to_string(), JsonValue::Number(self.config.default_section_weight.into()));

        if let Some(bg) = &self.config.default_bg_color {
            panel.insert("default_bg_color".to_string(), JsonValue::String(bg.clone()));
        }
        if let Some(tc) = &self.config.default_text_color {
            panel.insert("default_text_color".to_string(), JsonValue::String(tc.clone()));
        }
        if let Some(anchor) = &self.config.anchor {
            panel.insert("anchor".to_string(), JsonValue::String(anchor.clone()));
        }
        if let Some(align) = &self.config.align {
            panel.insert("align".to_string(), JsonValue::String(align.clone()));
        }
        if let Some(output) = &self.config.output {
            panel.insert("output".to_string(), JsonValue::String(output.clone()));
        }
        // Layouts: the first mirrors the root panel; extras follow. The
        // array is omitted for a plain single-panel config, so old files
        // stay untouched.
        if !self.config.panels.is_empty() || self.config.visible_sections.is_some() {
            let mut layouts = Vec::new();
            layouts.push(layout_to_json(
                &self.config.output,
                &self.config.anchor,
                &self.config.align,
                &self.config.visible_sections,
            ));
            for draft in &self.config.panels {
                layouts.push(layout_to_json(
                    &draft.output,
                    &draft.anchor,
                    &draft.align,
                    &draft.sections,
                ));
            }
            // `panels` lives at the config root (Config.panels), not in
            // the panel block.
            let root_panels = JsonValue::Array(layouts);
            // Defer: inserted into the root below via a temporary map.
            ROOT_PANELS_PLACEHOLDER.with(|slot| *slot.borrow_mut() = Some(root_panels));
        }
        panel.insert("thickness".to_string(), JsonValue::Number(self.config.thickness.into()));
        // The floating bar is the exception, not the rule: the key stays
        // out until the user floats the bar (absent = docked), and the
        // radius stays out while it follows the screen corners.
        if self.config.gap > 0 {
            panel.insert("gap".to_string(), JsonValue::Number(self.config.gap.into()));
        }
        if let Some(radius) = self.config.floating_radius {
            panel.insert(
                "floating_radius".to_string(),
                JsonValue::Number(radius.into()),
            );
        }

        // `panel.notifications`: whole block in or out (it gates the D-Bus
        // server); the editor writes every key explicitly, style included.
        if let Some(n) = &self.config.notifications {
            let mut block = Map::new();
            block.insert(
                "default_timeout_ms".to_string(),
                JsonValue::Number(n.default_timeout_ms.into()),
            );
            block.insert("history_size".to_string(), JsonValue::Number(n.history_size.into()));
            block.insert("replace_existing".to_string(), JsonValue::Bool(n.replace_existing));
            block.insert(
                "font_size".to_string(),
                JsonValue::Number(n.font_size.into()),
            );
            block.insert(
                "popup_position".to_string(),
                JsonValue::String(n.popup_position.clone()),
            );
            block.insert(
                "popup_margin_h".to_string(),
                JsonValue::Number(n.popup_margin_h.into()),
            );
            block.insert(
                "popup_margin_v".to_string(),
                JsonValue::Number(n.popup_margin_v.into()),
            );
            for (k, v) in [
                ("text_color", &n.text_color),
                ("text_color_hover", &n.text_color_hover),
                ("bg_color", &n.bg_color),
                ("bg_color_hover", &n.bg_color_hover),
                ("border_color", &n.border_color),
                ("border_color_hover", &n.border_color_hover),
                ("border_type", &n.border_type),
            ] {
                block.insert(k.to_string(), JsonValue::String(v.clone()));
            }
            for (k, v) in [
                ("border_width", n.border_width),
                ("border_radius", n.border_radius),
                ("padding", n.padding),
            ] {
                block.insert(k.to_string(), JsonValue::Number(v.into()));
            }
            panel.insert("notifications".to_string(), JsonValue::Object(block));
        }

        // Sensor style defaults: written only when at least one field is set.
        let d = &self.config.sensor_defaults;
        let mut defaults_map = Map::new();
        for (key, val) in [
            ("text_color", &d.text_color),
            ("bg_color", &d.bg_color),
            ("text_color_hover", &d.text_color_hover),
            ("bg_color_hover", &d.bg_color_hover),
            ("border_color", &d.border_color),
            ("border_color_hover", &d.border_color_hover),
            ("border_type", &d.border_type),
        ] {
            if let Some(v) = val {
                defaults_map.insert(key.to_string(), JsonValue::String(v.clone()));
            }
        }
        for (key, val) in [
            ("border_width", &d.border_width),
            ("border_width_hover", &d.border_width_hover),
            ("border_radius", &d.border_radius),
            ("padding", &d.padding),
        ] {
            if let Some(v) = val {
                defaults_map.insert(key.to_string(), JsonValue::Number((*v).into()));
            }
        }
        if !defaults_map.is_empty() {
            panel.insert("sensor_defaults".to_string(), JsonValue::Object(defaults_map));
        }

        // Section style defaults: written only when at least one field is set.
        let sd = &self.config.section_defaults;
        let mut sec_map = Map::new();
        for (key, val) in [
            ("bg_color", &sd.bg_color),
            ("text_color", &sd.text_color),
            ("border_color", &sd.border_color),
            ("border_type", &sd.border_type),
        ] {
            if let Some(v) = val {
                sec_map.insert(key.to_string(), JsonValue::String(v.clone()));
            }
        }
        for (key, val) in [
            ("border_width", &sd.border_width),
            ("border_radius", &sd.border_radius),
            ("content_padding", &sd.content_padding),
            ("content_padding_narrow", &sd.content_padding_narrow),
        ] {
            if let Some(v) = val {
                sec_map.insert(key.to_string(), JsonValue::Number((*v).into()));
            }
        }
        if let Some(v) = sd.respect_screen_edges {
            sec_map.insert("respect_screen_edges".to_string(), JsonValue::Bool(v));
        }
        if !sec_map.is_empty() {
            panel.insert("section_defaults".to_string(), JsonValue::Object(sec_map));
        }

        let sections_vec: Vec<JsonValue> = self.config.sections.iter().map(|s| self.section_to_json(s)).collect();
        panel.insert("sections".to_string(), JsonValue::Array(sections_vec));

        let mut root = Map::new();
        root.insert("panel".to_string(), JsonValue::Object(panel));
        if let Some(panels) = ROOT_PANELS_PLACEHOLDER.with(|slot| slot.borrow_mut().take()) {
            root.insert("panels".to_string(), panels);
        }
        JsonValue::Object(root)
    }

    fn source_to_json(&self, sensor: &Sensor) -> JsonValue {
        let mut map = Map::new();
        map.insert("type".to_string(), JsonValue::String(sensor.source_type.clone()));

        match sensor.source_type.as_str() {
            // Parameterized types; load_sensor guarantees canonical names,
            // so the keys written here always match the piuma.json schema.
            "net_state" | "used_netdown" | "used_netup" => {
                if let Some(iface) = &sensor.source_config.interface {
                    map.insert("interface".to_string(), JsonValue::String(iface.clone()));
                }
            }
            "perc_volume" | "volume_meter" => {
                if let Some(device) = &sensor.source_config.device {
                    map.insert("device".to_string(), JsonValue::String(device.clone()));
                }
            }
            "clock" | "calendar" => {
                if let Some(format) = &sensor.source_config.format {
                    map.insert("format".to_string(), JsonValue::String(format.clone()));
                }
            }
            "command" => {
                if let Some(cmd) = &sensor.source_config.command {
                    map.insert("command".to_string(), JsonValue::String(cmd.clone()));
                }
                if let Some(interval) = sensor.source_config.interval.filter(|i| *i > 0) {
                    map.insert("interval".to_string(), JsonValue::Number(interval.into()));
                }
            }
            "env_var" => {
                if let Some(ev) = &sensor.source_config.env_var {
                    map.insert("env_var".to_string(), JsonValue::String(ev.clone()));
                }
            }
            "static_text" => {
                if let Some(st) = &sensor.source_config.static_text {
                    map.insert("static_text".to_string(), JsonValue::String(st.clone()));
                }
            }
            "workspace_dots" => {
                if let Some(count) = sensor.source_config.count {
                    map.insert("count".to_string(), JsonValue::Number(count.into()));
                }
            }
            "taskbar" => {
                if sensor.source_config.show_titles {
                    map.insert("show_titles".to_string(), JsonValue::Bool(true));
                }
            }
            // The same `count` field, under the key the bar expects.
            "list" => {
                if let Some(cmd) = &sensor.source_config.command {
                    map.insert("command".to_string(), JsonValue::String(cmd.clone()));
                }
                if let Some(interval) = sensor.source_config.interval.filter(|i| *i > 0) {
                    map.insert("interval".to_string(), JsonValue::Number(interval.into()));
                }
                if let Some(lines) = sensor.source_config.count {
                    map.insert("max_lines".to_string(), JsonValue::Number(lines.into()));
                }
            }
            _ => {}
        }

        JsonValue::Object(map)
    }

    fn sensor_to_json(&self, sensor: &Sensor) -> JsonValue {
        let mut map = Map::new();
        if let Some(name) = &sensor.name {
            map.insert("name".to_string(), JsonValue::String(name.clone()));
        }
        if let Some(desc) = &sensor.description {
            map.insert("description".to_string(), JsonValue::String(desc.clone()));
        }
        if let Some(icon) = &sensor.icon {
            map.insert("icon".to_string(), JsonValue::String(icon.clone()));
        }
        map.insert("source".to_string(), self.source_to_json(sensor));

        for (key, opt) in [
            ("text_color", &sensor.text_color),
            ("bg_color", &sensor.bg_color),
            ("text_color_hover", &sensor.text_color_hover),
            ("bg_color_hover", &sensor.bg_color_hover),
            ("border_color", &sensor.border_color),
            ("border_color_hover", &sensor.border_color_hover),
            ("border_type", &sensor.border_type),
        ] {
            if let Some(val) = opt {
                map.insert(key.to_string(), JsonValue::String(val.clone()));
            }
        }

        if let Some(action) = &sensor.action {
            map.insert("action".to_string(), JsonValue::String(action.clone()));
        }
        // Saved only when on: an absent key keeps the file minimal and
        // means "no graph" forever (serde default).
        if sensor.draw_graph {
            map.insert("draw_graph".to_string(), JsonValue::Bool(true));
        }
        if sensor.effect {
            map.insert("effect".to_string(), JsonValue::Bool(true));
        }
        if let Some(mode) = &sensor.value_display {
            map.insert("value_display".to_string(), JsonValue::String(mode.clone()));
        }
        if let Some(max) = sensor.scale_max.as_deref().filter(|m| !m.trim().is_empty()) {
            map.insert("scale_max".to_string(), JsonValue::String(max.to_string()));
        }

        // Threshold colour rules, stored sorted by ascending `min` (the
        // order the bar evaluates them); absent/empty = key omitted, like
        // every other optional style field.
        if let Some(rules) = &sensor.color_rules {
            let array: Vec<JsonValue> = sorted_rules(rules.clone())
                .into_iter()
                .filter_map(|r| {
                    let mut obj = Map::new();
                    // from_f64 fails on NaN/inf, which no JSON file can
                    // carry either — such a rule is dropped, never written.
                    obj.insert("min".to_string(), JsonValue::Number(serde_json::Number::from_f64(r.min)?));
                    obj.insert("color".to_string(), JsonValue::String(r.color));
                    Some(JsonValue::Object(obj))
                })
                .collect();
            if !array.is_empty() {
                map.insert("color_rules".to_string(), JsonValue::Array(array));
            }
        }

        for (key, opt) in [
            ("border_width", &sensor.border_width),
            ("border_width_hover", &sensor.border_width_hover),
            ("border_radius", &sensor.border_radius),
            ("padding", &sensor.padding),
        ] {
            if let Some(val) = opt {
                map.insert(key.to_string(), JsonValue::Number((*val).into()));
            }
        }

        JsonValue::Object(map)
    }

    fn section_to_json(&self, section: &Section) -> JsonValue {
        let mut map = Map::new();
        if let Some(name) = &section.name {
            map.insert("name".to_string(), JsonValue::String(name.clone()));
        }
        // Layout written only when set: an absent key means "inherit the
        // panel section_layout", writing it would freeze the inheritance.
        if let Some(layout) = &section.layout {
            map.insert("layout".to_string(), JsonValue::String(layout.clone()));
        }
        if let Some(w) = section.weight {
            map.insert("weight".to_string(), JsonValue::Number(w.into()));
        }
        if let Some(bg) = &section.bg_color {
            map.insert("bg_color".to_string(), JsonValue::String(bg.clone()));
        }
        if let Some(tc) = &section.text_color {
            map.insert("text_color".to_string(), JsonValue::String(tc.clone()));
        }
        if let Some(bc) = &section.border_color {
            map.insert("border_color".to_string(), JsonValue::String(bc.clone()));
        }
        for (key, val) in [("border_width", section.border_width), ("border_radius", section.border_radius)] {
            if let Some(v) = val {
                map.insert(key.to_string(), JsonValue::Number(v.into()));
            }
        }
        if let Some(bt) = &section.border_type {
            map.insert("border_type".to_string(), JsonValue::String(bt.clone()));
        }
        if section.collapsible {
            map.insert("collapsible".to_string(), JsonValue::Bool(true));
        }
        let sensors_vec: Vec<JsonValue> = section.sensors.iter().map(|s| self.sensor_to_json(s)).collect();
        map.insert("sensors".to_string(), JsonValue::Array(sensors_vec));
        JsonValue::Object(map)
    }

    /// Pretty-printed JSON of the current config: exactly what Save would
    /// write. A serialization error is returned so the save path can report
    /// it instead of writing an empty file (`unwrap_or_default` did that).
    pub(crate) fn serialize(&self) -> Result<String, String> {
        serde_json::to_string_pretty(&self.config_to_json())
            .map_err(|e| format!("Error serializing config: {}", e))
    }
}

impl PiumaSetup {
    pub(crate) fn load_from_json(&mut self, content: &str) -> Result<(), String> {
        let json: JsonValue = serde_json::from_str(content).map_err(|e| e.to_string())?;
        let panel = json.get("panel").ok_or("Missing panel")?;
        // Reset to an all-absent state before applying the file: the
        // *_default() values are templates for items created in the UI, not
        // file content — seeding from them wrote defaults back on save
        // whenever a key was absent (and the old "keep previous state" merge
        // leaked leftovers of the previously loaded file). Errors above leave
        // the current config untouched. Non-Option fields always get written,
        // so they hold piuma's own fallbacks to stay behaviour-neutral:
        // font_size 14 = DEFAULT_FONT_SIZE, section_layout "horizontal" and
        // weight 1 = main.rs fallbacks, thickness 32 = config.rs default.
        self.config = PiumaConfig {
            font: None,
            font_size: 14,
            bold: None,
            icon_theme: None,
            icon_size: None,
            autostart: None,
            autostart_disabled: Vec::new(),
            app_theme: None,
            wallpaper: None,
            wallpaper_palette: None,
            screen_corners: None,
            section_layout: "horizontal".to_string(),
            section_title: None,
            value_effect: None,
            theme_mode: None,
            default_section_weight: 1,
            default_bg_color: None,
            default_text_color: None,
            anchor: None,
            align: None,
            output: None,
            visible_sections: None,
            root_sections_text: String::new(),
            panels: Vec::new(),
            thickness: 32,
            gap: 0,
            floating_radius: None,
            sensor_defaults: SensorDefaults::default(),
            section_defaults: SectionDefaults::default(),
            notifications: None,
            tweaks: None,
            sections: Vec::new(),
        };

        if let Some(font) = panel.get("font").and_then(|v| v.as_str()) {
            self.config.font = Some(font.to_string());
        }
        if let Some(fs_) = panel.get("font_size").and_then(|v| v.as_u64()) {
            self.config.font_size = fs_ as u32;
        }
        // Absent `bold` stays `None` (reset default): the bar reads false.
        self.config.bold = panel.get("bold").and_then(|v| v.as_bool());
        // Absent `icon_theme` stays `None`: the bar falls back to the
        // system icon-theme setting (roadmap N1).
        self.config.icon_theme = panel
            .get("icon_theme")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        // Absent `icon_size` stays `None` (auto: the row's own fit).
        self.config.icon_size = panel
            .get("icon_size")
            .and_then(|v| v.as_u64())
            .map(|v| v as u32);
        // Absent `autostart` stays `None` (reset default): the bar reads
        // false and never scans the autostart directories (roadmap N2).
        self.config.autostart = panel.get("autostart").and_then(|v| v.as_bool());
        // Absent `autostart_disabled` stays empty (reset default): the
        // bar only skips what the spec itself skips. Stale names are
        // pruned at save and again by the bar's next start.
        self.config.autostart_disabled = panel
            .get("autostart_disabled")
            .and_then(|v| v.as_array())
            .map(|items| {
                items
                    .iter()
                    .filter_map(|item| item.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        // Absent `app_theme` stays `None`: no bridge file is written or
        // removed (roadmap N3).
        self.config.app_theme = panel.get("app_theme").and_then(|v| v.as_bool());
        // Absent `section_title` stays `None` (the bar draws titles by
        // default); an explicit false is kept as-is.
        self.config.section_title = panel.get("section_title").and_then(|v| v.as_bool());
        self.config.value_effect = panel
            .get("value_effect")
            .and_then(|v| v.as_str())
            .map(str::to_string);
        self.config.theme_mode = panel
            .get("theme_mode")
            .and_then(|v| v.as_str())
            .filter(|mode| matches!(*mode, "dark" | "light"))
            .map(str::to_string);
        // Absent `wallpaper` stays `None`: the bar draws no background
        // (roadmap2 #1). A partial block falls back per field.
        self.config.wallpaper = panel.get("wallpaper").and_then(|v| {
            v.as_object().map(|o| WallpaperCfg {
                enabled: o.get("enabled").and_then(JsonValue::as_bool).unwrap_or(false),
                mode: o
                    .get("mode")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("image")
                    .to_string(),
                path: o.get("path").and_then(JsonValue::as_str).unwrap_or_default().to_string(),
                color: o.get("color").and_then(JsonValue::as_str).unwrap_or_default().to_string(),
            })
        });
        // Absent `screen_corners` stays `None`: the bar draws no corner
        // masks (roadmap angoli-schermo). A partial block falls back per
        // field, exactly like the bar's own serde defaults.
        self.config.screen_corners = panel.get("screen_corners").and_then(|v| {
            v.as_object().map(|o| ScreenCornersCfg {
                enable: o.get("enable").and_then(JsonValue::as_bool).unwrap_or(false),
                color: o.get("color").and_then(JsonValue::as_str).unwrap_or("#000000").to_string(),
                radius: o.get("radius").and_then(JsonValue::as_u64).unwrap_or(32) as u32,
            })
        });
        // Absent `tweaks` stays `None` (every session tweak off). A
        // partial block falls back per field, like the bar's serde.
        self.config.tweaks = panel.get("tweaks").and_then(|v| {
            v.as_object().map(|o| TweaksCfg {
                dynamic_gaps: o.get("dynamic_gaps").and_then(|g| {
                    g.as_object().map(|g| DynamicGapsCfg {
                        enabled: g.get("enabled").and_then(JsonValue::as_bool).unwrap_or(false),
                        min: g.get("min").and_then(JsonValue::as_i64).unwrap_or(4) as i32,
                        max: g.get("max").and_then(JsonValue::as_i64).unwrap_or(16) as i32,
                    })
                }),
                window_menu: o.get("window_menu").and_then(|w| {
                    w.as_object().map(|w| WindowMenuCfg {
                        enabled: w.get("enabled").and_then(JsonValue::as_bool).unwrap_or(false),
                        position: w
                            .get("position")
                            .and_then(JsonValue::as_str)
                            .map(str::to_string)
                            .unwrap_or_else(|| WindowMenuCfg::default().position),
                        hide_idle: w
                            .get("hide_idle")
                            .and_then(JsonValue::as_bool)
                            .unwrap_or(false),
                        hide_after: w
                            .get("hide_after")
                            .and_then(JsonValue::as_i64)
                            .unwrap_or(30) as u32,
                    })
                }),
                shadows: o.get("shadows").and_then(|v| {
                    v.as_object().map(|v| {
                        let d = ShadowsCfg::default();
                        let offset = v
                            .get("offset")
                            .and_then(JsonValue::as_array)
                            .map(|list| {
                                [
                                    list.first().and_then(JsonValue::as_i64).unwrap_or(0) as i32,
                                    list.get(1).and_then(JsonValue::as_i64).unwrap_or(0) as i32,
                                ]
                            })
                            .unwrap_or(d.offset);
                        ShadowsCfg {
                            enabled: v.get("enabled").and_then(JsonValue::as_bool).unwrap_or(false),
                            range: v.get("range").and_then(JsonValue::as_i64).unwrap_or(d.range as i64) as i32,
                            render_power: v
                                .get("render_power")
                                .and_then(JsonValue::as_i64)
                                .unwrap_or(d.render_power as i64) as i32,
                            sharp: v.get("sharp").and_then(JsonValue::as_bool).unwrap_or(d.sharp),
                            color: v
                                .get("color")
                                .and_then(JsonValue::as_str)
                                .map(str::to_string)
                                .unwrap_or(d.color),
                            color_inactive: v
                                .get("color_inactive")
                                .and_then(JsonValue::as_str)
                                .map(str::to_string)
                                .unwrap_or(d.color_inactive),
                            offset,
                            scale: v.get("scale").and_then(JsonValue::as_f64).unwrap_or(d.scale as f64) as f32,
                        }
                    })
                }),
                glass: o.get("glass").and_then(|v| {
                    v.as_object().map(|v| {
                        let d = GlassCfg::default();
                        GlassCfg {
                            enabled: v.get("enabled").and_then(JsonValue::as_bool).unwrap_or(false),
                            opacity: v
                                .get("opacity")
                                .and_then(JsonValue::as_f64)
                                .unwrap_or(d.opacity as f64) as f32,
                        }
                    })
                }),
                screensaver: o.get("screensaver").and_then(|v| {
                    v.as_object().map(|v| {
                        let d = ScreensaverCfg::default();
                        ScreensaverCfg {
                            enabled: v.get("enabled").and_then(JsonValue::as_bool).unwrap_or(false),
                            minutes: v
                                .get("minutes")
                                .and_then(JsonValue::as_u64)
                                .unwrap_or(d.minutes as u64) as u32,
                        }
                    })
                }),
                video_dim: o.get("video_dim").and_then(|v| {
                    v.as_object().map(|v| {
                        let d = VideoDimCfg::default();
                        VideoDimCfg {
                            enabled: v.get("enabled").and_then(JsonValue::as_bool).unwrap_or(false),
                            minutes: v
                                .get("minutes")
                                .and_then(JsonValue::as_u64)
                                .unwrap_or(d.minutes as u64) as u32,
                            strength: v
                                .get("strength")
                                .and_then(JsonValue::as_f64)
                                .unwrap_or(d.strength as f64) as f32,
                        }
                    })
                }),
                cursor: o.get("cursor").and_then(|v| {
                    v.as_object().map(|v| {
                        let d = CursorCfg::default();
                        CursorCfg {
                            enabled: v.get("enabled").and_then(JsonValue::as_bool).unwrap_or(false),
                            no_warps: v
                                .get("no_warps")
                                .and_then(JsonValue::as_bool)
                                .unwrap_or(d.no_warps),
                        }
                    })
                }),
                borders: o.get("borders").and_then(|v| {
                    v.as_object().map(|v| {
                        let d = BordersCfg::default();
                        BordersCfg {
                            enabled: v.get("enabled").and_then(JsonValue::as_bool).unwrap_or(false),
                            size: v.get("size").and_then(JsonValue::as_i64).unwrap_or(d.size as i64) as i32,
                            active: v
                                .get("active")
                                .and_then(JsonValue::as_str)
                                .map(str::to_string)
                                .unwrap_or(d.active),
                            inactive: v
                                .get("inactive")
                                .and_then(JsonValue::as_str)
                                .map(str::to_string)
                                .unwrap_or(d.inactive),
                        }
                    })
                }),
            })
        });
        // Absent `wallpaper_palette` stays `None` (reset default): the
        // bar reads false. Only this toggle lives in the file — the
        // extracted tones are runtime-only and never serialized.
        self.config.wallpaper_palette = panel.get("wallpaper_palette").and_then(|v| v.as_bool());
        if let Some(sl) = panel.get("section_layout").and_then(|v| v.as_str()) {
            self.config.section_layout = sl.to_string();
        }
        if let Some(w) = panel.get("default_section_weight").and_then(|v| v.as_u64()) {
            self.config.default_section_weight = w as u32;
        }
        if let Some(bg) = panel.get("default_bg_color").and_then(|v| v.as_str()) {
            self.config.default_bg_color = Some(bg.to_string());
        }
        if let Some(tc) = panel.get("default_text_color").and_then(|v| v.as_str()) {
            self.config.default_text_color = Some(tc.to_string());
        }
        if let Some(anchor) = panel.get("anchor").and_then(|v| v.as_str()) {
            self.config.anchor = Some(anchor.to_string());
        }
        if let Some(align) = panel.get("align").and_then(|v| v.as_str()) {
            self.config.align = Some(align.to_string());
        }
        self.config.output = panel
            .get("output")
            .and_then(|v| v.as_str())
            .map(str::trim)
            .filter(|output| !output.is_empty() && *output != "auto")
            .map(str::to_string);
        if let Some(items) = json.get("panels").and_then(|v| v.as_array()) {
            let mut layouts: Vec<PanelDraft> =
                items.iter().filter_map(layout_from_json).collect();
            if let Some(first) = layouts.first() {
                if first.output.is_some() {
                    self.config.output = first.output.clone();
                }
                if first.anchor.is_some() {
                    self.config.anchor = first.anchor.clone();
                }
                if first.align.is_some() {
                    self.config.align = first.align.clone();
                }
                self.config.visible_sections = first.sections.clone();
            }
            if !layouts.is_empty() {
                layouts.remove(0);
            }
            self.config.panels = layouts;
        }
        self.config.root_sections_text = self
            .config
            .visible_sections
            .as_ref()
            .map(|names| names.join(", "))
            .unwrap_or_default();
        for panel in &mut self.config.panels {
            panel.sections_text = panel
                .sections
                .as_ref()
                .map(|names| names.join(", "))
                .unwrap_or_default();
        }
        // Absent thickness resets to 32 (the config was reset at the top).
        self.config.thickness = panel.get("thickness").and_then(|v| v.as_u64()).map(|t| t as u32).unwrap_or(32);
        // The floating keys default to the docked bar and to "as the
        // screen corners" (key absent), like piuma's own defaults.
        self.config.gap = panel.get("gap").and_then(|v| v.as_u64()).map(|g| g as u32).unwrap_or(0);
        self.config.floating_radius = panel
            .get("floating_radius")
            .and_then(|v| v.as_u64())
            .map(|r| r as u32);
        // `panel.notifications`: block presence gates piuma's D-Bus server;
        // missing/negative keys resolve to piuma's runtime defaults (server
        // 5000/20/true, popup white on black with a grey border).
        if let Some(block) = panel.get("notifications") {
            if block.is_object() {
                let num = |k: &str| block.get(k).and_then(|v| v.as_u64());
                let sign = |k: &str| block.get(k).and_then(|v| v.as_i64()).map(|v| v as i32);
                let str_ = |k: &str| block.get(k).and_then(|v| v.as_str()).map(str::to_string);
                // Absent or negative numerics mean "use the default".
                let pos = |v: Option<i32>, d: i32| v.filter(|x| *x >= 0).unwrap_or(d);
                let d = NotificationsCfg::default();
                self.config.notifications = Some(NotificationsCfg {
                    default_timeout_ms: num("default_timeout_ms")
                        .unwrap_or(5_000)
                        .min(u64::from(u32::MAX)) as u32,
                    history_size: num("history_size").unwrap_or(20).min(u64::from(u32::MAX)) as u32,
                    replace_existing: block
                        .get("replace_existing")
                        .and_then(|v| v.as_bool())
                        .unwrap_or(true),
                    font_size: num("font_size")
                        .filter(|v| (8..=64).contains(v))
                        .map(|v| v as u32)
                        .unwrap_or(d.font_size),
                    text_color: str_("text_color").unwrap_or(d.text_color),
                    text_color_hover: str_("text_color_hover").unwrap_or(d.text_color_hover),
                    bg_color: str_("bg_color").unwrap_or(d.bg_color),
                    bg_color_hover: str_("bg_color_hover").unwrap_or(d.bg_color_hover),
                    border_color: str_("border_color").unwrap_or(d.border_color),
                    border_color_hover: str_("border_color_hover")
                        .unwrap_or(d.border_color_hover),
                    border_width: pos(sign("border_width"), d.border_width),
                    border_radius: pos(sign("border_radius"), d.border_radius),
                    border_type: str_("border_type")
                        .filter(|t| {
                            matches!(
                                t.as_str(),
                                "full" | "corners" | "underline" | "upperline" | "left" | "right"
                            )
                        })
                        .unwrap_or(d.border_type),
                    padding: pos(sign("padding"), d.padding),
                    popup_position: str_("popup_position")
                        .filter(|p| {
                            matches!(
                                p.as_str(),
                                "auto"
                                    | "top-left"
                                    | "top-center"
                                    | "top-right"
                                    | "bottom-left"
                                    | "bottom-center"
                                    | "bottom-right"
                            )
                        })
                        .unwrap_or(d.popup_position),
                    popup_margin_h: pos(sign("popup_margin_h"), d.popup_margin_h),
                    popup_margin_v: pos(sign("popup_margin_v"), d.popup_margin_v),
                });
            }
        }
        if let Some(obj) = panel.get("sensor_defaults").and_then(|v| v.as_object()) {
            let d = &mut self.config.sensor_defaults;
            for (key, field) in [
                ("text_color", &mut d.text_color),
                ("bg_color", &mut d.bg_color),
                ("text_color_hover", &mut d.text_color_hover),
                ("bg_color_hover", &mut d.bg_color_hover),
                ("border_color", &mut d.border_color),
                ("border_color_hover", &mut d.border_color_hover),
                ("border_type", &mut d.border_type),
            ] {
                if let Some(v) = obj.get(key).and_then(|v| v.as_str()) {
                    *field = Some(v.to_string());
                }
            }
            for (key, field) in [
                ("border_width", &mut d.border_width),
                ("border_width_hover", &mut d.border_width_hover),
                ("border_radius", &mut d.border_radius),
                ("padding", &mut d.padding),
            ] {
                // as_i64: -1 (disabled) must load too, as_u64 would drop it
                if let Some(v) = obj.get(key).and_then(|v| v.as_i64()) {
                    *field = Some(v as i32);
                }
            }
        }
        // Absent block stays at the all-None default (reset at the top).
        if let Some(obj) = panel.get("section_defaults").and_then(|v| v.as_object()) {
            let d = &mut self.config.section_defaults;
            for (key, field) in [
                ("bg_color", &mut d.bg_color),
                ("text_color", &mut d.text_color),
                ("border_color", &mut d.border_color),
                ("border_type", &mut d.border_type),
            ] {
                if let Some(v) = obj.get(key).and_then(|v| v.as_str()) {
                    *field = Some(v.to_string());
                }
            }
            for (key, field) in [
                ("border_width", &mut d.border_width),
                ("border_radius", &mut d.border_radius),
                ("content_padding", &mut d.content_padding),
                ("content_padding_narrow", &mut d.content_padding_narrow),
            ] {
                // as_i64: -1 (disabled) must load too, as_u64 would drop it
                if let Some(v) = obj.get(key).and_then(|v| v.as_i64()) {
                    *field = Some(v as i32);
                }
            }
            // Roadmap M3: absent key stays `None` = false (reset default).
            d.respect_screen_edges = obj
                .get("respect_screen_edges")
                .and_then(|v| v.as_bool());
        }

        if let Some(sections) = panel.get("sections").and_then(|v| v.as_array()) {
            self.config.sections = sections.iter().filter_map(|s| self.load_section(s)).collect();
        }

        Ok(())
    }

    /// Parses one section with an all-absent seed: every key missing from the
    /// file stays missing on save (no default/template injection).
    fn load_section(&self, json: &JsonValue) -> Option<Section> {
        let obj = json.as_object()?;
        let mut section = Section {
            name: None,
            layout: None,
            weight: None,
            bg_color: None,
            text_color: None,
            border_color: None,
            border_width: None,
            border_radius: None,
            border_type: None,
            collapsible: false,
            sensors: Vec::new(),
        };

        section.name = obj.get("name").and_then(|v| v.as_str()).map(|s| s.to_string());
        section.layout = obj.get("layout").and_then(|v| v.as_str()).map(|s| s.to_string());
        section.weight = obj.get("weight").and_then(|v| v.as_u64()).map(|w| w as u32);
        section.bg_color = obj.get("bg_color").and_then(|v| v.as_str()).map(|s| s.to_string());
        section.text_color = obj.get("text_color").and_then(|v| v.as_str()).map(|s| s.to_string());
        section.border_color = obj.get("border_color").and_then(|v| v.as_str()).map(|s| s.to_string());
        // as_i64: -1 (disabled) must load too, as_u64 would drop it
        section.border_width = obj.get("border_width").and_then(|v| v.as_i64()).map(|v| v as i32);
        section.border_radius = obj.get("border_radius").and_then(|v| v.as_i64()).map(|v| v as i32);
        section.border_type = obj.get("border_type").and_then(|v| v.as_str()).map(|s| s.to_string());
        section.collapsible = obj
            .get("collapsible")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        if let Some(sensors) = obj.get("sensors").and_then(|v| v.as_array()) {
            section.sensors = sensors.iter().filter_map(|s| self.load_sensor(s)).collect();
        }

        Some(section)
    }

    /// Parses one sensor with an all-absent seed (the `Sensor::default()`
    /// name "CPU" is only for sensors created in the UI).
    fn load_sensor(&self, json: &JsonValue) -> Option<Sensor> {
        let obj = json.as_object()?;
        let mut sensor = Sensor {
            name: None,
            ..Sensor::default()
        };

        if let Some(name) = obj.get("name").and_then(|v| v.as_str()) {
            sensor.name = Some(name.to_string());
        }
        if let Some(desc) = obj.get("description").and_then(|v| v.as_str()) {
            sensor.description = Some(desc.to_string());
        }
        if let Some(icon) = obj.get("icon").and_then(|v| v.as_str()) {
            sensor.icon = Some(icon.to_string());
        }
        if let Some(source) = obj.get("source").and_then(|v| v.as_object()) {
            if let Some(type_) = source.get("type").and_then(|v| v.as_str()) {
                // Single conversion point: legacy names (ProcCpu, Network…)
                // become canonical here, so the picklist shows the new names
                // and Save writes them to piuma.json; piuma's serde aliases
                // read either spelling identically.
                sensor.source_type = canonical_type(type_).to_string();
            }
            if let Some(iface) = source.get("interface").and_then(|v| v.as_str()) {
                sensor.source_config.interface = Some(iface.to_string());
            }
            if let Some(device) = source.get("device").and_then(|v| v.as_str()) {
                sensor.source_config.device = Some(device.to_string());
            }
            if let Some(count) = source.get("count").and_then(|v| v.as_u64()) {
                sensor.source_config.count = Some(count as u32);
            }
            if let Some(show_titles) = source.get("show_titles").and_then(|v| v.as_bool()) {
                sensor.source_config.show_titles = show_titles;
            }
            if let Some(lines) = source.get("max_lines").and_then(|v| v.as_u64()) {
                sensor.source_config.count = Some(lines as u32);
            }
            if let Some(format) = source.get("format").and_then(|v| v.as_str()) {
                sensor.source_config.format = Some(format.to_string());
            }
            if let Some(command) = source.get("command").and_then(|v| v.as_str()) {
                sensor.source_config.command = Some(command.to_string());
            }
            if let Some(interval) = source.get("interval").and_then(|v| v.as_u64()) {
                sensor.source_config.interval = Some(interval as u32);
                sensor.source_config.interval_text = interval.to_string();
            }
            if let Some(ev) = source.get("env_var").and_then(|v| v.as_str()) {
                sensor.source_config.env_var = Some(ev.to_string());
            }
            // Key must match the real schema: piuma and source_to_json both
            // use "static_text" ("text" was an internal-UI key, never a file key).
            if let Some(st) = source.get("static_text").and_then(|v| v.as_str()) {
                sensor.source_config.static_text = Some(st.to_string());
            }
        }

        for (key, field) in [
            ("text_color", &mut sensor.text_color),
            ("bg_color", &mut sensor.bg_color),
            ("text_color_hover", &mut sensor.text_color_hover),
            ("bg_color_hover", &mut sensor.bg_color_hover),
            ("border_color", &mut sensor.border_color),
            ("border_color_hover", &mut sensor.border_color_hover),
            ("border_type", &mut sensor.border_type),
        ] {
            if let Some(val) = obj.get(key).and_then(|v| v.as_str()) {
                *field = Some(val.to_string());
            }
        }

        for (key, field) in [
            ("border_width", &mut sensor.border_width),
            ("border_width_hover", &mut sensor.border_width_hover),
            ("border_radius", &mut sensor.border_radius),
            ("padding", &mut sensor.padding),
        ] {
            // as_i64: -1 (disabled) must load too, as_u64 would drop it
            if let Some(val) = obj.get(key).and_then(|v| v.as_i64()) {
                *field = Some(val as i32);
            }
        }

        // Action (click behaviour): loaded like every other field, otherwise
        // sensor_to_json omits it and a re-save silently drops it.
        if let Some(val) = obj.get("action").and_then(|v| v.as_str()) {
            sensor.action = Some(val.to_string());
        }
        // Graph toggle: absent = off (the config default).
        sensor.draw_graph = obj.get("draw_graph").and_then(|v| v.as_bool()).unwrap_or(false);
        sensor.effect = obj.get("effect").and_then(|v| v.as_bool()).unwrap_or(false);
        // Absent or unknown = grid+numeric (the bar's fallback); keeping
        // an unknown value would only trip the pre-save check. The allowed
        // list is the schema's own, so a new mode is never half-added.
        // `both` is the legacy spelling: the file is written canonical.
        sensor.value_display = obj
            .get("value_display")
            .or_else(|| obj.get("percent_display"))
            .and_then(|v| v.as_str())
            .filter(|mode| config::VALUE_DISPLAYS.contains(mode))
            .map(|mode| {
                if mode == "both" {
                    "grid+numeric".to_string()
                } else {
                    mode.to_string()
                }
            });
        sensor.scale_max = obj
            .get("scale_max")
            .and_then(|v| v.as_str())
            .filter(|max| !max.trim().is_empty())
            .map(str::to_string);

        // Threshold colour rules: loaded like `action`, otherwise the next
        // save would drop the key. Entries a rule cannot be made of (wrong
        // types, missing fields) are skipped — piuma ignores them too, and
        // the pre-save schema check still rejects a structurally broken file.
        sensor.color_rules = obj.get("color_rules").and_then(|v| v.as_array()).map(|items| {
            items
                .iter()
                .filter_map(|item| {
                    let rule = item.as_object()?;
                    Some(config::ColorRule {
                        min: rule.get("min")?.as_f64()?,
                        color: rule.get("color")?.as_str()?.to_string(),
                    })
                })
                .collect()
        });

        Some(sensor)
    }
}

/// Apply one string style field of `panel.notifications` by JSON key:
/// the single place every style control of the card writes through
/// (unknown keys are ignored).
pub(crate) fn set_notif_style(n: &mut NotificationsCfg, key: &str, value: &str) {
    let slot = match key {
        "text_color" => &mut n.text_color,
        "text_color_hover" => &mut n.text_color_hover,
        "bg_color" => &mut n.bg_color,
        "bg_color_hover" => &mut n.bg_color_hover,
        "border_color" => &mut n.border_color,
        "border_color_hover" => &mut n.border_color_hover,
        "border_type" => &mut n.border_type,
        _ => return,
    };
    *slot = value.to_string();
}

/// Numeric sibling of `set_notif_style`; the font size clamps to the
/// readable range its slider offers, the margins to 0..=500 px.
pub(crate) fn set_notif_number(n: &mut NotificationsCfg, key: &str, value: i32) {
    match key {
        "font_size" => n.font_size = value.clamp(8, 64) as u32,
        "border_width" => n.border_width = value,
        "border_radius" => n.border_radius = value,
        "padding" => n.padding = value,
        "popup_margin_h" => n.popup_margin_h = value.clamp(0, 500),
        "popup_margin_v" => n.popup_margin_v = value.clamp(0, 500),
        _ => {}
    }
}

/// Legacy PascalCase source type → canonical prefixed/lowercase name, so
/// labels and inputs work for old configs too (the stored value itself is
/// never rewritten on save).
/// Maps a legacy type name to the canonical round-9 name; anything else
/// (already canonical) passes through. Applied when loading, so the whole
/// editor — picklist, param inputs, save — only ever sees canonical names.
pub(crate) fn canonical_type(source_type: &str) -> &str {
    match source_type {
        "ProcCpu" => "perc_cpu",
        "NvidiaGpu" => "perc_gpu",
        "ProcMem" => "detail_mem",
        "ProcDisk" => "perc_disk",
        "Audio" => "perc_volume",
        "Network" => "net_state",
        "Uptime" => "uptime",
        "Clock" => "clock",
        "Window" => "window",
        "Workspace" => "workspace",
        "Command" => "command",
        "List" => "list",
        "EnvVar" => "env_var",
        "StaticText" => "static_text",
        other => other,
    }
}

/// Canonical source types for the picklist, grouped by naming convention:
/// Every canonical source type; the combo shows them sorted
/// alphabetically (see [`available_source_types`]).
pub(crate) const SOURCE_TYPES: &[&str] = &[
    // perc_ — percentages
    "perc_cpu", "perc_gpu", "perc_mem", "perc_swap", "perc_disk",
    "perc_battery", "perc_backlight", "perc_volume",
    // used_ — numeric consumption
    "used_mem", "used_swap", "used_disk", "used_battery",
    "used_netdown", "used_netup",
    // total_ — full values
    "total_mem", "total_swap", "total_disk", "total_battery",
    // detail_ — used/total ratios
    "detail_mem", "detail_swap", "detail_disk",
    // temp_ — temperatures
    "temp_cpu", "temp_gpu",
    // no numeric category
    "net_state", "net_info", "power_profile", "bluetooth", "keyboard",
    "uptime", "clock", "calendar", "window", "workspace",
    "workspace_dots", "command", "list", "env_var", "static_text", "volume_meter",
    "media", "tray", "notifications", "taskbar", "layout", "lock",
    "caffeine", "power", "theme", "tweaks", "dashboard", "wifi",
];

/// The sensor-type combo's options (roadmap2 #6): every canonical type
/// in alphabetical order; an unknown type from the edited file joins
/// the list (also sorted) so the selection stays visible.
pub(crate) fn available_source_types(current: &str) -> Vec<String> {
    let mut types: Vec<String> = SOURCE_TYPES.iter().map(|s| s.to_string()).collect();
    if !types.iter().any(|t| t == current) {
        types.push(current.to_string());
    }
    types.sort();
    types
}

/// Friendly label for a canonical source type (shown when it needs no
/// extra configuration).
pub(crate) fn source_label(canonical: &str) -> &'static str {
    match canonical {
        "perc_cpu" => "CPU usage",
        "perc_gpu" => "GPU usage",
        "perc_mem" => "Memory %",
        "perc_swap" => "Swap %",
        "perc_disk" => "Disk %",
        "perc_battery" => "Battery %",
        "perc_backlight" => "Backlight %",
        "perc_volume" => "Volume",
        "used_mem" => "Memory used",
        "used_swap" => "Swap used",
        "used_disk" => "Disk used",
        "used_battery" => "Battery used",
        "used_netdown" => "Net download rate",
        "used_netup" => "Net upload rate",
        "total_mem" => "Memory total",
        "total_swap" => "Swap total",
        "total_disk" => "Disk total",
        "total_battery" => "Battery total",
        "detail_mem" => "Memory used/total",
        "detail_swap" => "Swap used/total",
        "detail_disk" => "Disk used/total",
        "temp_cpu" => "CPU temperature",
        "temp_gpu" => "GPU temperature",
        "net_state" => "Net state",
        "net_info" => "Network info (Wi-Fi/VPN)",
        "power_profile" => "Power profile",
        "bluetooth" => "Bluetooth",
        "keyboard" => "Keyboard layout",
        "uptime" => "Uptime",
        "clock" => "Clock",
        "calendar" => "Calendar",
        "window" => "Focused window",
        "workspace" => "Workspace",
        "workspace_dots" => "Workspace dots",
        "media" => "Media",
        "tray" => "System tray",
        "notifications" => "Desktop notifications",
        "taskbar" => "Window taskbar",
        "layout" => "Window layout",
        "lock" => "Lock screen",
        "caffeine" => "Caffeine (idle inhibit)",
        "power" => "Power menu",
        "theme" => "Theme picker",
        "tweaks" => "Tweaks menu",
        "dashboard" => "Dashboard",
        "wifi" => "Wi-Fi (signal + internet)",
        "command" => "Shell command",
        "list" => "Data list",
        "env_var" => "Environment variable",
        "static_text" => "Text/Icon",
        "volume_meter" => "Volume bar",
        _ => "Sensor",
    }
}

/// Label shown in the source-type picklist for the sources whose JSON
/// keys are not self-explanatory; the key itself stays unchanged.
pub(crate) fn source_type_display(canonical: &str) -> String {
    match canonical_type(canonical) {
        "static_text" => "Text/Icon".to_string(),
        "volume_meter" => "Volume bar".to_string(),
        other => other.to_string(),
    }
}

/// The Source field's own picklist shows canonical keys (like every
/// other source); only the dedicated description/title uses the friendly
/// label. Keep the special `volume_meter` spelling here.
pub(crate) fn source_field_display(canonical: &str) -> String {
    if canonical_type(canonical) == "volume_meter" {
        "volume_meter".to_string()
    } else {
        source_type_display(canonical)
    }
}

/// Reverse of the display labels used by both picklists.
#[cfg(test)]
pub(crate) fn source_type_from_display(label: &str) -> String {
    match label {
        "Text/Icon" => "static_text".to_string(),
        "Volume bar" => "volume_meter".to_string(),
        other => other.to_string(),
    }
}

// ── saved window layouts (piuma-layouts.json) ────────────────────────

/// One saved layout as the Layouts tab shows it: its key (the bar's
/// automatic name), its windows grouped by class, and the total count.
pub struct SavedLayout {
    pub key: String,
    pub classes: Vec<LayoutClass>,
    pub windows: usize,
}

/// One class in a saved layout with its window titles, sorted.
pub struct LayoutClass {
    pub class: String,
    pub titles: Vec<String>,
}

impl SavedLayout {
    /// A compact header such as `kitty ×2 · vivaldi-stable ×1`; the full
    /// titles live in the per-class cards, not on one endless line.
    pub(crate) fn class_summary(&self) -> String {
        self.classes
            .iter()
            .map(|group| format!("{} ×{}", group.class, group.titles.len()))
            .collect::<Vec<_>>()
            .join(" · ")
    }
}

/// `~/.config/piuma/piuma-layouts.json`, next to piuma.json — the one
/// file the bar's layout engine reads (src/layouts.rs).
fn layouts_path() -> PathBuf {
    config_dir().join("piuma-layouts.json")
}

/// Group a layout's windows by class, sorting class names and titles so
/// the Layouts tab stays stable. Entries without a class are ignored.
pub(crate) fn layout_classes(value: &JsonValue) -> Vec<LayoutClass> {
    let Some(wins) = value.as_array() else {
        return Vec::new();
    };
    let mut groups: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for window in wins {
        let Some(class) = window.get("class").and_then(JsonValue::as_str) else {
            continue;
        };
        let title = window.get("title").and_then(JsonValue::as_str).unwrap_or_default();
        groups.entry(class.to_string()).or_default().push(title.to_string());
    }
    groups
        .into_iter()
        .map(|(class, mut titles)| {
            titles.sort();
            LayoutClass { class, titles }
        })
        .collect()
}

/// Every saved layout (key → label + window count) in the file's
/// sorted key order. A missing file is "nothing saved yet"; an
/// unreadable one is an error, so the tab never pretends the layouts
/// are gone.
pub(crate) fn load_layouts() -> Result<Vec<SavedLayout>, String> {
    let map = load_layout_map()?;
    Ok(map
        .into_iter()
        .map(|(key, value)| SavedLayout {
            windows: value.as_array().map_or(0, Vec::len),
            classes: layout_classes(&value),
            key,
        })
        .collect())
}

/// Deletes one layout by its key and rewrites the file (tmp + rename);
/// an emptied map stays on disk, so the system keeps running armed.
pub(crate) fn delete_layout(key: &str) -> Result<(), String> {
    let mut map = load_layout_map()?;
    if map.remove(key).is_some() {
        write_layout_map(&map)?;
    }
    Ok(())
}

/// Deletes every layout by removing the file itself: the bar's rule
/// (absent file = system ignored) turns the layout sensor off until
/// the next save on the bar recreates it.
pub(crate) fn clear_layouts() -> Result<(), String> {
    match std::fs::remove_file(layouts_path()) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(format!("cannot delete {}: {e}", layouts_path().display())),
    }
}

/// The whole piuma-layouts.json as parsed (missing = empty): generic
/// values, so the setup preserves entries it never needs to read.
fn load_layout_map() -> Result<BTreeMap<String, JsonValue>, String> {
    let path = layouts_path();
    let text = match std::fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
        Err(e) => return Err(format!("cannot read {}: {e}", path.display())),
    };
    serde_json::from_str(&text).map_err(|e| format!("{} is unreadable: {e}", path.display()))
}

/// Writes the whole map back atomically (tmp + rename) — the same
/// dance the bar does, so a crash never leaves a half-written file.
fn write_layout_map(map: &BTreeMap<String, JsonValue>) -> Result<(), String> {
    let path = layouts_path();
    let json = serde_json::to_string_pretty(map).map_err(|e| e.to_string())?;
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, &json).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("cannot write {}: {e}", path.display()))
}

/// One `panels[]` entry: only the fields that are actually set.
fn layout_to_json(
    output: &Option<String>,
    anchor: &Option<String>,
    align: &Option<String>,
    sections: &Option<Vec<String>>,
) -> JsonValue {
    let mut map = Map::new();
    for (key, value) in [
        ("output", output),
        ("anchor", anchor),
        ("align", align),
    ] {
        if let Some(value) = value.as_deref().filter(|v| !v.is_empty()) {
            map.insert(key.to_string(), JsonValue::String(value.to_string()));
        }
    }
    if let Some(sections) = sections.as_ref().filter(|list| !list.is_empty()) {
        map.insert(
            "sections".to_string(),
            JsonValue::Array(sections.iter().cloned().map(JsonValue::String).collect()),
        );
    }
    JsonValue::Object(map)
}

fn layout_from_json(value: &JsonValue) -> Option<PanelDraft> {
    let obj = value.as_object()?;
    let text = |key: &str| {
        obj.get(key)
            .and_then(JsonValue::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
    };
    let sections = obj.get("sections").and_then(JsonValue::as_array).map(|items| {
        items
            .iter()
            .filter_map(JsonValue::as_str)
            .map(str::trim)
            .filter(|v| !v.is_empty())
            .map(str::to_string)
            .collect::<Vec<_>>()
    }).filter(|list: &Vec<String>| !list.is_empty());
    Some(PanelDraft {
        output: text("output"),
        anchor: text("anchor"),
        align: text("align"),
        sections_text: sections
            .as_ref()
            .map(|names| names.join(", "))
            .unwrap_or_default(),
        sections,
    })
}

/// Comma-separated section names → the key's list; empty input = absent.
pub(crate) fn parse_sections(raw: &str) -> Option<Vec<String>> {
    let sections: Vec<String> = raw
        .split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .collect();
    (!sections.is_empty()).then_some(sections)
}
