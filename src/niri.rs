//! Minimal Niri IPC client (`$NIRI_SOCKET`): one JSON request per line,
//! one JSON reply per line. Reads outputs, workspaces and windows for the
//! bar and sends the window/workspace/session actions behind its clicks.

use serde::Deserialize;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

/// How long a socket call may wait: a stuck compositor must not block the
/// bar's tick.
const TIMEOUT: Duration = Duration::from_secs(1);

/// Logical geometry of a mapped output (already logical pixels: Niri
/// applies the scale itself, unlike Hyprland's physical monitor size).
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Logical {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Output {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub logical: Option<Logical>,
}

/// Every output from `Outputs`, sorted by name (the reply is a map).
pub fn outputs() -> Vec<Output> {
    call("\"Outputs\"")
        .map(|reply| parse_outputs(&reply))
        .unwrap_or_default()
}

/// The focused output from `FocusedOutput`, if any.
pub fn focused_output() -> Option<Output> {
    call("\"FocusedOutput\"").and_then(|reply| parse_focused_output(&reply))
}

/// `{"Ok":{"Outputs":{name: Output}}}` → outputs sorted by name; junk or
/// an error reply yields an empty list.
pub fn parse_outputs(json: &str) -> Vec<Output> {
    let Ok(value) = serde_json::from_str::<serde_json::Value>(json) else {
        return Vec::new();
    };
    let Some(map) = value
        .get("Ok")
        .and_then(|ok| ok.get("Outputs"))
        .and_then(|v| v.as_object())
    else {
        return Vec::new();
    };
    let mut outputs: Vec<Output> = map
        .iter()
        .filter_map(|(key, value)| {
            let mut output: Output = serde_json::from_value(value.clone()).ok()?;
            if output.name.is_empty() {
                output.name = key.clone();
            }
            Some(output)
        })
        .collect();
    outputs.sort_by(|a, b| a.name.cmp(&b.name));
    outputs
}

/// `{"Ok":{"FocusedOutput": Output|null}}` → focused output; error
/// replies and junk yield `None`.
pub fn parse_focused_output(json: &str) -> Option<Output> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let focused = value.get("Ok")?.get("FocusedOutput")?;
    if focused.is_null() {
        return None;
    }
    serde_json::from_value(focused.clone()).ok()
}

/// One workspace from `Workspaces`.
#[derive(Debug, Clone, Deserialize, PartialEq, Eq)]
pub struct Workspace {
    pub id: u64,
    pub idx: u8,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub output: Option<String>,
    #[serde(default)]
    pub is_active: bool,
    #[serde(default)]
    pub is_focused: bool,
}

impl Workspace {
    /// What the bar shows for it: the explicit name, or the 1-based index
    /// when the workspace is unnamed (Niri leaves `name` null).
    pub fn display_name(&self) -> String {
        self.name
            .as_deref()
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| self.idx.to_string())
    }
}

/// One open window from `Windows` (only the fields the taskbar/window
/// sensors use; the rest of Niri's payload is ignored).
#[derive(Debug, Clone, Deserialize, PartialEq)]
pub struct Window {
    pub id: u64,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub app_id: Option<String>,
    #[serde(default)]
    pub pid: Option<i32>,
    #[serde(default)]
    pub workspace_id: Option<u64>,
    #[serde(default)]
    pub is_focused: bool,
    #[serde(default)]
    pub is_floating: bool,
    #[serde(default)]
    pub layout: Option<WindowLayout>,
}

/// Size part of a window's layout; geometry positions arrive in
/// workspace-view coordinates, not global pixels, so only the size is
/// mapped (the layout/video-dim features stay Hyprland-only for now).
#[derive(Debug, Clone, Deserialize, PartialEq, Eq, Default)]
pub struct WindowLayout {
    #[serde(default)]
    pub window_size: Option<(i32, i32)>,
}

/// Every workspace from `Workspaces`, sorted by index then output.
pub fn workspaces() -> Option<Vec<Workspace>> {
    call("\"Workspaces\"").and_then(|reply| parse_workspaces(&reply))
}

/// Every window from `Windows`.
pub fn windows() -> Option<Vec<Window>> {
    call("\"Windows\"").and_then(|reply| parse_windows(&reply))
}

/// `{"Ok":{"Workspaces":[...]}}` → workspaces sorted by index then
/// output; an error reply or junk yields `None`.
pub fn parse_workspaces(json: &str) -> Option<Vec<Workspace>> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let list = value.get("Ok")?.get("Workspaces")?;
    let mut workspaces: Vec<Workspace> = serde_json::from_value(list.clone()).ok()?;
    workspaces.sort_by(|a, b| {
        a.idx
            .cmp(&b.idx)
            .then_with(|| a.output.cmp(&b.output))
            .then_with(|| a.name.cmp(&b.name))
            .then_with(|| a.id.cmp(&b.id))
    });
    Some(workspaces)
}

/// `{"Ok":{"Windows":[...]}}` → windows in compositor order; an error
/// reply or junk yields `None`.
pub fn parse_windows(json: &str) -> Option<Vec<Window>> {
    let value: serde_json::Value = serde_json::from_str(json).ok()?;
    let list = value.get("Ok")?.get("Windows")?;
    serde_json::from_value(list.clone()).ok()
}

// ── actions ─────────────────────────────────────────────────────────
//
// Request shapes follow niri-ipc (verified against niri 26.04): requests
// are `{"Action": {<Action>: {...}}}` and a handled action replies
// `{"Ok":"Handled"}`.

fn window_id(address: &str) -> Option<u64> {
    address.trim().parse::<u64>().ok()
}

fn workspace_reference(name: &str) -> serde_json::Value {
    match name.trim().parse::<u8>() {
        Ok(index) => serde_json::json!({ "Index": index }),
        Err(_) => serde_json::json!({ "Name": name }),
    }
}

fn focus_window_action(address: &str) -> Option<serde_json::Value> {
    let id = window_id(address)?;
    Some(serde_json::json!({ "FocusWindow": { "id": id } }))
}

fn close_window_action(address: &str) -> Option<serde_json::Value> {
    let id = window_id(address)?;
    Some(serde_json::json!({ "CloseWindow": { "id": id } }))
}

fn toggle_floating_action(address: &str) -> Option<serde_json::Value> {
    let id = window_id(address)?;
    Some(serde_json::json!({ "ToggleWindowFloating": { "id": id } }))
}

fn move_window_action(address: &str, workspace: u32) -> Option<serde_json::Value> {
    let id = window_id(address)?;
    if workspace == 0 || workspace > u32::from(u8::MAX) {
        return None;
    }
    Some(serde_json::json!({
        "MoveWindowToWorkspace": {
            "window_id": id,
            "reference": { "Index": workspace },
            "focus": false
        }
    }))
}

fn focus_workspace_action(name: &str) -> serde_json::Value {
    serde_json::json!({
        "FocusWorkspace": { "reference": workspace_reference(name) }
    })
}

fn quit_action() -> serde_json::Value {
    serde_json::json!({ "Quit": { "skip_confirmation": true } })
}

fn action(action: serde_json::Value) -> bool {
    let request = serde_json::json!({ "Action": action }).to_string();
    call(&request)
        .and_then(|reply| serde_json::from_str::<serde_json::Value>(&reply).ok())
        .is_some_and(|reply| reply.get("Ok").is_some())
}

pub fn focus_window(address: &str) -> bool {
    focus_window_action(address).is_some_and(action)
}

pub fn close_window(address: &str) -> bool {
    close_window_action(address).is_some_and(action)
}

pub fn toggle_floating(address: &str) -> bool {
    toggle_floating_action(address).is_some_and(action)
}

pub fn move_window_to_workspace(address: &str, workspace: u32) -> bool {
    move_window_action(address, workspace).is_some_and(action)
}

pub fn focus_workspace(name: &str) -> bool {
    action(focus_workspace_action(name))
}

pub fn quit() -> bool {
    action(quit_action())
}

/// One request/reply on `$NIRI_SOCKET`. `None` whenever the socket is
/// absent, unreadable or the reply times out: callers degrade to "no
/// data" like the other compositor queries.
fn call(request: &str) -> Option<String> {
    let path = std::env::var_os("NIRI_SOCKET").filter(|p| !p.is_empty())?;
    let stream = UnixStream::connect(path).ok()?;
    stream.set_read_timeout(Some(TIMEOUT)).ok()?;
    stream.set_write_timeout(Some(TIMEOUT)).ok()?;
    let mut writer = &stream;
    writer.write_all(format!("{request}\n").as_bytes()).ok()?;
    let mut line = String::new();
    BufReader::new(&stream).read_line(&mut line).ok()?;
    Some(line)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The `Outputs` reply is a map keyed by output name; extra fields
    /// (modes, scale, transform…) are ignored, a null `logical` stays
    /// `None`, and outputs come out sorted by name.
    #[test]
    fn outputs_parse_and_sort_by_name() {
        let json = r#"{"Ok":{"Outputs":{
            "eDP-1":{"name":"eDP-1","make":"BOE","logical":{"x":0,"y":0,"width":1920,"height":1200,"scale":1.5,"transform":"Normal"},"max_bpc":null},
            "HDMI-A-1":{"name":"HDMI-A-1","logical":{"x":1920,"y":0,"width":2560,"height":1440,"scale":1.0,"transform":"Normal"}},
            "DP-1":{"name":"DP-1","logical":null}
        }}}"#;
        let outputs = parse_outputs(json);
        let names: Vec<&str> = outputs.iter().map(|o| o.name.as_str()).collect();
        assert_eq!(names, vec!["DP-1", "HDMI-A-1", "eDP-1"]);
        assert_eq!(outputs[0].logical, None, "disabled output");
        assert_eq!(
            outputs[2].logical,
            Some(Logical { x: 0, y: 0, width: 1920, height: 1200 }),
            "logical size stays logical, never divided by scale"
        );
        assert!(parse_outputs("not json").is_empty());
        assert!(parse_outputs(r#"{"Err":"no socket"}"#).is_empty());
        assert!(parse_outputs(r#"{"Ok":"Handled"}"#).is_empty());
        assert!(parse_outputs(r#"{"Ok":{"Outputs":{}}}"#).is_empty());
    }

    /// `FocusedOutput` yields the focused output, `null` for none, and
    /// error replies or junk yield none.
    #[test]
    fn focused_output_parses_null_and_errors() {
        let json = r#"{"Ok":{"FocusedOutput":{"name":"eDP-1","logical":{"x":0,"y":0,"width":1920,"height":1200,"scale":1.5,"transform":"Normal"}}}}"#;
        assert_eq!(
            parse_focused_output(json),
            Some(Output {
                name: "eDP-1".to_string(),
                logical: Some(Logical { x: 0, y: 0, width: 1920, height: 1200 }),
            })
        );
        assert_eq!(parse_focused_output(r#"{"Ok":{"FocusedOutput":null}}"#), None);
        assert_eq!(parse_focused_output(r#"{"Err":"boom"}"#), None);
        assert_eq!(parse_focused_output("not json"), None);
    }

    /// Workspaces parse with an optional name (unnamed ones display the
    /// index), sort by index, and errors yield `None`.
    #[test]
    fn workspaces_parse_and_name_fallbacks() {
        let json = r#"{"Ok":{"Workspaces":[
            {"id":3,"idx":2,"name":null,"output":"HDMI-A-2","is_active":false,"is_focused":false,"active_window_id":null},
            {"id":1,"idx":1,"name":null,"output":"HDMI-A-2","is_active":true,"is_focused":true,"active_window_id":2}
        ]}}"#;
        let workspaces = parse_workspaces(json).expect("workspaces");
        assert_eq!(workspaces.len(), 2);
        assert_eq!(workspaces[0].display_name(), "1");
        assert_eq!(workspaces[1].display_name(), "2");
        assert!(workspaces[0].is_focused);
        assert_eq!(parse_workspaces(r#"{"Err":"boom"}"#), None);
        assert_eq!(parse_workspaces("not json"), None);

        let named = parse_workspaces(
            r#"{"Ok":{"Workspaces":[{"id":7,"idx":1,"name":"mail","output":"eDP-1","is_active":true,"is_focused":false}]}}"#,
        )
        .unwrap();
        assert_eq!(named[0].display_name(), "mail");
    }

    /// Windows parse with optional metadata; a real Niri reply sample
    /// keeps id, app id, pid, workspace, focus/float flags and size.
    #[test]
    fn windows_parse_optional_fields() {
        let json = r#"{"Ok":{"Windows":[
            {"id":2,"title":"shell","app_id":"kitty","pid":313838,"workspace_id":1,
             "is_focused":true,"is_floating":false,"is_urgent":false,
             "layout":{"pos_in_scrolling_layout":[1,1],"tile_size":[1920.0,1080.0],
                       "window_size":[1920,1080],"tile_pos_in_workspace_view":null,
                       "window_offset_in_tile":[0.0,0.0]},
             "focus_timestamp":{"secs":1,"nanos":0}},
            {"id":5,"title":null,"app_id":null,"pid":null,"workspace_id":null,
             "is_focused":false,"is_floating":true,"is_urgent":false,
             "layout":{"window_size":[640,480]}}
        ]}}"#;
        let windows = parse_windows(json).expect("windows");
        assert_eq!(windows.len(), 2);
        assert_eq!(windows[0].id, 2);
        assert_eq!(windows[0].app_id.as_deref(), Some("kitty"));
        assert_eq!(windows[0].workspace_id, Some(1));
        assert!(windows[0].is_focused);
        assert_eq!(
            windows[0].layout.as_ref().and_then(|l| l.window_size),
            Some((1920, 1080))
        );
        assert!(windows[1].is_floating);
        assert_eq!(windows[1].title, None);
        assert_eq!(windows[1].pid, None);
        assert_eq!(parse_windows(r#"{"Err":"boom"}"#), None);
        assert_eq!(parse_windows("not json"), None);
    }

    /// Every action serializes to the exact niri-ipc JSON shape (v26.04):
    /// window ids decimal, workspace references Index/Name, move silent
    /// (focus false), quit skips the confirmation prompt.
    #[test]
    fn actions_serialize_for_niri_ipc() {
        use serde_json::json;
        assert_eq!(
            focus_window_action("2"),
            Some(json!({"FocusWindow": {"id": 2}}))
        );
        assert_eq!(
            close_window_action("2"),
            Some(json!({"CloseWindow": {"id": 2}}))
        );
        assert_eq!(
            toggle_floating_action("2"),
            Some(json!({"ToggleWindowFloating": {"id": 2}}))
        );
        assert_eq!(
            move_window_action("2", 3),
            Some(json!({"MoveWindowToWorkspace": {
                "window_id": 2,
                "reference": {"Index": 3},
                "focus": false
            }}))
        );
        assert_eq!(
            focus_workspace_action("2"),
            json!({"FocusWorkspace": {"reference": {"Index": 2}}})
        );
        assert_eq!(
            focus_workspace_action("mail"),
            json!({"FocusWorkspace": {"reference": {"Name": "mail"}}})
        );
        assert_eq!(quit_action(), json!({"Quit": {"skip_confirmation": true}}));
        assert_eq!(focus_window_action("bogus"), None);
        assert_eq!(move_window_action("2", 0), None);
        assert_eq!(move_window_action("2", 256), None);
    }
}
