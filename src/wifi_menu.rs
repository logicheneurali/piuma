//! The Wi-Fi menu: a click on the `wifi` sensor lists the visible networks
//! (NetworkManager via `nmcli`), ordered with the connected one first and
//! the strongest signal next. Choosing a saved or open network activates it
//! directly; a protected one opens a masked password field (Enter connects,
//! Esc goes back). Without NetworkManager the menu says so instead of
//! guessing a distro-specific configuration tool.

use std::collections::HashMap;
use std::process::Command as ProcessCommand;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use iced::widget::button::{Status as ButtonStatus, Style as ButtonStyle};
use iced::widget::{button, container, text, Column, MouseArea, Row};
use iced::{Background, Color, Element, Length};

use iced_exwlshell::reexport::{
    Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption,
};
use iced_exwlshell::settings::LayerSize;

use crate::menus::{menu_arrow_h, menu_row_h};
use crate::popup_notifications::scroll_rows;
use crate::text_util::{panel_font, truncate_chars};
use crate::{popup_style, sensors, text_width, Command, Message, Panel};

/// Rows a network list shows at once; the wheel and the arrows move the
/// rest into view.
const MAX_ROWS: usize = 10;

/// Gap between rows: tight, the menu is one block.
const GAP: u32 = 2;

/// The list gives up after this (a connection in flight never times out).
const LINGER: Duration = Duration::from_secs(20);

/// The password prompt gives up after this much idle time: it holds
/// exclusive keyboard focus, so it must never linger forever.
const PASSWORD_LINGER: Duration = Duration::from_secs(120);

/// Generations for async work: a reply older than the current menu (or
/// a newer request) is dropped, so reopening never consumes a stale scan.
static NEXT_GEN: AtomicU64 = AtomicU64::new(1);

fn next_gen() -> u64 {
    NEXT_GEN.fetch_add(1, Ordering::Relaxed)
}

fn center_anchor() -> Anchor {
    Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right
}

/// One visible network, after deduplication across BSSIDs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Network {
    pub(crate) ssid: String,
    /// Display name fitted to the surface's text budget at scan time.
    pub(crate) label: String,
    pub(crate) signal: u8,
    pub(crate) security: String,
    pub(crate) device: String,
    pub(crate) connected: bool,
    /// UUID of a saved NetworkManager profile for this SSID, if any.
    pub(crate) saved: Option<String>,
}

impl Network {
    /// Networks that need no passphrase: open, OWE, or an unknown/blank
    /// security string.
    pub(crate) fn is_open(&self) -> bool {
        let s = self.security.trim().to_ascii_lowercase();
        if s.is_empty() || s == "--" || s == "none" || s.contains("owe") {
            return true;
        }
        !(s.contains("wpa") || s.contains("wep") || s.contains("802.1x") || s.contains("eap"))
    }

    /// 802.1X / EAP networks need a complete enterprise profile; the
    /// simple passphrase flow cannot create one.
    pub(crate) fn is_enterprise(&self) -> bool {
        let s = self.security.to_ascii_lowercase();
        s.contains("802.1x") || s.contains("eap")
    }
}

/// The scan's state before it answers.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Scan {
    Loading,
    Ready(Vec<Network>),
    Failed(String),
}

/// The open Wi-Fi menu: its surface state, scan result and password flow.
pub(crate) struct WifiMenu {
    pub(crate) id: iced::window::Id,
    opened: Instant,
    last_input: Instant,
    scan_gen: u64,
    connect_gen: u64,
    scan: Scan,
    /// Protected network whose password is being typed, if any.
    password_for: Option<Network>,
    /// The masked field's contents (never logged, dropped on close).
    password: String,
    /// SSID a connection attempt is running for right now.
    connecting: Option<String>,
    /// Last failure shown in the active view.
    error: Option<String>,
    offset: u32,
    visible: usize,
    width: u32,
    height: u32,
    keyboard: KeyboardInteractivity,
}

/// Badge on the right of a network row: signal plus its status.
pub(crate) fn badge(network: &Network) -> String {
    let state = if network.connected {
        "connected"
    } else if network.saved.is_some() {
        "saved"
    } else if network.is_enterprise() {
        "enterprise"
    } else if network.is_open() {
        "open"
    } else {
        "secured"
    };
    format!("{}% {state}", network.signal)
}

/// Open the menu, or close it when the sensor is clicked again.
pub(crate) fn open(panel: &mut Panel) -> Command<Message> {
    if panel.wifi_menu.is_some() {
        return close(panel);
    }
    let st = popup_style(&panel.config, panel.palette.as_ref());
    let padding = st.padding.max(10);
    let width = (st.font_size * 26).clamp(260, 420);
    let height = 2 * padding + menu_row_h(st.font_size);
    let gen = next_gen();
    let (id, open) = Message::layershell_open(NewLayerShellSettings {
        size: LayerSize::px(width, height),
        layer: Layer::Overlay,
        anchor: center_anchor(),
        exclusive_zone: Some(-1),
        margin: None,
        keyboard_interactivity: KeyboardInteractivity::None,
        output_option: OutputOption::Active,
        events_transparent: false,
        namespace: Some("piuma-wifi".to_string()),
        blur_option: crate::glass_blur(&panel.config),
    });
    let now = Instant::now();
    panel.wifi_menu = Some(WifiMenu {
        id,
        opened: now,
        last_input: now,
        scan_gen: gen,
        connect_gen: 0,
        scan: Scan::Loading,
        password_for: None,
        password: String::new(),
        connecting: None,
        error: None,
        offset: 0,
        visible: 1,
        width,
        height,
        keyboard: KeyboardInteractivity::None,
    });
    let scan = Command::perform(smol::unblock(scan_wifi), move |result| {
        Message::WifiMenuScanned(gen, result)
    });
    Command::batch([open, scan])
}

pub(crate) fn close(panel: &mut Panel) -> Command<Message> {
    panel
        .wifi_menu
        .take()
        .map(|menu| iced::window::close(menu.id))
        .unwrap_or_else(Command::none)
}

pub(crate) fn is_window(panel: &Panel, window: iced::window::Id) -> bool {
    panel
        .wifi_menu
        .as_ref()
        .is_some_and(|menu| menu.id == window)
}

/// Whether leaving the popup surface should dismiss it: never while
/// typing a password or waiting for a connection result.
pub(crate) fn close_on_leave(panel: &Panel) -> bool {
    panel
        .wifi_menu
        .as_ref()
        .is_none_or(|menu| menu.password_for.is_none() && menu.connecting.is_none())
}

/// Close the list once its linger elapsed (a connection in flight stays
/// open until answered) and the password prompt after a long idle pause.
pub(crate) fn sync(panel: &mut Panel) -> Command<Message> {
    let expired = panel.wifi_menu.as_ref().is_some_and(|menu| {
        if menu.connecting.is_some() {
            return false;
        }
        if menu.password_for.is_some() {
            menu.last_input.elapsed() >= PASSWORD_LINGER
        } else {
            menu.opened.elapsed() >= LINGER
        }
    });
    if expired {
        close(panel)
    } else {
        Command::none()
    }
}

/// Whether the menu opened long enough ago that a bar click can close it
/// (the opening click also lands on the bar).
pub(crate) fn settled(panel: &Panel) -> bool {
    panel
        .wifi_menu
        .as_ref()
        .is_some_and(|menu| menu.opened.elapsed() > Duration::from_millis(400))
}

/// The surface size and keyboard mode the state asks for: resizes the
/// centred surface and switches keyboard exclusivity when entering or
/// leaving the password view.
pub(crate) fn sync_surface(panel: &mut Panel) -> Command<Message> {
    let st = popup_style(&panel.config, panel.palette.as_ref());
    let padding = st.padding.max(10);
    let row_h = menu_row_h(st.font_size);
    let arrow_h = menu_arrow_h(st.font_size);
    let Some(menu) = panel.wifi_menu.as_ref() else {
        return Command::none();
    };
    let keyboard = if menu.password_for.is_some() {
        KeyboardInteractivity::Exclusive
    } else {
        KeyboardInteractivity::None
    };
    let height = if menu.password_for.is_some() {
        2 * padding + 2 * row_h + (row_h + 12) + 2 * GAP
    } else {
        let status = menu.connecting.is_some() || menu.error.is_some();
        let mut children = 0u32;
        let mut fixed = 0u32;
        if status {
            children += 1;
            fixed += row_h;
        }
        match &menu.scan {
            Scan::Ready(networks) if !networks.is_empty() => {
                let visible = menu.visible as u32;
                if networks.len() > menu.visible {
                    children += 2;
                    fixed += 2 * arrow_h;
                }
                children += visible;
                fixed += visible * row_h;
            }
            _ => {
                children += 1;
                fixed += row_h;
            }
        }
        2 * padding + fixed + children.saturating_sub(1) * GAP
    };
    let width = menu.width;
    let id = menu.id;
    let old_height = menu.height;
    let old_keyboard = menu.keyboard;
    if height == old_height && keyboard == old_keyboard {
        return Command::none();
    }
    if let Some(menu) = panel.wifi_menu.as_mut() {
        menu.height = height;
        menu.keyboard = keyboard;
    }
    let mut cmds: Vec<Command<Message>> = Vec::new();
    if height != old_height {
        cmds.push(Command::done(Message::LayoutChange {
            id,
            anchor: center_anchor(),
            size: LayerSize::px(width, height),
        }));
    }
    if keyboard != old_keyboard {
        cmds.push(Command::done(Message::KeyboardInteractivityChange {
            id,
            keyboard_interactivity: keyboard,
        }));
    }
    match cmds.len() {
        0 => Command::none(),
        1 => cmds.pop().unwrap(),
        _ => Command::batch(cmds),
    }
}

/// Apply the scan answer if it still belongs to this menu.
pub(crate) fn scanned(
    panel: &mut Panel,
    gen: u64,
    result: Result<Vec<Network>, String>,
) -> Command<Message> {
    if panel
        .wifi_menu
        .as_ref()
        .is_none_or(|menu| menu.scan_gen != gen)
    {
        return Command::none();
    }
    let font = panel_font(&panel.config);
    let st = popup_style(&panel.config, panel.palette.as_ref());
    let padding = st.padding.max(10);
    let width = panel.wifi_menu.as_ref().map_or(300, |menu| menu.width);
    let mut networks = match result {
        Ok(networks) => networks,
        Err(err) => {
            if let Some(menu) = panel.wifi_menu.as_mut() {
                menu.scan = Scan::Failed(err);
            }
            return sync_surface(panel);
        }
    };
    fit_network_labels(&font, st.font_size, width, padding, &mut networks);
    let visible = networks.len().clamp(1, MAX_ROWS);
    if let Some(menu) = panel.wifi_menu.as_mut() {
        menu.scan = Scan::Ready(networks);
        menu.visible = visible;
        menu.offset = 0;
    }
    sync_surface(panel)
}

/// A row was clicked: activate a saved/open network directly, ask for a
/// password on a protected one, or explain why enterprise needs a profile.
pub(crate) fn choose(panel: &mut Panel, ssid: &str) -> Command<Message> {
    let Some(menu) = panel.wifi_menu.as_ref() else {
        return Command::none();
    };
    if menu.connecting.is_some() || menu.password_for.is_some() {
        return Command::none();
    }
    let network = match &menu.scan {
        Scan::Ready(networks) => networks.iter().find(|n| n.ssid == ssid).cloned(),
        _ => None,
    };
    let Some(network) = network else {
        return Command::none();
    };
    if network.saved.is_some() || network.is_open() {
        return start_connect(panel, network, None);
    }
    if network.is_enterprise() {
        if let Some(menu) = panel.wifi_menu.as_mut() {
            menu.error = Some("Enterprise network: configure a saved profile".to_string());
        }
        return sync_surface(panel);
    }
    if let Some(menu) = panel.wifi_menu.as_mut() {
        menu.error = None;
        menu.password_for = Some(network);
        menu.password.clear();
        menu.last_input = Instant::now();
    }
    sync_surface(panel)
}

/// Enter in the password field: connect to the selected protected network.
pub(crate) fn submit_password(panel: &mut Panel) -> Command<Message> {
    let (network, password) = {
        let Some(menu) = panel.wifi_menu.as_ref() else {
            return Command::none();
        };
        if menu.connecting.is_some() || menu.password.is_empty() {
            return Command::none();
        }
        let Some(network) = menu.password_for.clone() else {
            return Command::none();
        };
        (network, menu.password.clone())
    };
    start_connect(panel, network, Some(password))
}

fn start_connect(
    panel: &mut Panel,
    network: Network,
    password: Option<String>,
) -> Command<Message> {
    let args = match connect_args(&network, password.as_deref()) {
        Ok(args) => args,
        Err(err) => {
            if let Some(menu) = panel.wifi_menu.as_mut() {
                menu.error = Some(err);
            }
            return sync_surface(panel);
        }
    };
    let gen = next_gen();
    if let Some(menu) = panel.wifi_menu.as_mut() {
        if menu.connecting.is_some() {
            return Command::none();
        }
        menu.connect_gen = gen;
        menu.connecting = Some(network.ssid.clone());
        menu.error = None;
    }
    let surface = sync_surface(panel);
    let connect = Command::perform(smol::unblock(move || run_connect(args)), move |result| {
        Message::WifiConnectDone(gen, result)
    });
    Command::batch([surface, connect])
}

/// The background connection attempt answered.
pub(crate) fn connected(
    panel: &mut Panel,
    gen: u64,
    result: Result<(), String>,
) -> Command<Message> {
    let Some(menu) = panel.wifi_menu.as_ref() else {
        return Command::none();
    };
    if menu.connect_gen != gen {
        return Command::none();
    }
    let failed = result.is_err();
    if let Some(menu) = panel.wifi_menu.as_mut() {
        menu.connecting = None;
        if let Err(err) = result {
            menu.error = Some(err);
        }
    }
    if !failed {
        sensors::invalidate_wifi();
        return close(panel);
    }
    sync_surface(panel)
}

/// One key while the popup owns the keyboard: type the password, Enter
/// connects, Backspace deletes, Esc goes back (or closes the list).
pub(crate) fn type_key(
    panel: &mut Panel,
    key: &iced::keyboard::Key,
    text: Option<&str>,
) -> Command<Message> {
    use iced::keyboard::key::Named;
    let Some(menu) = panel.wifi_menu.as_ref() else {
        return Command::none();
    };
    if matches!(key, iced::keyboard::Key::Named(Named::Escape)) {
        if menu.password_for.is_none() {
            return close(panel);
        }
        if menu.connecting.is_some() {
            return Command::none();
        }
        if let Some(menu) = panel.wifi_menu.as_mut() {
            menu.password_for = None;
            menu.password.clear();
            menu.error = None;
            menu.opened = Instant::now();
        }
        return sync_surface(panel);
    }
    if menu.password_for.is_none() || menu.connecting.is_some() {
        return Command::none();
    }
    match key {
        iced::keyboard::Key::Named(Named::Enter) => {
            if menu.password.is_empty() {
                Command::none()
            } else {
                Command::done(Message::WifiMenuSubmit)
            }
        }
        iced::keyboard::Key::Named(Named::Backspace) => {
            if let Some(menu) = panel.wifi_menu.as_mut() {
                menu.password.pop();
                menu.last_input = Instant::now();
            }
            Command::none()
        }
        _ => {
            if let Some(text) = text {
                let typed: String = text.chars().filter(|c| !c.is_control()).collect();
                if !typed.is_empty() {
                    if let Some(menu) = panel.wifi_menu.as_mut() {
                        menu.password.push_str(&typed);
                        menu.last_input = Instant::now();
                    }
                }
            }
            Command::none()
        }
    }
}

/// Wheel over the list: whole rows, clamped to the remaining networks.
pub(crate) fn scrolled(panel: &mut Panel, delta_y: f32) -> Command<Message> {
    let font_size = popup_style(&panel.config, panel.palette.as_ref()).font_size;
    if let Some(menu) = panel.wifi_menu.as_mut() {
        if let Scan::Ready(networks) = &menu.scan {
            let row_h = menu_row_h(font_size).max(1) as f32;
            let rows = (-delta_y / row_h).round() as i32;
            menu.offset = scroll_rows(menu.offset, rows, networks.len(), menu.visible);
        }
    }
    Command::none()
}

/// One row up or down through the arrow bands.
pub(crate) fn arrow(panel: &mut Panel, up: bool) -> Command<Message> {
    if let Some(menu) = panel.wifi_menu.as_mut() {
        if let Scan::Ready(networks) = &menu.scan {
            menu.offset = scroll_rows(
                menu.offset,
                if up { -1 } else { 1 },
                networks.len(),
                menu.visible,
            );
        }
    }
    Command::none()
}

/// Fit every SSID to the row's text budget after reserving the widest
/// badge, so a long network name ends with an ellipsis instead of
/// pushing the badge past the card.
fn fit_network_labels(
    font: &iced::Font,
    font_size: u32,
    width: u32,
    padding: u32,
    networks: &mut [Network],
) {
    if networks.is_empty() {
        return;
    }
    let badges: Vec<String> = networks.iter().map(badge).collect();
    let badge_w = u32::from(text_width::widest(font, font_size, &badges));
    let budget = width.saturating_sub(4 * padding + 8 + badge_w).max(40);
    let jobs: Vec<(String, u32)> = networks
        .iter()
        .map(|network| (network.ssid.clone(), budget))
        .collect();
    for (network, label) in networks
        .iter_mut()
        .zip(text_width::fit(font, font_size, &jobs))
    {
        network.label = label;
    }
}

/// nmcli's terse mode escapes `:`, `\` and `;` with a backslash; split a
/// line on unescaped `:` and unescape each field.
fn split_terse(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut current = String::new();
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(next) = chars.next() {
                    current.push(next);
                }
            }
            ':' => fields.push(std::mem::take(&mut current)),
            _ => current.push(c),
        }
    }
    fields.push(current);
    fields
}

/// Parse `nmcli -t -f IN-USE,SSID,SIGNAL,SECURITY,DEVICE device wifi list`:
/// skip hidden networks, fold duplicate BSSIDs into the best signal and
/// the connected flag, and order connected first, then signal, then name.
fn parse_wifi_list(text: &str) -> Vec<Network> {
    let mut by_ssid: HashMap<String, Network> = HashMap::new();
    for line in text.lines() {
        let fields = split_terse(line);
        let Some(ssid) = fields.get(1) else { continue };
        if ssid.is_empty() {
            continue;
        }
        let connected = fields.first().is_some_and(|v| v.trim() == "*");
        let signal = fields
            .get(2)
            .and_then(|v| v.trim().parse::<u8>().ok())
            .unwrap_or(0)
            .min(100);
        let security = fields
            .get(3)
            .map(|v| v.trim().to_string())
            .unwrap_or_default();
        let device = fields.get(4).cloned().unwrap_or_default();
        match by_ssid.get_mut(ssid) {
            Some(network) => {
                network.connected |= connected;
                if signal > network.signal {
                    network.signal = signal;
                    if !device.is_empty() {
                        network.device = device;
                    }
                }
                if network.security.is_empty() && !security.is_empty() {
                    network.security = security;
                }
            }
            None => {
                by_ssid.insert(
                    ssid.clone(),
                    Network {
                        ssid: ssid.clone(),
                        label: String::new(),
                        signal,
                        security,
                        device,
                        connected,
                        saved: None,
                    },
                );
            }
        }
    }
    let mut networks: Vec<Network> = by_ssid.into_values().collect();
    networks.sort_by(|a, b| {
        b.connected
            .cmp(&a.connected)
            .then_with(|| b.signal.cmp(&a.signal))
            .then_with(|| a.ssid.to_lowercase().cmp(&b.ssid.to_lowercase()))
    });
    networks
}

/// Parse `nmcli -t -f UUID,TYPE,NAME connection show` into the UUIDs of
/// Wi-Fi profiles (their SSIDs are queried per profile).
fn parse_wireless_profile_ids(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|line| {
            let fields = split_terse(line);
            (fields.get(1).map(String::as_str) == Some("802-11-wireless"))
                .then(|| fields.first().cloned())
                .flatten()
        })
        .collect()
}

/// Saved Wi-Fi profiles by SSID: NetworkManager stores the real SSID in
/// `802-11-wireless.ssid`, which can differ from the profile's name.
fn saved_wifi_profiles() -> HashMap<String, String> {
    let mut map = HashMap::new();
    let Ok(out) = ProcessCommand::new("nmcli")
        .args(["-t", "-f", "UUID,TYPE,NAME", "connection", "show"])
        .output()
    else {
        return map;
    };
    if !out.status.success() {
        return map;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    for uuid in parse_wireless_profile_ids(&text) {
        let Ok(ssid_out) = ProcessCommand::new("nmcli")
            .args([
                "-t",
                "-g",
                "802-11-wireless.ssid",
                "connection",
                "show",
                "uuid",
                &uuid,
            ])
            .output()
        else {
            continue;
        };
        if !ssid_out.status.success() {
            continue;
        }
        let raw = String::from_utf8_lossy(&ssid_out.stdout);
        let ssid = split_terse(raw.trim_end_matches(['\r', '\n'])).join(":");
        if !ssid.is_empty() {
            map.entry(ssid).or_insert(uuid);
        }
    }
    map
}

/// Scan visible networks: force a rescan, fall back to the cached list
/// when a rescan is refused or cooling down, then attach saved profiles.
fn scan_wifi() -> Result<Vec<Network>, String> {
    let primary = ProcessCommand::new("nmcli")
        .args([
            "-w",
            "15",
            "-t",
            "-f",
            "IN-USE,SSID,SIGNAL,SECURITY,DEVICE",
            "device",
            "wifi",
            "list",
            "--rescan",
            "yes",
        ])
        .output()
        .map_err(|err| {
            eprintln!("[piuma] wifi: nmcli unavailable: {err}");
            "Wi-Fi configuration requires NetworkManager".to_string()
        })?;
    let out = if primary.status.success() {
        primary
    } else {
        // shortcut: a refused rescan still has the cached nmcli list; no
        // retry loop beyond this fallback.
        let fallback = ProcessCommand::new("nmcli")
            .args([
                "-t",
                "-f",
                "IN-USE,SSID,SIGNAL,SECURITY,DEVICE",
                "device",
                "wifi",
                "list",
                "--rescan",
                "no",
            ])
            .output();
        match fallback {
            Ok(out) if out.status.success() => out,
            _ => {
                let detail = String::from_utf8_lossy(&primary.stderr);
                eprintln!("[piuma] wifi: scan failed: {}", detail.trim());
                return Err(scan_error(&detail));
            }
        }
    };
    let mut networks = parse_wifi_list(&String::from_utf8_lossy(&out.stdout));
    if !networks.is_empty() {
        let saved = saved_wifi_profiles();
        for network in &mut networks {
            network.saved = saved.get(&network.ssid).cloned();
        }
    }
    Ok(networks)
}

/// The nmcli arguments for activating `network`: saved profile by UUID,
/// otherwise `device wifi connect` with the passphrase as its own argument
/// (never through a shell).
fn connect_args(network: &Network, password: Option<&str>) -> Result<Vec<String>, String> {
    if let Some(uuid) = &network.saved {
        return Ok(["-w", "25", "connection", "up", "uuid", uuid.as_str()]
            .iter()
            .map(|s| s.to_string())
            .collect());
    }
    if network.is_enterprise() {
        return Err("Enterprise network: configure a saved profile".to_string());
    }
    let mut args: Vec<String> = ["-w", "25", "device", "wifi", "connect", &network.ssid]
        .iter()
        .map(|s| s.to_string())
        .collect();
    if let Some(password) = password {
        args.push("password".to_string());
        args.push(password.to_string());
    }
    if !network.device.is_empty() {
        args.push("ifname".to_string());
        args.push(network.device.clone());
    }
    Ok(args)
}

/// Run the activation command on the caller's worker thread.
fn run_connect(args: Vec<String>) -> Result<(), String> {
    // shortcut: nmcli takes the passphrase in argv (readable by the same
    // user in /proc); move to a D-Bus secret agent if that matters.
    let out = ProcessCommand::new("nmcli")
        .args(&args)
        .output()
        .map_err(|_| "NetworkManager (nmcli) not available".to_string())?;
    if out.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&out.stderr);
    let stdout = String::from_utf8_lossy(&out.stdout);
    let message = nmcli_error(&stderr, &stdout);
    eprintln!("[piuma] wifi: connect failed: {message}");
    Err(message)
}

/// Turn nmcli's failure into a short explanation for the popup; the raw
/// output is localized and often a multi-line hint.
fn nmcli_error(stderr: &str, stdout: &str) -> String {
    let combined = format!("{stderr}\n{stdout}").to_lowercase();
    if combined.contains("secrets were required")
        || combined.contains("password")
        || combined.contains("psk")
        || combined.contains("no secrets")
    {
        return "Authentication failed (check the password)".to_string();
    }
    if combined.contains("no network with ssid") || combined.contains("not found") {
        return "Network not found".to_string();
    }
    if combined.contains("timed out") || combined.contains("timeout") {
        return "Connection timed out".to_string();
    }
    if combined.contains("not authorized")
        || combined.contains("permission")
        || combined.contains("polkit")
        || combined.contains("not allowed")
    {
        return "Not authorized to change Wi-Fi".to_string();
    }
    if combined.contains("wifi is disabled")
        || combined.contains("wi-fi is disabled")
        || combined.contains("wireless is disabled")
        || combined.contains("radio")
    {
        return "Wi-Fi is disabled".to_string();
    }
    if combined.contains("no wi-fi device")
        || combined.contains("no wifi device")
        || combined.contains("unavailable")
        || combined.contains("not available")
    {
        return "Wi-Fi device unavailable".to_string();
    }
    let detail = stderr
        .lines()
        .chain(stdout.lines())
        .map(str::trim)
        .find(|line| !line.is_empty());
    match detail {
        Some(line) => {
            let stripped = line
                .strip_prefix("Error: ")
                .or_else(|| line.strip_prefix("Errore: "))
                .unwrap_or(line);
            truncate_chars(stripped, 48)
        }
        None => "Connection failed".to_string(),
    }
}

fn scan_error(stderr: &str) -> String {
    let low = stderr.to_lowercase();
    if low.contains("not running")
        || low.contains("non è in esecuzione")
        || low.contains("non in esecuzione")
    {
        "NetworkManager is not running".to_string()
    } else if low.contains("no wi-fi device")
        || low.contains("no wifi device")
        || low.contains("no device")
    {
        "No Wi-Fi device found".to_string()
    } else if low.contains("not authorized") || low.contains("permission") || low.contains("polkit")
    {
        "Not authorized to scan Wi-Fi".to_string()
    } else {
        "Wi-Fi scan failed".to_string()
    }
}

fn fit_label(font: &iced::Font, font_size: u32, label: &str, width: u32, padding: u32) -> String {
    let budget = width.saturating_sub(4 * padding).max(40);
    text_width::fit(font, font_size, &[(label.to_string(), budget)])
        .pop()
        .unwrap_or_default()
}

fn centered_row<'a>(
    label: String,
    color: Color,
    font: iced::Font,
    font_size: u32,
    row_h: f32,
    hpad: f32,
) -> Element<'a, Message> {
    container(
        text(label)
            .size(font_size)
            .font(font)
            .color(color)
            .wrapping(iced::widget::text::Wrapping::None),
    )
    .padding([0.0, hpad])
    .width(Length::Fill)
    .height(Length::Fixed(row_h))
    .align_x(iced::Alignment::Center)
    .align_y(iced::Alignment::Center)
    .into()
}

fn scroll_arrow<'a>(
    up: bool,
    visible: bool,
    font: iced::Font,
    font_size: u32,
    text_color: Color,
    arrow_h: f32,
) -> Element<'a, Message> {
    if !visible {
        return container(text(""))
            .width(Length::Fill)
            .height(Length::Fixed(arrow_h))
            .into();
    }
    MouseArea::new(
        container(
            text(if up { "▲" } else { "▼" })
                .size(font_size.saturating_sub(2))
                .color(text_color)
                .font(font),
        )
        .width(Length::Fill)
        .height(Length::Fixed(arrow_h))
        .center_x(Length::Fill)
        .align_y(iced::Alignment::Center),
    )
    .on_press(Message::WifiMenuArrow(up))
    .interaction(iced::mouse::Interaction::Pointer)
    .into()
}

pub(crate) fn view(panel: &Panel) -> Element<'_, Message> {
    let st = popup_style(&panel.config, panel.palette.as_ref());
    let font = panel_font(&panel.config);
    let padding = st.padding.max(10);
    let row_h = menu_row_h(st.font_size);
    let field_h = row_h + 12;
    let arrow_h = menu_arrow_h(st.font_size);
    let error_color = Color::from_rgb(1.0, 0.45, 0.45);
    let dim = Color { a: 0.65, ..st.text };
    let Some(menu) = panel.wifi_menu.as_ref() else {
        return container(text(""))
            .width(Length::Fill)
            .height(Length::Fill)
            .into();
    };
    let mut list = Column::new().spacing(GAP).width(Length::Fill);
    if let Some(network) = menu.password_for.as_ref() {
        let title = fit_label(
            &font,
            st.font_size,
            &format!("Connect to {}", network.ssid),
            menu.width,
            padding,
        );
        list = list.push(centered_row(
            title,
            st.text_hover,
            font,
            st.font_size,
            row_h as f32,
            padding as f32,
        ));
        let field_content: Element<'_, Message> = if menu.password.is_empty() {
            text("Password")
                .size(st.font_size)
                .font(font)
                .color(dim)
                .into()
        } else {
            let dots = "•".repeat(menu.password.chars().count().min(24));
            text(dots)
                .size(st.font_size)
                .font(font)
                .color(st.text)
                .into()
        };
        let field_bg = Color { a: 0.12, ..st.text };
        let field_border = Color {
            a: 0.45,
            ..st.border
        };
        list = list.push(
            container(field_content)
                .padding([0.0, 10.0])
                .width(Length::Fill)
                .height(Length::Fixed(field_h as f32))
                .align_y(iced::Alignment::Center)
                .style(move |_t| container::Style {
                    background: Some(Background::Color(field_bg)),
                    border: iced::Border {
                        color: field_border,
                        width: 1.0,
                        radius: 8.0.into(),
                    },
                    ..container::Style::default()
                }),
        );
        let (status, color) = if menu.connecting.is_some() {
            ("Connecting…".to_string(), st.text)
        } else if let Some(err) = &menu.error {
            (
                fit_label(&font, st.font_size, err, menu.width, padding),
                error_color,
            )
        } else {
            (
                fit_label(
                    &font,
                    st.font_size,
                    "Enter to connect · Esc to cancel",
                    menu.width,
                    padding,
                ),
                dim,
            )
        };
        list = list.push(centered_row(
            status,
            color,
            font,
            st.font_size,
            row_h as f32,
            padding as f32,
        ));
    } else {
        if let Some(ssid) = &menu.connecting {
            let label = fit_label(
                &font,
                st.font_size,
                &format!("Connecting to {ssid}…"),
                menu.width,
                padding,
            );
            list = list.push(centered_row(
                label,
                st.text,
                font,
                st.font_size,
                row_h as f32,
                padding as f32,
            ));
        } else if let Some(err) = &menu.error {
            let label = fit_label(&font, st.font_size, err, menu.width, padding);
            list = list.push(centered_row(
                label,
                error_color,
                font,
                st.font_size,
                row_h as f32,
                padding as f32,
            ));
        }
        match &menu.scan {
            Scan::Loading => {
                let label = fit_label(&font, st.font_size, "Scanning…", menu.width, padding);
                list = list.push(centered_row(
                    label,
                    dim,
                    font,
                    st.font_size,
                    row_h as f32,
                    padding as f32,
                ));
            }
            Scan::Failed(err) => {
                let label = fit_label(&font, st.font_size, err, menu.width, padding);
                list = list.push(centered_row(
                    label,
                    error_color,
                    font,
                    st.font_size,
                    row_h as f32,
                    padding as f32,
                ));
            }
            Scan::Ready(networks) if networks.is_empty() => {
                let label = fit_label(
                    &font,
                    st.font_size,
                    "No networks found",
                    menu.width,
                    padding,
                );
                list = list.push(centered_row(
                    label,
                    dim,
                    font,
                    st.font_size,
                    row_h as f32,
                    padding as f32,
                ));
            }
            Scan::Ready(networks) => {
                let visible = menu.visible.max(1);
                let offset = menu.offset as usize;
                let scrollable = networks.len() > visible;
                if scrollable {
                    list = list.push(scroll_arrow(
                        true,
                        offset > 0,
                        font,
                        st.font_size,
                        st.text,
                        arrow_h as f32,
                    ));
                }
                for network in networks.iter().skip(offset).take(visible) {
                    let content: Element<'_, Message> = Row::new()
                        .push(
                            text(network.label.clone())
                                .size(st.font_size)
                                .font(font)
                                .color(st.text)
                                .wrapping(iced::widget::text::Wrapping::None)
                                .width(Length::Fill),
                        )
                        .push(
                            text(badge(network))
                                .size(st.font_size)
                                .font(font)
                                .color(if network.connected {
                                    st.text_hover
                                } else {
                                    dim
                                })
                                .wrapping(iced::widget::text::Wrapping::None),
                        )
                        .spacing(8)
                        .align_y(iced::Alignment::Center)
                        .into();
                    list = list.push(
                        button(content)
                            .on_press(Message::WifiNetworkClicked(network.ssid.clone()))
                            .height(Length::Fixed(row_h as f32))
                            .padding([0.0, padding as f32])
                            .width(Length::Fill)
                            .style(move |_t, status| ButtonStyle {
                                background: Some(Background::Color(match status {
                                    ButtonStatus::Hovered => st.bg_hover,
                                    ButtonStatus::Pressed => Color {
                                        a: 0.8,
                                        ..st.bg_hover
                                    },
                                    _ => Color::TRANSPARENT,
                                })),
                                text_color: st.text,
                                border: iced::Border {
                                    radius: 8.0.into(),
                                    ..Default::default()
                                },
                                ..ButtonStyle::default()
                            }),
                    );
                }
                if scrollable {
                    list = list.push(scroll_arrow(
                        false,
                        offset + visible < networks.len(),
                        font,
                        st.font_size,
                        st.text,
                        arrow_h as f32,
                    ));
                }
            }
        }
    }
    container(list)
        .padding(padding as f32)
        .width(Length::Fill)
        .height(Length::Fill)
        .style(move |_t| container::Style {
            background: Some(Background::Color(st.bg)),
            border: iced::Border {
                width: st.border_width as f32,
                color: st.border,
                radius: (st.border_radius as f32).into(),
            },
            ..container::Style::default()
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network(ssid: &str, security: &str) -> Network {
        Network {
            ssid: ssid.to_string(),
            label: String::new(),
            signal: 50,
            security: security.to_string(),
            device: "wlan0".to_string(),
            connected: false,
            saved: None,
        }
    }

    #[test]
    fn terse_fields_unescape_separators() {
        let fields = split_terse(r"*:Cafe\:Bar\\x:80:WPA2:wlan0");
        assert_eq!(fields, vec!["*", "Cafe:Bar\\x", "80", "WPA2", "wlan0"]);
        assert_eq!(split_terse("a:b:"), vec!["a", "b", ""]);
    }

    #[test]
    fn scan_folds_duplicates_and_orders_connected_then_signal_then_name() {
        let text = " :Zeta:40:WPA2:wlan0\n\
                    *:Alpha:60:WPA2:wlan0\n\
                    :Beta:80::wlan0\n\
                    :Bad:70:WPA2:wlan0\n\
                    :Alpha:85:WPA2:wlan0\n\
                    :Beta:90:WPA1 WPA2:wlan0\n\
                    ::99:WPA2:wlan0\n";
        let networks = parse_wifi_list(text);
        let names: Vec<&str> = networks.iter().map(|n| n.ssid.as_str()).collect();
        assert_eq!(names, vec!["Alpha", "Beta", "Bad", "Zeta"]);
        assert!(networks[0].connected);
        assert_eq!(networks[0].signal, 85, "the best BSSID wins");
        assert_eq!(networks[1].security, "WPA1 WPA2");
        assert_eq!(networks.len(), 4, "hidden SSIDs are skipped");
    }

    #[test]
    fn security_classifies_open_secured_and_enterprise() {
        assert!(network("Open", "").is_open());
        assert!(network("Dash", "--").is_open());
        assert!(network("Owe", "OWE").is_open());
        assert!(!network("Home", "WPA2").is_open());
        assert!(!network("Old", "WEP").is_open());
        let work = network("Work", "WPA2 802.1X");
        assert!(work.is_enterprise());
        assert!(!work.is_open());
        assert!(!network("Home", "WPA2").is_enterprise());
    }

    #[test]
    fn connect_arguments_use_saved_profile_or_wifi_connect_without_a_shell() {
        let mut saved = network("Home", "WPA2");
        saved.saved = Some("uuid-1".to_string());
        let args = connect_args(&saved, Some("secret")).unwrap();
        assert_eq!(args, vec!["-w", "25", "connection", "up", "uuid", "uuid-1"]);

        let open = network("Cafe", "");
        let args = connect_args(&open, None).unwrap();
        assert_eq!(
            args,
            vec!["-w", "25", "device", "wifi", "connect", "Cafe", "ifname", "wlan0"]
        );

        let protected = network("Home", "WPA2");
        let args = connect_args(&protected, Some("p:ass word")).unwrap();
        assert_eq!(
            args,
            vec![
                "-w",
                "25",
                "device",
                "wifi",
                "connect",
                "Home",
                "password",
                "p:ass word",
                "ifname",
                "wlan0"
            ]
        );

        let enterprise = network("Work", "WPA2 802.1X");
        assert!(connect_args(&enterprise, Some("secret")).is_err());
    }

    #[test]
    fn profile_ids_keep_only_wireless_profiles() {
        let text = "aaaa:802-11-wireless:Home\n\
                    bbbb:802-3-ethernet:Wired\n\
                    cccc:802-11-wireless:Work\n";
        assert_eq!(
            parse_wireless_profile_ids(text),
            vec!["aaaa".to_string(), "cccc".to_string()]
        );
    }

    #[test]
    fn nmcli_errors_map_to_short_messages() {
        assert_eq!(
            nmcli_error(
                "Error: Connection activation failed: (7) Secrets were required, but not provided.\n",
                "",
            ),
            "Authentication failed (check the password)"
        );
        assert_eq!(
            nmcli_error("Error: No network with SSID 'Foo' found.\n", ""),
            "Network not found"
        );
        assert_eq!(
            nmcli_error("Error: Timeout expired.\n", ""),
            "Connection timed out"
        );
        assert_eq!(
            nmcli_error("Error: not authorized to control networking.\n", ""),
            "Not authorized to change Wi-Fi"
        );
        assert_eq!(
            nmcli_error("Errore: qualcosa di strano\n", ""),
            "qualcosa di strano"
        );
    }
}
