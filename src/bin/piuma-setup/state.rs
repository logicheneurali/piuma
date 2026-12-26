//! The application state: the message enum, the tab enum, the config-file
//! helpers and `PiumaSetup` holding the edited config plus load, save and
//! live validation.
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::autostart;
use crate::compositor::Compositor;
use crate::config;
use crate::controls;
use crate::icons;
use crate::modal::Modal;
use crate::model::*;
use crate::themes;
use crate::view_wallpaper::{scan_wallpaper_dirs, wallpaper_dirs};

/// The shipped default config (the same file the bar writes on a first
/// start), compiled into the editor too: its "no file" state and its
/// Reset must show the bar's real default, not the bare built-in model.
pub(crate) const SHIPPED_DEFAULT: &str = include_str!("../../default_config.json");

// Message enum for handling GUI events
#[derive(Debug, Clone)]
pub enum Message {
    FontChanged(String),
    FontSizeChanged(u32),
    /// Bold panel text toggle (roadmap M2).
    BoldChanged(bool),
    /// Icon theme of the panel (roadmap N1); empty = absent.
    IconThemeChanged(String),
    /// Icon size override (`panel.icon_size`): the edge in px.
    IconSizeChanged(u32),
    /// Auto icon size toggle: on = key absent (the row's own fit).
    IconSizeAuto(bool),
    /// Freedesktop autostart toggle (roadmap N2).
    AutostartChanged(bool),
    /// Apply a theme (slug) or restore the user's colours (`None`):
    /// written to `theme.json`, never to `piuma.json`.
    ThemeApplied(Option<String>),
    /// One autostart app switched in its tab: (file name, enable) — the
    /// write lands in the user's override file (roadmap2 #2).
    AutostartAppToggled(String, bool),
    /// GTK theme bridge toggle (roadmap N3).
    AppThemeChanged(bool),
    /// Section title toggle: draw each section's title above its
    /// stacked sensors.
    SectionTitleChanged(bool),
    /// Panel value-change effect: `off`, `underline` or `sheen`.
    ValueEffectChanged(String),
    /// Bar and app-theme variant: `dark` or `light`.
    ThemeModeChanged(String),
    /// Wallpaper enable toggle (roadmap2 #1).
    WallpaperEnabled(bool),
    /// Wallpaper image path, from the scanned list or a hand-typed
    /// custom path (roadmap2 #1); one destination for both sources.
    WallpaperPathChanged(String),
    /// Wallpaper background mode, `"image"` or `"color"`.
    WallpaperModeChanged(String),
    /// Solid background colour (colour mode).
    WallpaperColorChanged(String),
    /// Toggle Hyprland's own default wallpaper/logo in its config.
    HyprWallpaperToggled(bool),
    /// Wallpaper-palette switch (runtime tones from the wallpaper image).
    PaletteFromWallpaper(bool),
    /// Rounded screen corners (roadmap angoli-schermo): enable toggle,
    /// mask colour and corner radius in px.
    CornersEnabled(bool),
    CornersColorChanged(String),
    CornersRadiusChanged(u32),
    /// Tweaks tab: Hyprland dynamic gaps (toggle, minimum, maximum).
    DynamicGapsEnabled(bool),
    GapMinChanged(i32),
    GapMaxChanged(i32),
    /// The floating per-window menu's toggle.
    WindowMenuEnabled(bool),
    /// Its position relative to the window (one of the eight labels).
    WindowMenuPositionChanged(String),
    /// Hide the menu after the idle timeout, and that timeout (seconds).
    WindowMenuHideIdle(bool),
    WindowMenuHideAfter(u32),
    /// The Hyprland shadow tweak's switch and fields.
    ShadowsEnabled(bool),
    ShadowRangeChanged(i32),
    ShadowPowerChanged(i32),
    ShadowSharpChanged(bool),
    ShadowColorChanged(String),
    ShadowInactiveColorChanged(String),
    /// `(axis, value)`: 0 = x, 1 = y.
    ShadowOffsetChanged(usize, i32),
    /// One tenth: the slider counts 1..=100 for 0.1..=10.0.
    ShadowScaleChanged(i32),
    /// The Hyprland border tweak's switch and fields.
    BordersEnabled(bool),
    BorderSizeChanged(i32),
    BorderActiveChanged(String),
    BorderInactiveChanged(String),
    /// The idle screensaver: switch, delay, and the "show now" button.
    ScreensaverEnabled(bool),
    ScreensaverMinutesChanged(u32),
    ScreensaverShow,
    /// The video dim: switch, idle delay, and dim strength (5..=100,
    /// stored as 0.05..=1.0).
    VideoDimEnabled(bool),
    VideoDimMinutesChanged(u32),
    VideoDimStrengthChanged(i32),
    /// The cursor-warps tweak: stop the pointer jumping to the focused
    /// window.
    CursorEnabled(bool),
    CursorNoWarps(bool),
    /// Glass: blur + bar alpha.
    GlassEnabled(bool),
    /// 5..=100, stored as 0.05..=1.0.
    GlassOpacityChanged(i32),
    /// Sidebar category switch (roadmap N4).
    TabSelected(Tab),
    ThicknessChanged(u32),
    GapChanged(u32),
    /// -1 = key absent (the bar falls back to the screen-corner radius).
    FloatingRadiusChanged(i32),
    /// Sensor style defaults: (field name, value) and (field name, number)
    /// for the fields of `panel.sensor_defaults`.
    DefaultsStyleChanged(String, String),
    DefaultsNumberChanged(String, i32),
    /// Section border style of the card at `usize`: (field name, string
    /// value) for `border_color` / `border_type` (bg/text have own messages).
    SectionStyleChanged(usize, String, String),
    /// Section border style number of the card at `usize`: (field name, number)
    /// for `border_width` / `border_radius`.
    SectionNumberChanged(usize, String, i32),
    /// The section collapses to a dot in the bar.
    SectionCollapsibleChanged(usize, bool),
    /// Section style defaults: same keys as the section style fields,
    /// for the fields of `panel.section_defaults`.
    SecDefaultsStyleChanged(String, String),
    SecDefaultsNumberChanged(String, i32),
    /// "Borders respect screen edges" toggle of Section Defaults (M3).
    SecDefaultsRespectEdges(bool),
    SectionLayoutChanged(String),
    DefaultSectionWeightChanged(u32),
    DefaultBgColorChanged(String),
    DefaultTextColorChanged(String),
    AnchorChanged(String),
    AlignChanged(String),
    /// Monitor the bar binds to: a name, or `"auto"` (absent).
    OutputChanged(String),
    /// Section subset of the first panel (comma-separated names).
    RootSectionsChanged(String),
    /// Additional panels: add/remove and per-field edits.
    PanelAdded,
    PanelRemoved(usize),
    PanelOutputChanged(usize, String),
    PanelAnchorChanged(usize, String),
    PanelAlignChanged(usize, String),
    PanelSectionsChanged(usize, String),
    /// `panel.notifications` editor: presence gates piuma's D-Bus server.
    NotificationsEnabled(bool),
    NotificationsTimeoutChanged(u32),
    NotificationsHistoryChanged(u32),
    NotificationsReplaceChanged(bool),
    /// Popup style of the notifications card, by JSON key: colors and
    /// `border_type` (strings), font/border/padding (numbers).
    NotifStyleChanged(String, String),
    NotifNumberChanged(String, i32),
    /// Popup screen position picklist (roadmap M4): one of the 6 corners/
    /// edges or `auto`.
    NotifPositionChanged(String),
    /// Opens the modal creating a section (name optional).
    AddSectionPressed,
    /// Opens the removal confirmation for one section.
    RemoveSectionPressed(usize),
    /// Moves a section one position up/down in the panel order.
    SectionMoveUp(usize),
    SectionMoveDown(usize),
    SectionNameChanged(usize, String),
    SectionLayoutChangedIndex(usize, String),
    SectionWeightChanged(usize, u32),
    SectionBgColorChanged(usize, String),
    SectionTextColorChanged(usize, String),
    /// Opens the modal creating a sensor (type + name) in the section.
    AddSensorPressed(usize),
    /// Opens the source-type picker for a sensor that already exists.
    SensorTypePickerOpened(usize, usize),
    /// Mini-bar / preview click: jumps to that sensor's card.
    SensorSelected(usize, usize),
    /// Offset (content px) the card jump resolved to: scrolls there.
    SensorScrollTarget(f32),
    /// Wallpaper thumbnails decoded off the UI thread: (path, image).
    WallpaperThumbsLoaded(Vec<(String, iced::widget::image::Handle)>),
    /// Opens the removal confirmation for one sensor.
    RemoveSensorPressed(usize, usize),
    /// Clones a sensor right after itself (same section).
    SensorDuplicated(usize, usize),
    /// Clones a whole section (and its sensors) right after itself.
    SectionDuplicated(usize),
    /// Sections-tab filter text.
    SectionFilterChanged(String),
    /// Moves a sensor to the end of another section (or of its own).
    SensorMoveTo(usize, usize, usize),
    /// Moves a sensor one position up/down inside its section.
    SensorMoveUp(usize, usize),
    SensorMoveDown(usize, usize),
    SensorNameChanged(usize, usize, String),
    SensorDescriptionChanged(usize, usize, String),
    /// Icon name of the sensor (roadmap N1); empty = absent.
    SensorIconChanged(usize, usize, String),
    /// Opens the icon browser for one sensor (searchable theme names).
    BrowseIconsPressed(usize, usize),
    /// Icon chosen in the browser: (section, sensor, name); closes it.
    IconPicked(usize, usize, String),
    SensorSourceTypeChanged(usize, usize, String),
    SensorSourceTypeConfigChanged(usize, usize, String, String),
    SensorTextColorChanged(usize, usize, String),
    SensorBgColorChanged(usize, usize, String),
    SensorTextColorHoverChanged(usize, usize, String),
    SensorBgColorHoverChanged(usize, usize, String),
    SensorBorderColorChanged(usize, usize, String),
    SensorBorderColorHoverChanged(usize, usize, String),
    SensorBorderWidthChanged(usize, usize, i32),
    SensorBorderWidthHoverChanged(usize, usize, i32),
    SensorBorderRadiusChanged(usize, usize, i32),
    SensorBorderTypeChanged(usize, usize, String),
    SensorPaddingChanged(usize, usize, i32),
    SensorActionChanged(usize, usize, String),
    /// Graph toggle of one sensor (hover popup trend).
    SensorDrawGraphChanged(usize, usize, bool),
    /// Value-effect opt-in of one sensor.
    SensorEffectChanged(usize, usize, bool),
    /// Percentage display of one sensor: `Numeric`, `Grid` or `Both`.
    SensorValueDisplayChanged(usize, usize, String),
    /// `used_net*` grid reference (`scale_max`), as typed.
    SensorScaleMaxChanged(usize, usize, String),
    /// A pointer event on the modal's dim backdrop: swallowed (the modal
    /// stays open and the editor underneath is never touched).
    ModalBackdrop,
    /// A colour swatch was pressed: opens that field's inline picker, or
    /// closes it when it is already the open one.
    ColorPickerToggled(String),
    /// Opens the threshold colour-rules editor for one sensor (the "…"
    /// right of the Text colour field).
    ColorRulesPressed(usize, usize),
    /// Appends an empty rule row to the open colour-rules editor.
    ColorRuleAdd,
    /// Removes one rule row (its index) of the open colour-rules editor.
    ColorRuleRemove(usize),
    /// `min` typed in one rule row of the open colour-rules editor.
    ColorRuleMinChanged(usize, String),
    /// Colour typed in one rule row of the open colour-rules editor.
    ColorRuleColorChanged(usize, String),
    /// Toggles the collapsible "Sensor Defaults" card.
    ToggleDefaults,
    /// Toggles the collapsible "Section Defaults" card.
    ToggleSecDefaults,
    /// Toggles the collapsible style block of one sensor: (section, sensor).
    ToggleSensorStyle(usize, usize),
    /// Toggles the accordion body of one section.
    ToggleSection(usize),
    /// Toggles the accordion body of one sensor: (section, sensor).
    ToggleSensor(usize, usize),
    /// Deletes one saved window layout (its automatic name): opens
    /// the confirmation modal.
    LayoutDeletePressed(String),
    /// Deletes every saved window layout: opens the confirmation modal.
    LayoutsClearPressed,
    /// Save: asks confirmation when the config was modified, then writes.
    SaveConfig,
    /// Restart the bar with the saved configuration (footer button).
    ReloadPiuma,
    /// Result of the background restart.
    PiumaReloaded(Result<(), String>),
    /// Opens the "save as" modal (write the config under a new name).
    SaveAs,
    /// Opens the modal to pick and load any *.json config of the directory.
    LoadConfig,
    /// Text typed in the active modal (file name / picked file).
    ModalTextChanged(String),
    /// Sensor type picked in the "new sensor" modal.
    ModalTypeChanged(String),
    /// Query typed in the "new sensor" modal's type filter.
    SensorQueryChanged(String),
    /// Confirms the primary action of the active modal.
    ModalConfirm,
    /// Closes the active modal discarding its action.
    ModalCancel,
    /// Enter pressed: confirms the active modal only when that is safe.
    ModalEnter,
    /// The window manager asked to close the editor.
    WindowCloseRequested(iced::window::Id),
    /// "Discard" on the unsaved-changes close dialog: close anyway.
    CloseDiscard,
    /// Revert the last edit (Ctrl+Z).
    Undo,
    /// Reapply the undone edit (Ctrl+Shift+Z / Ctrl+Y).
    Redo,
    /// Footer summary: jump to the first invalid field.
    JumpToFirstError,
    ResetConfig,
    Status(String),
}

/// How many config snapshots the undo history keeps.
const UNDO_DEPTH: usize = 50;
/// Edits closer than this coalesce into one undo step: a burst of
/// keystrokes in one field is a single change to a human.
const UNDO_BURST: Duration = Duration::from_millis(700);


/// Default config file: the one the running piuma reads.
pub(crate) const DEFAULT_FILE: &str = "piuma.json";

/// Directory holding the piuma configs (~/.config/piuma).
pub(crate) fn config_dir() -> PathBuf {
    crate::xdg::config().map(|d| d.join("piuma")).unwrap_or_else(|| PathBuf::from("."))
}

/// Full path of a config file name inside the piuma config directory.
pub(crate) fn file_path(name: &str) -> PathBuf {
    config_dir().join(name)
}

/// Sorted *.json file names of the piuma config directory (load picker).
pub(crate) fn list_config_files() -> Vec<String> {
    let mut files: Vec<String> = match fs::read_dir(config_dir()) {
        Ok(entries) => entries
            .filter_map(|e| e.ok())
            .filter_map(|e| {
                let path = e.path();
                if path.extension().and_then(|x| x.to_str()) == Some("json") {
                    path.file_name().and_then(|n| n.to_str()).map(|n| n.to_string())
                } else {
                    None
                }
            })
            .collect(),
        Err(_) => Vec::new(),
    };
    files.sort();
    files
}

/// Validates a typed config name: plain file name, ".json" appended when missing.
pub(crate) fn sanitize_file_name(raw: &str) -> Result<String, String> {
    let name = raw.trim();
    if name.is_empty() {
        return Err("File name is empty".to_string());
    }
    if name.contains('/') || name.contains('\\') || name.contains("..") {
        return Err("File name must not contain a path".to_string());
    }
    if name.ends_with(".json") { Ok(name.to_string()) } else { Ok(format!("{}.json", name)) }
}

// Application state
/// The setup categories, shown one at a time behind the sidebar tabs
/// (roadmap N4). `Panel` is the startup tab.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tab {
    Panel,
    Notifications,
    SensorDefaults,
    SectionDefaults,
    Sections,
    Icons,
    Wallpaper,
    Themes,
    AutostartApps,
    Layouts,
    Tweaks,
}

impl Tab {
    /// Sidebar order.
    pub(crate) const ALL: [Tab; 11] = [
        Tab::Panel,
        Tab::SectionDefaults,
        Tab::SensorDefaults,
        Tab::Sections,
        Tab::Icons,
        Tab::Wallpaper,
        Tab::Themes,
        Tab::Notifications,
        Tab::AutostartApps,
        Tab::Layouts,
        Tab::Tweaks,
    ];

    /// Glyph leading the sidebar label (a visual cue, not an icon theme
    /// lookup: the rail must render before any theme is configured).
    pub(crate) fn icon(self) -> &'static str {
        match self {
            Tab::Panel => "▤",
            // Same font as the neighbouring glyphs (JetBrainsMono):
            // the old ◍ fell back to Meslo, whose metrics sat the icon
            // off the label's centre line.
            Tab::Notifications => "◉",
            Tab::SensorDefaults => "◈",
            Tab::SectionDefaults => "◫",
            Tab::Sections => "≡",
            Tab::Icons => "▣",
            Tab::Wallpaper => "▩",
            Tab::Themes => "◐",
            Tab::AutostartApps => "▷",
            Tab::Layouts => "⊞",
            Tab::Tweaks => "⚙",
        }
    }

    /// Label shown on the sidebar button.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Tab::Panel => "Panel",
            Tab::Notifications => "Notifications",
            Tab::SensorDefaults => "Sensor Defaults",
            Tab::SectionDefaults => "Section Defaults",
            Tab::Sections => "Sections",
            Tab::Icons => "Icons",
            Tab::Wallpaper => "Wallpaper",
            Tab::Themes => "Themes",
            Tab::AutostartApps => "Autostart apps",
            Tab::Layouts => "Layouts",
            Tab::Tweaks => "Tweaks",
        }
    }
}

pub struct PiumaSetup {
    /// Compositor the bar runs on: Hyprland-only features are disabled
    /// (and shown unavailable) on Niri; their config is kept untouched.
    pub(crate) compositor: Compositor,
    pub(crate) config: PiumaConfig,
    /// Sidebar tab currently shown (roadmap N4): only its card renders.
    pub(crate) active_tab: Tab,
    pub(crate) status_message: Option<String>,
    pub(crate) status_is_error: bool,
    /// Whether the collapsible "Sensor Defaults" card is open.
    pub(crate) defaults_expanded: bool,
    /// Whether the collapsible "Section Defaults" card is open.
    pub(crate) sec_defaults_expanded: bool,
    /// Indices of the sensors whose "Style overrides" block is open.
    pub(crate) sensor_style_open: HashSet<(usize, usize)>,
    /// Sections collapsed in the Sections accordion (absent = open).
    pub(crate) sections_collapsed: HashSet<usize>,
    /// Sensors whose accordion body is expanded (absent = collapsed).
    pub(crate) sensors_open: HashSet<(usize, usize)>,
    /// Config file currently edited (name inside the piuma config directory).
    pub(crate) current_file: String,
    /// Serialized config at the last load/save: differs = unsaved changes.
    pub(crate) snapshot: String,
    /// Modal dialog stacked over the view, when one is open.
    pub(crate) modal: Option<Modal>,
    /// The colour field whose inline picker is open (its config path, or
    /// `rules:<i>` in the colour-rules dialog): one at a time.
    pub(crate) color_picker: Option<String>,
    /// Values piuma would ignore or clamp (`config::validate_config` on
    /// what Save would write): recomputed after every message, so the
    /// red fields, the section frames and the save guard stay live.
    pub(crate) validation: Vec<config::ConfigError>,
    /// Images found under the freedesktop wallpaper folders (roadmap2 #1),
    /// scanned once at startup for the Wallpaper tab's list.
    pub(crate) wallpaper_files: Vec<PathBuf>,
    /// Downscaled thumbnails of those images, keyed by path: decoded (and
    /// disk-cached) off the UI thread the first time the tab opens, then
    /// appended in batches while the grid is already complete.
    pub(crate) wallpaper_thumbs: HashMap<String, iced::widget::image::Handle>,
    /// One decode run per setup session, even if some files fail.
    pub(crate) wallpaper_thumbs_requested: bool,
    /// Whether Hyprland's own default wallpaper/logo is currently off in
    /// its config; `None` when no Hyprland config was found.
    pub(crate) hypr_wallpaper_disabled: Option<bool>,
    /// Autostart `.desktop` files found under the freedesktop dirs
    /// (roadmap2 #2), scanned once at startup for the "Autostart apps"
    /// tab and re-read after every switch — the switches show the spec
    /// state merged with the config's own selection.
    pub(crate) autostart_apps: Vec<autostart::editor::App>,
    /// Saved window layouts (piuma-layouts.json): loaded when the
    /// Layouts tab is selected, refreshed after every delete.
    pub(crate) layouts: Vec<SavedLayout>,
    /// The active theme's slug from `theme.json`, `None` = custom. Kept
    /// out of `piuma.json`: the Themes tab only writes that file.
    pub(crate) active_theme: Option<&'static str>,
    /// Window the window manager asked to close, while the unsaved-
    /// changes dialog is up.
    pub(crate) pending_close: Option<iced::window::Id>,
    /// Why the running bar needs a restart after the last save (`panel
    /// count` or `panel output` changed); cleared once Piuma restarts.
    pub(crate) restart_warning: Option<String>,
    /// Sections-tab filter: empty = every card, otherwise sections and
    /// sensors matching by name/description/source.
    pub(crate) section_filter: String,
    /// A load replaced the whole document: the wrapper must not record
    /// the previous file's state as an undo step.
    pub(crate) document_loaded: bool,
    /// Serialized configs before each edit, and after each undo.
    pub(crate) undo: Vec<String>,
    pub(crate) redo: Vec<String>,
    /// Last recorded edit: a burst of keystrokes inside `UNDO_BURST`
    /// shares the snapshot taken before the burst.
    pub(crate) undo_at: Option<Instant>,
}

impl PiumaSetup {
    /// Builds the initial state, loading the config in use (piuma.json) when
    /// present so the user starts from the real configuration, not from defaults.
    pub(crate) fn new() -> Self {
        let mut state = PiumaSetup {
            compositor: crate::compositor::detect(),
            config: PiumaConfig::default(),
            active_tab: Tab::Panel,
            status_message: None,
            status_is_error: false,
            defaults_expanded: true,
            sec_defaults_expanded: true,
            sensor_style_open: HashSet::new(),
            sections_collapsed: HashSet::new(),
            sensors_open: HashSet::new(),
            current_file: DEFAULT_FILE.to_string(),
            snapshot: String::new(),
            modal: None,
            color_picker: None,
            validation: Vec::new(),
            wallpaper_files: scan_wallpaper_dirs(&wallpaper_dirs()),
            wallpaper_thumbs: HashMap::new(),
            wallpaper_thumbs_requested: false,
            hypr_wallpaper_disabled: crate::hyprland_wallpaper::read_disabled(),
            autostart_apps: Vec::new(),
            layouts: Vec::new(),
            active_theme: themes::active(),
            pending_close: None,
            restart_warning: None,
            section_filter: String::new(),
            document_loaded: false,
            undo: Vec::new(),
            redo: Vec::new(),
            undo_at: None,
        };
        match fs::read_to_string(file_path(&state.current_file)) {
            Ok(content) => match state.load_from_json(&content) {
                Ok(()) => {
                    // Snapshot is only the dirty-check: if this ever failed
                    // (it cannot for a parsed config) the first save would
                    // just ask for confirmation and report any real error.
                    state.snapshot = state.serialize().unwrap_or_default();
                    state.set_status(format!("Loaded {}", state.current_file), false);
                    // Values piuma would ignore (a hand-edited file): named
                    // here and highlighted in red — the save stays blocked
                    // until they are fixed.
                    state.refresh_validation();
                    if !state.validation.is_empty() {
                        let n = state.validation.len();
                        state.set_status(
                            format!(
                                "Loaded {}: {} invalid value{} — highlighted; fix them before saving",
                                state.current_file,
                                n,
                                if n == 1 { "" } else { "s" }
                            ),
                            true,
                        );
                    }
                }
                // Parse errors leave `snapshot` empty, so the first save always
                // asks for confirmation instead of silently overwriting.
                Err(e) => state.set_status(format!("Error parsing {}: {}", state.current_file, e), true),
            },
            Err(_) => {
                // No piuma.json yet: the editor opens on the shipped
                // default (what the bar would write) instead of the
                // bare built-in model.
                let shipped = state.load_from_json(SHIPPED_DEFAULT).is_ok();
                state.snapshot = state.serialize().unwrap_or_default();
                state.set_status(
                    if shipped {
                        "No config file found; showing the shipped default".to_string()
                    } else {
                        "No config file found; starting from defaults".to_string()
                    },
                    false,
                );
            }
        }
        // One scan for the tab, with the loaded selection applied (the
        // config was parsed just above on every path).
        state.autostart_apps = autostart::editor::apps(&state.config.autostart_disabled);
        state
    }

    pub(crate) fn set_status(&mut self, msg: String, is_error: bool) {
        self.status_message = Some(msg);
        self.status_is_error = is_error;
    }

    /// Whether the model, serialized now, differs from the last
    /// load/save: the same check the Save button and the footer use.
    pub(crate) fn is_dirty(&self) -> bool {
        self.serialize()
            .map(|current| current != self.snapshot)
            .unwrap_or(true)
    }

    /// Record the pre-edit snapshot `before` (the wrapper takes it on
    /// every mutating message): pushes one step per burst, drops the redo
    /// branch on a new edit and caps the history.
    pub(crate) fn record_undo(&mut self, before: String) {
        let Ok(after) = self.serialize() else { return };
        if before == after {
            return;
        }
        let now = Instant::now();
        if self.undo_at.is_some_and(|at| now.duration_since(at) < UNDO_BURST) {
            self.undo_at = Some(now);
            self.redo.clear();
            return;
        }
        self.undo.push(before);
        if self.undo.len() > UNDO_DEPTH {
            self.undo.remove(0);
        }
        self.undo_at = Some(now);
        self.redo.clear();
    }

    /// Revert the last edit; returns whether something changed.
    pub(crate) fn undo(&mut self) -> bool {
        let Some(previous) = self.undo.pop() else {
            return false;
        };
        if let Ok(current) = self.serialize() {
            self.redo.push(current);
            if self.redo.len() > UNDO_DEPTH {
                self.redo.remove(0);
            }
        }
        if let Err(err) = self.load_from_json(&previous) {
            self.set_status(format!("Undo failed: {err}"), true);
            return false;
        }
        self.undo_at = None;
        true
    }

    /// Reapply the edit the last undo reverted.
    pub(crate) fn redo(&mut self) -> bool {
        let Some(next) = self.redo.pop() else {
            return false;
        };
        if let Ok(current) = self.serialize() {
            self.undo.push(current);
            if self.undo.len() > UNDO_DEPTH {
                self.undo.remove(0);
            }
        }
        if let Err(err) = self.load_from_json(&next) {
            self.set_status(format!("Redo failed: {err}"), true);
            return false;
        }
        self.undo_at = None;
        true
    }

    /// Back to the shipped default config (the Reset button).
    pub(crate) fn reset_defaults(&mut self) {
        self.config = PiumaConfig::default();
        let _ = self.load_from_json(SHIPPED_DEFAULT);
        self.set_status("Configuration reset to defaults".to_string(), false);
    }

    /// Clone one section (and its sensors) right after itself.
    pub(crate) fn duplicate_section(&mut self, index: usize) -> Option<usize> {
        let mut copy = self.config.sections.get(index)?.clone();
        // A " (copy)" name makes the clone recognizable in the list.
        copy.name = copy.name.map(|name| format!("{name} (copy)"));
        let new_index = index + 1;
        // Everything after the insertion point moves one slot down.
        self.remap_sensor_keys(|s, i| Some((if s >= new_index { s + 1 } else { s }, i)));
        self.sections_collapsed = self
            .sections_collapsed
            .drain()
            .map(|s| if s >= new_index { s + 1 } else { s })
            .collect();
        self.config.sections.insert(new_index, copy);
        self.sections_collapsed.remove(&new_index);
        Some(new_index)
    }

    /// Recomputes the invalid-value list from the config as edited right
    /// now: serialized, parsed with piuma's real schema, walked by the
    /// The config's value validation plus the editor-only icon check: a
    /// text/icon sensor with no text is valid only if its icon resolves
    /// in the same theme and at the same size the bar draws. The bar
    /// itself accepts any non-empty name; this is the human-facing guard.
    fn validation_errors(&self, parsed: &config::Config) -> Vec<config::ConfigError> {
        let mut errors = config::validate_config(parsed);
        let theme = controls::icon_theme_of(&self.config);
        for (i, section) in self.config.sections.iter().enumerate() {
            for (j, sensor) in section.sensors.iter().enumerate() {
                if canonical_type(&sensor.source_type) != "static_text"
                    || !sensor
                        .source_config
                        .static_text
                        .as_deref()
                        .unwrap_or("")
                        .trim()
                        .is_empty()
                {
                    continue;
                }
                let Some(icon) = sensor.icon.as_deref().filter(|name| !name.trim().is_empty()) else {
                    continue; // config::validate_config reports "no text, no icon"
                };
                let size = controls::sensor_icon_size(&self.config, section, sensor);
                if icons::resolve(theme, icon, size).is_none() {
                    errors.push(config::ConfigError {
                        path: format!("panel.sections[{i}].sensors[{j}].icon"),
                        message: format!("{icon:?}: not found in icon theme {theme:?}"),
                    });
                }
            }
        }
        errors
    }

    /// same `config::validate_config` the bar logs at load. A schema-
    /// broken config leaves the list empty — the schema check on save
    /// reports that separately.
    pub(crate) fn refresh_validation(&mut self) {
        self.validation = self
            .serialize()
            .ok()
            .and_then(|json| serde_json::from_str::<config::Config>(&json).ok())
            .map(|cfg| self.validation_errors(&cfg))
            .unwrap_or_default();
    }

    /// Reason why the value at `path` is invalid, if any: the path strings
    /// match `config::validate_config` (`panel.sections[0].bg_color` …).
    pub(crate) fn field_err(&self, path: &str) -> Option<&str> {
        self.validation
            .iter()
            .find(|e| e.path == path)
            .map(|e| e.message.as_str())
    }

    /// Whether the colour picker of `key` is the open one.
    pub(crate) fn color_open(&self, key: &str) -> bool {
        self.color_picker.as_deref() == Some(key)
    }

    /// Number of invalid values inside section `index` (and its sensors):
    /// what frames the section card red in the Sections tab.
    pub(crate) fn section_err_count(&self, index: usize) -> usize {
        let prefix = format!("panel.sections[{index}].");
        self.validation.iter().filter(|e| e.path.starts_with(&prefix)).count()
    }

    /// Human label of a validated path for the refusal modal: section and
    /// sensor names instead of indices ("Section «Stats» › perc_cpu ›
    /// Border: …"), field names mapped to their editor labels.
    pub(crate) fn human_error(&self, error: &config::ConfigError) -> String {
        /// UI label of a field's last path segment.
        fn label(field: &str) -> &str {
            match field {
                "text_color" => "Text colour",
                "text_color_hover" => "Hover text colour",
                "bg_color" => "Background",
                "bg_color_hover" => "Hover background",
                "border_color" => "Border",
                "border_color_hover" => "Hover border",
                "border_width" => "Border width",
                "border_width_hover" => "Hover border width",
                "border_radius" => "Border radius",
                "border_type" => "Border style",
                "padding" => "Side padding",
                "weight" => "Weight",
                "layout" => "Sensors layout",
                "anchor" => "Anchor",
                "align" => "Align",
                "section_layout" => "Section layout",
                "thickness" => "Thickness",
                "font_size" => "Font size",
                "default_bg_color" => "Bar background",
                "default_text_color" => "Bar text",
                "default_section_weight" => "Default section weight",
                "default_timeout_ms" => "Default timeout",
                "history_size" => "History size",
                "popup_margin_h" => "Horizontal margin",
                "popup_margin_v" => "Vertical margin",
                "interval" => "Interval",
                "min" => "Minimum gap",
                "max" => "Maximum gap",
                other => other,
            }
        }
        let rest = error.path.strip_prefix("panel.").unwrap_or(&error.path);
        // Sections carry their names: "panel.sections[i](.sensors[j])?.rest".
        let Some(tail) = rest.strip_prefix("sections[") else {
            let field = rest.rsplit('.').next().unwrap_or(rest);
            let group = rest[..rest.len() - field.len()].trim_end_matches('.');
            let group = match group {
                "" => "Panel",
                "sensor_defaults" => "Sensor defaults",
                "section_defaults" => "Section defaults",
                "notifications" => "Notifications",
                "tweaks" => "Tweaks",
                "tweaks.dynamic_gaps" => "Dynamic gaps",
                other => other,
            };
            return format!("{group} › {}: {}", label(field), error.message);
        };
        let (idx, tail) = tail.split_once(']').unwrap_or((tail, ""));
        let i: usize = idx.parse().unwrap_or(0);
        let section = self.config.sections.get(i);
        let mut head = format!(
            "Section «{}»",
            section
                .and_then(|s| s.name.clone())
                .unwrap_or_else(|| format!("{}", i + 1))
        );
        let field = if let Some(tail) = tail.strip_prefix(".sensors[") {
            let (jdx, tail) = tail.split_once(']').unwrap_or((tail, ""));
            let j: usize = jdx.parse().unwrap_or(0);
            let sensor = section.and_then(|s| s.sensors.get(j));
            head.push_str(&format!(
                " › {}",
                sensor
                    .and_then(|s| s.name.clone().or_else(|| s.description.clone()))
                    .unwrap_or_else(|| format!("sensor {}", j + 1))
            ));
            tail.strip_prefix('.').unwrap_or(tail)
        } else {
            tail.strip_prefix('.').unwrap_or(tail)
        };
        // Threshold colours: "color_rules[k].color" → "Colour rule k+1".
        if let Some(rules) = field.strip_prefix("color_rules[") {
            let (k, _) = rules.split_once(']').unwrap_or((rules, ""));
            let n: usize = k.parse().unwrap_or(0) + 1;
            return format!("{head} › Colour rule {n}: {}", error.message);
        }
        format!("{head} › {}: {}", label(field), error.message)
    }

    /// `current_file`/`snapshot` so the modification check restarts clean.
    pub(crate) fn save_config(&mut self, name: &str) -> Result<(), String> {
        // A removed .desktop must not leave a stale selection behind:
        // prune `autostart_disabled` against a fresh scan before writing
        // (the bar does the same before it launches anything).
        let existing = autostart::existing_files();
        self.config.autostart_disabled =
            autostart::prune_disabled(&existing, &self.config.autostart_disabled);
        self.autostart_apps = autostart::editor::apps(&self.config.autostart_disabled);
        let path = file_path(name);
        let json = self.serialize()?;
        // Validate against piuma's real schema before touching the file: a
        // config piuma would reject (e.g. a static_text sensor without its
        // text) must fail loudly here, not load as broken later.
        let parsed: config::Config = serde_json::from_str(&json)
            .map_err(|e| format!("Save rejected, piuma would refuse this config: {}", e))?;
        // Then the values themselves (same list the bar logs at load): a
        // colour or range piuma would silently ignore must not reach the
        // file — the fields are highlighted and the modal lists them.
        let errors = self.validation_errors(&parsed);
        self.validation = errors.clone();
        if !errors.is_empty() {
            return Err(format!(
                "Save blocked: {} invalid value{} (highlighted in the editor)",
                errors.len(),
                if errors.len() == 1 { "" } else { "s" }
            ));
        }
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|e| format!("Error creating directory: {}", e))?;
        }
        // Atomic save: write to a temp file, then rename over the target so a
        // running piuma never reads a half-written config.
        let tmp_path = path.with_extension("json.tmp");
        fs::write(&tmp_path, &json)
            .and_then(|_| fs::rename(&tmp_path, &path))
            .map_err(|e| format!("Error saving: {}", e))?;
        self.snapshot = json;
        self.current_file = name.to_string();
        Ok(())
    }

    /// Reads and applies the config file `name`, refreshing current_file/snapshot.
    pub(crate) fn load_config(&mut self, name: &str) -> Result<(), String> {
        let content = fs::read_to_string(file_path(name))
            .map_err(|_| format!("No config file found: {}", name))?;
        self.load_from_json(&content)?;
        self.current_file = name.to_string();
        self.snapshot = self.serialize().unwrap_or_default();
        // The newly loaded file carries its own selection: refresh the
        // tab so its switches show it (scanned fresh, like at startup).
        self.autostart_apps = autostart::editor::apps(&self.config.autostart_disabled);
        // The newly loaded file may carry values piuma ignores: refresh
        // the list so they show highlighted right away.
        self.refresh_validation();
        Ok(())
    }

    /// Saves to `name` and reports the outcome in the status bar, returning
    /// it so callers can react (e.g. keep a confirmation modal open on error).
    pub(crate) fn save_reporting(&mut self, name: &str) -> Result<(), String> {
        let previous = self.snapshot.clone();
        let outcome = self.save_config(name);
        match &outcome {
            Ok(()) => {
                // Only a changed panel count or output needs a restart:
                // layer surfaces cannot be created/removed or moved to
                // another output at runtime. Everything else hot-reloads.
                // Once raised, the warning stays until the bar restarts:
                // a later live-only save does not prove the bar restarted.
                if let Some(reason) = restart_reason(&previous, &self.snapshot) {
                    self.restart_warning = Some(reason);
                }
                if let Some(reason) = &self.restart_warning {
                    self.set_status(
                        format!(
                            "Configuration saved — click Restart Piuma to apply the {reason}"
                        ),
                        false,
                    );
                } else {
                    self.set_status(format!("Configuration saved to {:?}", file_path(name)), false);
                }
            }
            Err(e) => {
                self.set_status(e.clone(), true);
                // Invalid values: the list modal names every field to fix,
                // replacing any confirmation dialog still open.
                if !self.validation.is_empty() {
                    let errors = self
                        .validation
                        .iter()
                        .map(|error| self.human_error(error))
                        .collect();
                    self.modal = Some(Modal::InvalidFields { errors });
                }
            }
        }
        outcome
    }

    /// Loads `name` and reports the outcome in the status bar (see save_reporting).
    pub(crate) fn load_reporting(&mut self, name: &str) -> Result<(), String> {
        let outcome = self.load_config(name);
        match &outcome {
            Ok(()) => {
                // A different document: the previous file's edits are
                // not an undo away (the wrapper sees the flag and skips
                // the pre-load snapshot).
                self.document_loaded = true;
                self.undo.clear();
                self.redo.clear();
                self.undo_at = None;
                self.set_status(format!("Loaded {}", name), false);
                // Loaded values piuma would ignore: named here, red in the
                // editor, blocking the save until fixed (see new()).
                if !self.validation.is_empty() {
                    let n = self.validation.len();
                    self.set_status(
                        format!(
                            "Loaded {}: {} invalid value{} — highlighted; fix them before saving",
                            name,
                            n,
                            if n == 1 { "" } else { "s" }
                        ),
                        true,
                    );
                }
            }
            Err(e) => self.set_status(e.clone(), true),
        }
        outcome
    }

    /// Swaps sensors `i` and `i+1` of a section, carrying their
    /// style-block-open flags so an expanded block follows its sensor.
    /// Rewrites both per-sensor open sets (style block + accordion body)
    /// after a structural change: `f` maps every (section, sensor) key to
    /// its new home, or `None` when it disappeared.
    pub(crate) fn remap_sensor_keys(&mut self, f: impl Fn(usize, usize) -> Option<(usize, usize)>) {
        self.sensor_style_open = self.sensor_style_open.drain().filter_map(|(s, i)| f(s, i)).collect();
        self.sensors_open = self.sensors_open.drain().filter_map(|(s, i)| f(s, i)).collect();
    }

    pub(crate) fn swap_sensors(&mut self, section_index: usize, sensor_index: usize) {
        let (a, b) = (sensor_index, sensor_index + 1);
        self.remap_sensor_keys(|s, i| {
            Some((
                s,
                if s == section_index && i == a {
                    b
                } else if s == section_index && i == b {
                    a
                } else {
                    i
                },
            ))
        });
        self.config.sections[section_index].sensors.swap(a, b);
    }

    /// Swaps two sections, remapping the sensors' style flags of both so
    /// the expanded blocks stay attached to their sensors.
    pub(crate) fn swap_sections(&mut self, a: usize, b: usize) {
        self.config.sections.swap(a, b);
        self.remap_sensor_keys(|s, i| Some((if s == a { b } else if s == b { a } else { s }, i)));
    }

}

/// One output per configured panel from a serialized config, normalized
/// (`auto`/empty = pointed/focused output).
fn panel_outputs(json: &str) -> Option<Vec<Option<String>>> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let panel = value.get("panel")?;
    let normalize = |output: Option<&str>| {
        output
            .map(str::trim)
            .filter(|name| !name.is_empty() && *name != "auto")
            .map(str::to_string)
    };
    let root_output = normalize(panel.get("output").and_then(|v| v.as_str()));
    if let Some(entries) = value
        .get("panels")
        .and_then(|v| v.as_array())
        .filter(|entries| !entries.is_empty())
    {
        let mut outputs = Vec::with_capacity(entries.len());
        for (index, entry) in entries.iter().enumerate() {
            let output = normalize(entry.get("output").and_then(|v| v.as_str()));
            outputs.push(if index == 0 {
                output.or_else(|| root_output.clone())
            } else {
                output
            });
        }
        Some(outputs)
    } else {
        Some(vec![root_output])
    }
}

/// Why the running bar needs a restart between two saved configs:
/// only a changed panel count or output cannot be applied to the
/// existing layer surfaces. Everything else (anchor, align, sections,
/// thickness, gap, section layout, ...) hot-reloads.
pub(crate) fn restart_reason(old_json: &str, new_json: &str) -> Option<String> {
    let old = panel_outputs(old_json)?;
    let new = panel_outputs(new_json)?;
    if old.len() != new.len() {
        return Some("panel count change".to_string());
    }
    if old != new {
        return Some("panel output change".to_string());
    }
    None
}
