//! The `taskbar` sensor: the open windows of the shared compositor
//! snapshot (Hyprland `clients -j` or Niri IPC) and the dispatches behind
//! the icon clicks. Each entry carries its window's address/id, so a
//! click targets that exact window no matter what has the focus by the
//! time it lands.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::OnceLock;

use crate::icons;
use std::sync::atomic::{AtomicU16, Ordering};

/// Icon edge in px before the first tick computes the real one.
const ICON_SIZE: u16 = 16;

/// The slot's own padding around the icon, kept on the row's main axis
/// only: the hover/active fill covers the whole slot, so this is the
/// margin the fill draws around the icon sideways. The thickness axis
/// stays flush — the icon fills the pill's height there, and a vertical
/// pad would make iced clamp it below `icon_target` (the same rule the
/// pill inset follows in `main`).
pub const SLOT_PAD: u16 = 1;
/// Gap the row puts between two slots — part of one slot's width. With
/// `SLOT_PAD` on both neighbours it is all the visible space between two
/// icons (the artwork keeps its own transparent margin on top of it).
pub const ROW_GAP: u16 = 2;
/// Gap between an icon and its description when `show_titles` is on.
const TITLE_GAP: u16 = 6;
/// Longest window description shown beside a taskbar icon.
const TITLE_MAX_CHARS: usize = 25;

/// One slot's total width in the row: the icon, its padding both sides
/// and the gap after it — the number `main` needs to cap the row to the
/// sensor's room.
pub fn slot_width() -> u32 {
    u32::from(icon_target()) + 2 * u32::from(SLOT_PAD) + u32::from(ROW_GAP)
}

/// The icon edge in px the taskbar renders at right now; main computes
/// it from the sensor row's usable height (`icons::row_icon_target`,
/// like the tray's) and the resolution reads it too — the theme
/// lookup is memoized by size, so both sides must be this number.
static ICON_TARGET: AtomicU16 = AtomicU16::new(ICON_SIZE);

/// The icon edge in px the taskbar renders at right now.
pub fn icon_target() -> u16 {
    ICON_TARGET.load(Ordering::Relaxed)
}

/// Store the icon edge (main computes it from the sensor's usable
/// height); already-resolved slots re-resolve on the next tick.
pub fn set_icon_target(size: u16) {
    ICON_TARGET.store(size, Ordering::Relaxed);
}

/// One open window as the sensor lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WinRow {
    /// Hyprland's address (`0x…`): the dispatches' target.
    pub address: String,
    /// The client's process (`pid` in `clients -j`, 0 when absent): the
    /// video dim matches a playing stream to its window with it.
    pub pid: u32,
    /// WM_CLASS as the app sets it — the icon lookup key.
    pub class: String,
    pub title: String,
    /// Workspace name ("1", "special:…").
    pub workspace: String,
    /// `focusHistoryID == 0`: the window Hyprland reports as focused
    /// right now — highlighted in the row.
    pub focused: bool,
    /// Global pixel position and size (`at`, `size` in `clients -j`):
    /// the layout engine's geometry (roadmap layout-automatici).
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    /// Tiled vs floating — a saved layout never floats a saved-tiled
    /// window (it goes back to the tiler's own split) and places a
    /// floating one at the saved pixels; an already-matching window
    /// is kept as it is.
    pub floating: bool,
    /// `fullscreen` in `clients -j` (0 = none): a fullscreen window
    /// gets no geometry (Hyprland ignores move/resize on it).
    pub fullscreen: bool,
    /// `visible` in `clients -j`: false = on an inactive workspace or
    /// hidden (the layout save keeps only visible windows).
    pub visible: bool,
    /// `pinned` in `clients -j`: the window shows on every workspace.
    pub pinned: bool,
}

/// One taskbar slot: the address the clicks dispatch against, the
/// resolved theme icon (`None` = fall back to the generic executable),
/// the title shown on hover/description, the app id used as fallback and
/// the active flag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaskIcon {
    pub address: String,
    pub icon: Option<PathBuf>,
    pub title: String,
    /// WM_CLASS / Niri app_id: the description fallback when the window
    /// has no title.
    pub class: String,
    pub focused: bool,
}

impl TaskIcon {
    /// The description a titled slot shows: the window title, or the app
    /// id when the title is empty.
    pub fn label(&self) -> &str {
        let title = self.title.trim();
        if title.is_empty() {
            self.class.trim()
        } else {
            title
        }
    }
}

/// Visual parameters for the row: the slot corner radius plus the two
/// fills — the hovered slot wins over the active window's.
pub struct RowStyle {
    /// The sensor's corner radius: the fills follow it.
    pub radius: u16,
    /// Fill behind the slot under the cursor.
    pub hover_bg: Option<iced::Color>,
    /// Fill behind the active window's slot.
    pub active_bg: Option<iced::Color>,
    /// Description text colour (the sensor's resolved text colour).
    pub text_color: iced::Color,
    /// Font the sensor draws with (used to measure and fit titles).
    pub font: iced::Font,
    pub font_size: u32,
    /// Show the window description to the right of each icon.
    pub show_titles: bool,
}

/// The taskbar's slots: one per window of the shared snapshot, in
/// list order, each with its app icon resolved through the memoized
/// theme lookup (the per-tick cost is a map clone; the first lookup
/// may walk the theme once). A failed document yields no slots — the
/// sensor hides, like a tray with no items.
pub fn task_icons(snap: Option<&crate::hypr::Snapshot>) -> Vec<TaskIcon> {
    let Some(rows) = snap.and_then(|s| s.clients.as_ref()) else {
        return Vec::new();
    };
    let target = icon_target();
    rows.iter()
        .map(|row| {
            let icon = app_icon(&row.class)
                .and_then(|name| icons::resolve(icons::icon_theme(), &name, target))
                .or_else(|| {
                    icons::resolve(icons::icon_theme(), "application-x-executable", target)
                });
            TaskIcon {
                address: row.address.clone(),
                icon,
                title: row.title.clone(),
                class: row.class.clone(),
                focused: row.focused,
            }
        })
        .collect()
}

/// `hyprctl clients -j` → rows: mapped windows only (unmapped ones are
/// mid-transition), with the address sanitized down to bare hex — it
/// becomes a dispatch target later. (`hypr::snapshot` fetches the
/// document once for every sensor that needs it.)
pub(crate) fn parse_clients(json: &str) -> Vec<WinRow> {
    let Ok(clients) = serde_json::from_str::<Vec<serde_json::Value>>(json) else {
        return Vec::new();
    };
    clients
        .iter()
        .filter(|c| c.get("mapped").and_then(|m| m.as_bool()).unwrap_or(true))
        .filter_map(|c| {
            let address = sanitize_address(c.get("address")?.as_str()?);
            Some(WinRow {
                address,
                pid: c.get("pid").and_then(|p| p.as_u64()).unwrap_or(0) as u32,
                class: c
                    .get("class")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                title: c
                    .get("title")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                workspace: c
                    .get("workspace")
                    .and_then(|w| w.get("name"))
                    .and_then(|v| v.as_str())
                    .unwrap_or("?")
                    .to_string(),
                // `focusHistoryID` counts back from the focused window:
                // 0 is the active one (absent → not focused).
                focused: c.get("focusHistoryID").and_then(|v| v.as_i64()) == Some(0),
                // Geometry (`at`/`size` are [x, y] / [w, h] pairs),
                // zeroed when absent — a layout never trusts a hole.
                x: at(c, 0),
                y: at(c, 1),
                w: at_size(c, 0),
                h: at_size(c, 1),
                floating: c.get("floating").and_then(|v| v.as_bool()).unwrap_or(false),
                fullscreen: c.get("fullscreen").and_then(|v| v.as_i64()).unwrap_or(0) > 0,
                visible: c.get("visible").and_then(|v| v.as_bool()).unwrap_or(true),
                pinned: c.get("pinned").and_then(|v| v.as_bool()).unwrap_or(false),
            })
        })
        .collect()
}

/// Map Niri's `Windows` onto the shared rows: id becomes the opaque
/// address, app_id the class, workspace_id resolves through the
/// workspace list (falling back to the id), and the size comes from the
/// window layout (global positions are not exposed by Niri).
pub(crate) fn from_niri(
    windows: &[crate::niri::Window],
    workspaces: &[crate::niri::Workspace],
) -> Vec<WinRow> {
    windows
        .iter()
        .map(|window| {
            let workspace = window
                .workspace_id
                .and_then(|id| workspaces.iter().find(|ws| ws.id == id));
            let (w, h) = window
                .layout
                .as_ref()
                .and_then(|layout| layout.window_size)
                .unwrap_or((0, 0));
            WinRow {
                address: window.id.to_string(),
                pid: window.pid.unwrap_or(0).max(0) as u32,
                class: window.app_id.clone().unwrap_or_default(),
                title: window.title.clone().unwrap_or_default(),
                workspace: workspace
                    .map(crate::niri::Workspace::display_name)
                    .or_else(|| window.workspace_id.map(|id| id.to_string()))
                    .unwrap_or_else(|| "?".to_string()),
                focused: window.is_focused,
                x: 0,
                y: 0,
                w,
                h,
                floating: window.is_floating,
                fullscreen: false,
                visible: workspace.is_some_and(|ws| ws.is_active),
                pinned: false,
            }
        })
        .collect()
}

/// `at[i]`: the window's i-th global coordinate, 0 when missing.
fn at(c: &serde_json::Value, i: usize) -> i32 {
    c.get("at")
        .and_then(|v| v.as_array())
        .and_then(|a| a.get(i))
        .and_then(|v| v.as_i64())
        .unwrap_or(0) as i32
}

/// `size[i]`: the window's i-th size in px, 0 when missing.
fn at_size(c: &serde_json::Value, i: usize) -> i32 {
    c.get("size")
        .and_then(|v| v.as_array())
        .and_then(|a| a.get(i))
        .and_then(|v| v.as_i64())
        .unwrap_or(0) as i32
}

/// The window behind a playing stream: the pid is exact; without one the
/// player's reported names must name the window class (mpv reports its
/// name but no process id). Only a visible window counts — a video on
/// another workspace is not on screen — and the focused one wins over its
/// siblings (a browser with several windows).
pub(crate) fn find_player<'a>(
    rows: &'a [WinRow],
    pid: Option<u32>,
    names: &[String],
) -> Option<&'a WinRow> {
    let same_owner = |row: &WinRow| match pid.filter(|pid| *pid != 0) {
        Some(pid) => row.pid == pid,
        None => names
            .iter()
            .any(|name| same_window_class(&row.class, name)),
    };
    rows.iter()
        .filter(|row| row.visible && same_owner(row))
        .min_by_key(|row| u8::from(!row.focused))
}

/// Loose class match: case-insensitive, and the separators players put
/// in their names (`Google Chrome`, `google-chrome`) count as equal.
fn same_window_class(class: &str, name: &str) -> bool {
    fn key(text: &str) -> String {
        text.chars()
            .filter(|c| c.is_ascii_alphanumeric())
            .map(|c| c.to_ascii_lowercase())
            .collect()
    }
    !class.is_empty() && key(class) == key(name)
}

/// Workspace order (numeric names first, in numeric order — "2" before
/// "10" — named/special ones after), then title case-insensitively.
/// (`hypr::snapshot` sorts the shared list with it.) The lowercase is
/// computed once per row — not twice per comparison — and the
/// permutation applies by clone: rows are four small strings.
pub(crate) fn sort_rows(rows: &mut [WinRow]) {
    let keys: Vec<((u8, u64, &str), String)> = rows
        .iter()
        .map(|r| (ws_key(&r.workspace), r.title.to_lowercase()))
        .collect();
    let mut order: Vec<usize> = (0..rows.len()).collect();
    order.sort_by(|&a, &b| {
        keys[a]
            .0
            .cmp(&keys[b].0)
            .then_with(|| keys[a].1.cmp(&keys[b].1))
    });
    let original: Vec<WinRow> = rows.to_vec();
    for (dst, &src) in order.iter().enumerate() {
        rows[dst] = original[src].clone();
    }
}

fn ws_key(ws: &str) -> (u8, u64, &str) {
    match ws.parse::<u64>() {
        Ok(n) => (0, n, ""),
        Err(_) => (1, 0, ws),
    }
}

// ── row actions ─────────────────────────────────────────────────────
//
// Hyprland 0.56 dispatches in Lua form (the classic
// `hyprctl dispatch <name> <arg>` no longer parses); the window-taking
// dispatchers and their names were verified live against this build.

/// The `hyprctl` argument that focuses a window (brings its workspace).
pub fn focus_call(address: &str) -> String {
    format!(
        "hl.dsp.focus{{ window = \"address:{}\" }}",
        sanitize_address(address)
    )
}

/// The argument that requests a graceful close (the app may prompt).
pub fn close_call(address: &str) -> String {
    format!(
        "hl.dsp.window.close({{ window = \"address:{}\" }})",
        sanitize_address(address)
    )
}

/// The argument that silently moves a window to a workspace.
pub fn move_call(address: &str, workspace: &str) -> String {
    let ws: String = workspace
        .chars()
        .filter(|c| !matches!(c, '"' | '\\' | '\n'))
        .collect();
    format!(
        "hl.dsp.window.move({{ workspace = \"{ws}\", window = \"address:{}\", silent = true }})",
        sanitize_address(address)
    )
}

/// The argument that toggles a window between tiled and floating (the
/// wiki's `action` defaults to toggle) — the layout engine's own, not
/// a taskbar click.
pub fn toggle_float_call(address: &str) -> String {
    format!(
        "hl.dsp.window.float({{ window = \"address:{}\" }})",
        sanitize_address(address)
    )
}

/// The argument that toggles a window's pin (Hyprland's "sticky": it
/// stays visible on every workspace). Only a floating window qualifies.
pub fn pin_call(address: &str) -> String {
    format!(
        "hl.dsp.window.pin({{ window = \"address:{}\" }})",
        sanitize_address(address)
    )
}

/// The argument that moves a window to an absolute pixel position
/// (`window.move` picks `movewindowpixel` from its `x`/`y` args).
pub fn move_px_call(address: &str, x: i32, y: i32) -> String {
    format!(
        "hl.dsp.window.move({{ window = \"address:{}\", x = {x}, y = {y} }})",
        sanitize_address(address)
    )
}

/// The argument that sets a window's size in px (`window.resize`
/// takes the target width/height as `x`/`y`).
pub fn resize_call(address: &str, w: i32, h: i32) -> String {
    format!(
        "hl.dsp.window.resize({{ window = \"address:{}\", x = {w}, y = {h} }})",
        sanitize_address(address)
    )
}

/// The argument for a relative resize: the split change a tiled
/// window accepts (absolute pixel sizes are ignored on tiled windows;
/// this is what the manual mainMod+RMB drag dispatches).
pub fn resize_rel_call(address: &str, dx: i32, dy: i32) -> String {
    format!(
        "hl.dsp.window.resize({{ window = \"address:{}\", x = {dx}, y = {dy}, relative = true }})",
        sanitize_address(address)
    )
}

fn is_niri() -> bool {
    crate::compositor::detect() == crate::compositor::Compositor::Niri
}

/// Run a Niri IPC action off the UI thread, like the fire-and-forget
/// hyprctl dispatches below.
fn spawn_niri(job: impl FnOnce() -> bool + Send + 'static) {
    std::thread::spawn(move || {
        if !job() {
            eprintln!("[piuma] niri: action failed");
        }
    });
}

pub fn focus(address: &str) {
    if is_niri() {
        let address = address.to_string();
        spawn_niri(move || crate::niri::focus_window(&address));
        return;
    }
    run(focus_call(address));
}

pub fn close_window(address: &str) {
    if is_niri() {
        let address = address.to_string();
        spawn_niri(move || crate::niri::close_window(&address));
        return;
    }
    run(close_call(address));
}

/// Move a window to a workspace silently: it leaves without dragging
/// the focus along (the bar stays where it is).
pub fn move_to_workspace(address: &str, workspace: u32) {
    if is_niri() {
        let address = address.to_string();
        spawn_niri(move || crate::niri::move_window_to_workspace(&address, workspace));
        return;
    }
    run(move_call(address, &workspace.to_string()));
}

/// Toggle a window between tiled and floating.
pub fn toggle_float(address: &str) {
    if is_niri() {
        let address = address.to_string();
        spawn_niri(move || crate::niri::toggle_floating(&address));
        return;
    }
    run(toggle_float_call(address));
}

/// Toggle the sticky flag. Hyprland pins floating windows only, so a
/// tiled one is floated first; one `--batch` process keeps the two
/// dispatches in order. Unpinning leaves the window floating. Niri has
/// no sticky concept, so this is a no-op there.
pub fn toggle_sticky(address: &str, floating: bool, pinned: bool) {
    if is_niri() {
        return;
    }
    if pinned || floating {
        run(pin_call(address));
    } else {
        run_batch(&[toggle_float_call(address), pin_call(address)]);
    }
}

/// Ordered dispatches in one process (`hyprctl --batch`): the steps of
/// an action must never race each other.
fn run_batch(calls: &[String]) {
    let batch = calls
        .iter()
        .map(|call| format!("dispatch {call}"))
        .collect::<Vec<_>>()
        .join(";");
    let mut command = std::process::Command::new("hyprctl");
    command.args(["--batch", &batch]);
    crate::process::reaping(command);
}

fn run(call: String) {
    let mut command = std::process::Command::new("hyprctl");
    command.args(["dispatch", &call]);
    crate::process::reaping(command);
}

/// Like the clicks' fire-and-forget dispatch, but waits for the
/// compositor to acknowledge it: the layout engine stacks dispatches
/// on one window (float it, size it, place it) and a race would land
/// them out of order.
pub fn dispatch_waited(call: &str) {
    let _ = std::process::Command::new("hyprctl")
        .args(["dispatch", call])
        .status();
}

/// An address as the dispatches take it: `0x` plus hex digits only —
/// whatever reached us, no quote or brace can slip into the Lua call.
fn sanitize_address(address: &str) -> String {
    let hex: String = address
        .strip_prefix("0x")
        .unwrap_or(address)
        .chars()
        .filter(|c| c.is_ascii_hexdigit())
        .collect();
    format!("0x{hex}")
}

// ── app icons ───────────────────────────────────────────────────────

/// class → icon name, via the installed .desktop files: their
/// `StartupWMClass=` first, the file name as the second key (the class
/// usually equals it): indexed once per process (misses memoized too),
/// so the first tick pays the directory walk and every later one just
/// clones a map entry (~tens of KB of RAM).
pub fn app_icon(class: &str) -> Option<String> {
    desktop_index()
        .get(&class.to_lowercase())
        .cloned()
        .flatten()
}

/// The class → icon map, built from the user's then the system's
/// application entries (the user's win on a duplicate class).
fn desktop_index() -> &'static HashMap<String, Option<String>> {
    static INDEX: OnceLock<HashMap<String, Option<String>>> = OnceLock::new();
    INDEX.get_or_init(|| {
        let mut roots: Vec<PathBuf> = Vec::new();
        if let Some(home) = std::env::var_os("XDG_DATA_HOME") {
            roots.push(PathBuf::from(home).join("applications"));
        } else if let Some(home) = std::env::var_os("HOME") {
            roots.push(PathBuf::from(home).join(".local/share/applications"));
        }
        let dirs = std::env::var("XDG_DATA_DIRS")
            .unwrap_or_else(|_| "/usr/local/share:/usr/share".to_string());
        for dir in dirs.split(':').filter(|d| !d.is_empty()) {
            roots.push(PathBuf::from(dir).join("applications"));
        }
        let mut index: HashMap<String, Option<String>> = HashMap::new();
        let mut pending = roots;
        while let Some(dir) = pending.pop() {
            let Ok(entries) = std::fs::read_dir(&dir) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    pending.push(path);
                } else if path
                    .extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("desktop"))
                {
                    let content = std::fs::read_to_string(&path).unwrap_or_default();
                    let (wm_class, icon) = parse_desktop(&content);
                    // Two keys per file: the declared `StartupWMClass`
                    // first (it is what the app reports), then the file
                    // name — most classes equal it (kitty.desktop ↔
                    // class "kitty"), which covers the entries that
                    // declare no WMClass. `or_insert`: a first key (or
                    // the user's duplicate file) is never overridden.
                    if let Some(wm_class) = wm_class {
                        index
                            .entry(wm_class.to_lowercase())
                            .or_insert_with(|| icon.clone());
                    }
                    if let Some(stem) = path.file_stem().map(|s| s.to_string_lossy().to_lowercase())
                    {
                        index.entry(stem).or_insert(icon);
                    }
                }
            }
        }
        index
    })
}

/// The two keys a row needs out of a .desktop file (first occurrence
/// wins; comments and other groups are skipped by the key match).
fn parse_desktop(content: &str) -> (Option<String>, Option<String>) {
    let mut wm_class = None;
    let mut icon = None;
    for line in content.lines() {
        let line = line.trim();
        if let Some(value) = line.strip_prefix("StartupWMClass=") {
            wm_class.get_or_insert_with(|| value.trim().to_string());
        } else if let Some(value) = line.strip_prefix("Icon=") {
            icon.get_or_insert_with(|| value.trim().to_string());
        }
    }
    (
        wm_class.filter(|s| !s.is_empty()),
        icon.filter(|s| !s.is_empty()),
    )
}

// ── view ────────────────────────────────────────────────────────────

/// Uniform slot geometry for titled taskbar slots: the shared `width`,
/// `per_line` slots fitting the available main-axis room, and each
/// visible item's fitted label (char-capped at [`TITLE_MAX_CHARS`], then
/// pixel-fitted to the shared width so fewer characters fit when the
/// sensor has less room).
fn title_layout(
    items: &[&TaskIcon],
    style: &RowStyle,
    available: u32,
) -> (usize, u32, Vec<String>) {
    let icon = u32::from(icon_target());
    let min_w = icon + 2 * u32::from(SLOT_PAD);
    let gap = u32::from(ROW_GAP);
    let labels: Vec<String> = items
        .iter()
        .map(|item| crate::text_util::truncate_chars(item.label(), TITLE_MAX_CHARS))
        .collect();
    let widest = if labels.iter().any(|label| !label.is_empty()) {
        u32::from(TITLE_GAP)
            + u32::from(crate::text_width::widest(
                &style.font,
                style.font_size,
                &labels,
            ))
    } else {
        0
    };
    let desired = min_w + widest;
    let per_line = usize::from(crate::icons::icons_per_line(
        available,
        min_w + gap,
        gap,
    ))
    .max(1)
    .min(items.len().max(1));
    let fit_w = available.saturating_sub((per_line as u32 - 1) * gap) / per_line as u32;
    let width = desired.min(fit_w).max(min_w);
    let budget = width.saturating_sub(min_w + u32::from(TITLE_GAP));
    let labels = if budget > 0 && labels.iter().any(|label| !label.is_empty()) {
        let jobs: Vec<(String, u32)> = labels.into_iter().map(|label| (label, budget)).collect();
        crate::text_width::fit(&style.font, style.font_size, &jobs)
    } else {
        vec![String::new(); labels.len()]
    };
    (per_line, width, labels)
}

/// One slot per window: left focuses it, middle requests its close,
/// right opens the move-to-workspace menu under the cursor. The address
/// rides the message — never an index a tick could shift under a queued
/// press. The active window's slot keeps the sensor's fill (hover wins
/// over it) and a non-empty title rides a tooltip, styled like the
/// tray's. With `show_titles` every slot has the same fixed width and
/// shows its description beside the icon; `available` is the sensor's
/// usable main-axis room (screen width for a horizontal bar, thickness
/// for a vertical one).
pub fn row<'a>(
    items: &'a [TaskIcon],
    hover: Option<&str>,
    style: &RowStyle,
    available: u32,
) -> iced::Element<'a, crate::Message> {
    use iced::widget::{Column, MouseArea, Row, container, text};
    let radius = f32::from(style.radius);
    let mut col = Column::new().spacing(f32::from(ROW_GAP));
    // Windows without an icon never rendered a slot: they are filtered
    // before chunking so the lines count real slots only.
    let visible: Vec<_> = items
        .iter()
        .filter_map(|item| item.icon.as_deref().map(|path| (item, path)))
        .collect();
    if visible.is_empty() {
        return col.into();
    }
    let (per_line, title_width, labels) = if style.show_titles {
        let refs: Vec<&TaskIcon> = visible.iter().map(|(item, _)| *item).collect();
        let (per_line, width, labels) = title_layout(&refs, style, available);
        (per_line as u16, width, labels)
    } else {
        (
            crate::icons::icons_per_line(available, slot_width(), u32::from(ROW_GAP)),
            0,
            Vec::new(),
        )
    };
    for (line, chunk) in visible.chunks(usize::from(per_line.max(1))).enumerate() {
        let mut row = Row::new().spacing(f32::from(ROW_GAP));
        for (index, &(item, path)) in chunk.iter().enumerate() {
            let address = item.address.clone();
            // Hover wins over active: the slot under the cursor is the one
            // being acted on.
            let fill = if hover == Some(address.as_str()) {
                style.hover_bg
            } else if item.focused {
                style.active_bg
            } else {
                None
            };
            let label = labels
                .get(line * usize::from(per_line.max(1)) + index)
                .map(String::as_str)
                .unwrap_or("");
            let content: iced::Element<'a, crate::Message> = if style.show_titles {
                let mut content = Row::new()
                    .spacing(f32::from(TITLE_GAP))
                    .align_y(iced::Alignment::Center);
                content = content.push(icons::widget(path, f32::from(icon_target())));
                if !label.is_empty() {
                    content = content.push(crate::text_util::bar_text(
                        text(label.to_string())
                            .color(style.text_color)
                            .size(style.font_size)
                            .font(style.font),
                        style.font,
                        style.font_size,
                        crate::bar_line_height(style.font_size),
                    ));
                }
                content.into()
            } else {
                icons::widget(path, f32::from(icon_target()))
            };
            let mut slot = container(content)
                .padding(iced::Padding::new(0.0).horizontal(f32::from(SLOT_PAD)))
                .align_y(iced::Alignment::Center)
                .style(move |_theme| iced::widget::container::Style {
                    background: fill.map(iced::Background::Color),
                    border: iced::Border {
                        radius: radius.into(),
                        ..Default::default()
                    },
                    ..Default::default()
                });
            if style.show_titles {
                slot = slot.width(iced::Length::Fixed(title_width as f32));
            }
            let interactive = MouseArea::new(slot)
                .on_press(crate::Message::TaskbarLeft(address.clone()))
                .on_middle_press(crate::Message::TaskbarMiddle(address.clone()))
                .on_right_press(crate::Message::TaskbarRight(address.clone()))
                // Enter fills the slot and opens the title tooltip (empty
                // title → no window); the leave clears only its own
                // address — a stale exit must not drop the next icon's
                // hover or tooltip (see `TaskbarIconLeave`).
                .on_enter(crate::Message::TaskbarIconEnter {
                    address: address.clone(),
                    title: item.label().to_string(),
                })
                .on_exit(crate::Message::TaskbarIconLeave { address })
                .interaction(iced::mouse::Interaction::Pointer);
            row = row.push(interactive);
        }
        col = col.push(row);
    }
    col.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    const CLIENTS: &str = r#"[
        {"address": "0xAB12", "class": "kitty", "title": "shell", "mapped": true,
         "focusHistoryID": 0, "workspace": {"id": 1, "name": "1"},
         "at": [100, 50], "size": [640, 1024], "floating": true, "visible": true},
        {"address": "0xCD34", "class": "vivaldi-stable", "title": "Browser", "mapped": true,
         "focusHistoryID": 1, "workspace": {"id": 10, "name": "10"},
         "at": [0, 0], "size": [960, 1080], "fullscreen": 1},
        {"address": "0xEF56", "class": "ghost", "title": "mid-air", "mapped": false,
         "workspace": {"id": 1, "name": "1"}}
    ]"#;

    #[test]
    fn parse_clients_maps_windows_and_drops_unmapped() {
        let rows = parse_clients(CLIENTS);
        assert_eq!(rows.len(), 2, "unmapped windows are mid-transition");
        assert_eq!(rows[0].address, "0xAB12");
        assert_eq!(rows[0].class, "kitty");
        assert_eq!(rows[1].workspace, "10");
    }

    /// The geometry comes straight from `at`/`size`; a window without
    /// them parses with a zeroed rect and the default flags.
    #[test]
    fn parse_clients_reads_geometry_and_flags() {
        let rows = parse_clients(CLIENTS);
        assert_eq!((rows[0].x, rows[0].y), (100, 50));
        assert_eq!((rows[0].w, rows[0].h), (640, 1024));
        assert!(rows[0].floating);
        assert!(rows[0].visible);
        assert_eq!((rows[1].w, rows[1].h), (960, 1080));
        assert!(!rows[1].floating, "absent `floating` means tiled");
        assert!(rows[1].visible, "absent `visible` means shown");
    }

    #[test]
    fn parse_clients_survives_garbage() {
        assert!(parse_clients("not json").is_empty());
        assert!(parse_clients("[]").is_empty());
    }

    /// The description falls back to the app id when the title is empty;
    /// titled slots share one width, cap labels at 25 chars and shorten
    /// them further when the available room shrinks.
    #[test]
    fn titled_slots_are_uniform_and_capped() {
        let icon = |title: &str, class: &str, focused: bool| TaskIcon {
            address: "1".into(),
            icon: None,
            title: title.into(),
            class: class.into(),
            focused,
        };
        assert_eq!(icon("shell - vim", "kitty", false).label(), "shell - vim");
        assert_eq!(icon("  ", "kitty", false).label(), "kitty");
        assert_eq!(icon("", "", false).label(), "");

        let long = "x".repeat(80);
        let items = [
            icon(&long, "kitty", false),
            icon("short", "foot", true),
        ];
        let style = RowStyle {
            radius: 4,
            hover_bg: None,
            active_bg: None,
            text_color: iced::Color::BLACK,
            font: iced::Font::DEFAULT,
            font_size: 12,
            show_titles: true,
        };
        let refs: Vec<&TaskIcon> = items.iter().collect();
        let (per_line, width, labels) = title_layout(&refs, &style, 1000);
        assert_eq!(per_line, 2);
        assert!(labels[0].chars().count() <= TITLE_MAX_CHARS, "{:?}", labels[0]);
        assert_eq!(labels[1], "short");
        assert!(width > 0);

        let (per_line_small, width_small, labels_small) = title_layout(&refs, &style, 80);
        assert_eq!(per_line_small, 2);
        assert!(width_small < width, "less room → narrower uniform slot");
        assert!(
            labels_small[0].chars().count() <= labels[0].chars().count(),
            "less room → fewer characters"
        );
    }

    /// Niri windows map onto the shared rows: decimal id as address,
    /// app_id as class, workspace resolved by id (with display fallback),
    /// size from the layout, and the flags the taskbar highlights.
    #[test]
    fn niri_windows_map_onto_rows() {
        let workspaces = crate::niri::parse_workspaces(
            r#"{"Ok":{"Workspaces":[
                {"id":1,"idx":1,"name":null,"output":"HDMI-A-2","is_active":true,"is_focused":true},
                {"id":3,"idx":2,"name":"mail","output":"HDMI-A-2","is_active":false,"is_focused":false}
            ]}}"#,
        )
        .expect("workspaces");
        let windows = crate::niri::parse_windows(
            r#"{"Ok":{"Windows":[
                {"id":2,"title":"shell","app_id":"kitty","pid":313838,"workspace_id":1,
                 "is_focused":true,"is_floating":false,
                 "layout":{"window_size":[1920,1080]}},
                {"id":5,"title":"inbox","app_id":"thunderbird","pid":42,"workspace_id":3,
                 "is_focused":false,"is_floating":true,
                 "layout":{"window_size":[800,600]}}
            ]}}"#,
        )
        .expect("windows");
        let rows = from_niri(&windows, &workspaces);
        assert_eq!(rows[0].address, "2");
        assert_eq!(rows[0].class, "kitty");
        assert_eq!(rows[0].workspace, "1");
        assert!(rows[0].focused);
        assert!(rows[0].visible, "workspace 1 is active");
        assert_eq!((rows[0].w, rows[0].h), (1920, 1080));
        assert_eq!(rows[1].workspace, "mail");
        assert!(rows[1].floating);
        assert!(!rows[1].visible, "workspace 3 is inactive");
    }

    /// Only `focusHistoryID == 0` is the active window; a background
    /// one (1) and a client with no history at all are not.
    #[test]
    fn parse_clients_marks_only_the_focused_window() {
        let rows = parse_clients(CLIENTS);
        assert!(rows[0].focused, "focusHistoryID 0 is the active window");
        assert!(!rows[1].focused, "history > 0 is background");
        let bare = parse_clients(
            r#"[{"address": "0x1", "class": "c", "title": "t", "mapped": true,
                 "workspace": {"id": 1, "name": "1"}}]"#,
        );
        assert!(!bare[0].focused, "an absent history means not focused");
    }

    fn player_row(class: &str, pid: u32, visible: bool, focused: bool) -> WinRow {
        WinRow {
            address: "0x1".into(),
            pid,
            class: class.into(),
            title: String::new(),
            workspace: "1".into(),
            focused,
            x: 10,
            y: 20,
            w: 300,
            h: 200,
            floating: true,
            fullscreen: false,
            visible,
            pinned: false,
        }
    }

    /// The dim finds the player's window by pid first, by class name
    /// without one, prefers the focused sibling, and skips windows that
    /// are not on screen.
    #[test]
    fn find_player_matches_by_pid_or_name_and_prefers_the_focused_window() {
        let rows = vec![
            player_row("google-chrome", 7, true, false),
            player_row("google-chrome", 7, true, true),
            player_row("firefox", 9, false, false),
        ];
        let focused = find_player(&rows, Some(7), &[]).expect("pid match");
        assert!(focused.focused, "the focused sibling wins");
        assert!(find_player(&rows, Some(9), &[]).is_none(), "not visible");
        assert!(
            find_player(&rows, None, &["google chrome".to_string()]).is_some(),
            "name match ignores the separator"
        );
        assert!(find_player(&rows, None, &["mpv".to_string()]).is_none());
        assert!(
            find_player(&rows, Some(0), &["Firefox".to_string()]).is_none(),
            "an invisible window never dims"
        );
    }

    #[test]
    fn sort_rows_orders_by_numeric_workspace_then_title() {
        let mut rows = parse_clients(CLIENTS);
        rows.push(WinRow {
            address: "0x1".into(),
            pid: 0,
            class: "c".into(),
            title: "apple".into(),
            workspace: "2".into(),
            focused: false,
            x: 0,
            y: 0,
            w: 0,
            h: 0,
            floating: false,
            fullscreen: false,
            visible: true,
            pinned: false,
        });
        sort_rows(&mut rows);
        let order: Vec<&str> = rows.iter().map(|r| r.title.as_str()).collect();
        // "2" sorts before "10" (numeric, not lexicographic).
        assert_eq!(order, vec!["shell", "apple", "Browser"]);
    }

    #[test]
    fn dispatch_calls_address_the_row_exactly() {
        assert_eq!(
            focus_call("0xAB12"),
            "hl.dsp.focus{ window = \"address:0xAB12\" }"
        );
        assert_eq!(
            close_call("0xAB12"),
            "hl.dsp.window.close({ window = \"address:0xAB12\" })"
        );
        assert_eq!(
            pin_call("0xAB12"),
            "hl.dsp.window.pin({ window = \"address:0xAB12\" })"
        );
        assert_eq!(
            move_call("0xAB12", "3"),
            "hl.dsp.window.move({ workspace = \"3\", window = \"address:0xAB12\", silent = true })"
        );
        assert_eq!(
            toggle_float_call("0xAB12"),
            "hl.dsp.window.float({ window = \"address:0xAB12\" })"
        );
        assert_eq!(
            move_px_call("0xAB12", 10, 20),
            "hl.dsp.window.move({ window = \"address:0xAB12\", x = 10, y = 20 })"
        );
        assert_eq!(
            resize_call("0xAB12", 800, 600),
            "hl.dsp.window.resize({ window = \"address:0xAB12\", x = 800, y = 600 })"
        );
    }

    #[test]
    fn dispatch_calls_cannot_inject_lua() {
        // Whatever reaches the formatter, the Lua call sees bare hex:
        // no quote, brace or space can slip into the address slot.
        let call = focus_call("0xAB\"} os.execute('x')");
        assert!(
            call.starts_with("hl.dsp.focus{ window = \"address:0x"),
            "{call}"
        );
        assert!(call.ends_with("\" }"), "{call}");
        let residue: String = call
            .trim_start_matches("hl.dsp.focus{ window = \"address:0x")
            .trim_end_matches("\" }")
            .chars()
            .filter(|c| !c.is_ascii_hexdigit())
            .collect();
        assert!(residue.is_empty(), "non-hex residue: {residue}");
        assert!(move_call("0x1", "sp\"ecial").contains("workspace = \"special\""));
    }

    #[test]
    fn parse_desktop_reads_wmclass_and_icon() {
        let (wm_class, icon) = parse_desktop(
            "[Desktop Entry]\nName=Konsole\nIcon=org.kde.konsole\nStartupWMClass=org.kde.konsole\n",
        );
        assert_eq!(wm_class.as_deref(), Some("org.kde.konsole"));
        assert_eq!(icon.as_deref(), Some("org.kde.konsole"));
        // No StartupWMClass: nothing to key the lookup by.
        assert!(parse_desktop("[Desktop Entry]\nIcon=foo\n").0.is_none());
    }
}
