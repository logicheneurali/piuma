//! Compositor detection and feature gating, shared by the bar and the
//! setup. One binary runs under Hyprland, Niri or an unknown compositor;
//! Hyprland-only features are disabled on the others while their config
//! stays untouched, so switching back restores them.

use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Compositor {
    Hyprland,
    Niri,
    /// No recognizable compositor hint: only features common to every
    /// Wayland session stay enabled.
    Unknown,
}

/// Hyprland-specific capabilities disabled on Niri until they have a
/// matching IPC backend.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feature {
    /// Runtime tweaks patched through hyprctl (gaps, shadows, borders,
    /// cursor warps).
    Tweaks,
    WindowMenu,
    VideoDim,
    /// Automatic window layouts engine and the `layout` sensor.
    Layouts,
    /// Keyboard layout/lock sensor (`hyprctl devices`).
    Keyboard,
    /// Cursor position query (`hyprctl cursorpos`).
    CursorPos,
    /// Focused-window fullscreen check (screensaver/tooltip).
    FullscreenCheck,
    /// Qt environment injected into Hyprland's config.
    HyprlandEnv,
    /// Setup switch that edits Hyprland's wallpaper/logo config.
    #[allow(dead_code)] // setup-only
    HyprlandWallpaper,
    /// Window/workspace/taskbar snapshot (Hyprland `hyprctl` or Niri IPC).
    CompositorState,
    /// Sticky/pinned windows: Hyprland's pin, absent in Niri.
    StickyWindows,
}

impl Compositor {
    /// Pure detection from the session's environment hints: the desktop
    /// hint wins (nested compositors overwrite it), then the IPC sockets
    /// (Niri before Hyprland: a Niri session nested in Hyprland inherits
    /// the Hyprland signature), then unknown.
    pub fn detect_from(
        hypr_sig: Option<&str>,
        niri_socket: Option<&str>,
        desktop: Option<&str>,
    ) -> Compositor {
        let set = |value: Option<&str>| value.map(str::trim).is_some_and(|v| !v.is_empty());
        if let Some(desktop) = desktop.map(str::trim).filter(|d| !d.is_empty()) {
            let mut niri = false;
            let mut hyprland = false;
            for entry in desktop.split(':') {
                niri |= entry.eq_ignore_ascii_case("niri");
                hyprland |= entry.eq_ignore_ascii_case("hyprland");
            }
            if niri {
                return Compositor::Niri;
            }
            if hyprland {
                return Compositor::Hyprland;
            }
        }
        if set(niri_socket) {
            return Compositor::Niri;
        }
        if set(hypr_sig) {
            return Compositor::Hyprland;
        }
        Compositor::Unknown
    }

    pub fn supports(self, feature: Feature) -> bool {
        match feature {
            Feature::CompositorState => {
                matches!(self, Compositor::Hyprland | Compositor::Niri)
            }
            Feature::Tweaks
            | Feature::WindowMenu
            | Feature::VideoDim
            | Feature::Layouts
            | Feature::Keyboard
            | Feature::CursorPos
            | Feature::FullscreenCheck
            | Feature::HyprlandEnv
            | Feature::HyprlandWallpaper
            | Feature::StickyWindows => self == Compositor::Hyprland,
        }
    }

    /// Setup's canonical source-type key for a sensor: whether it can be
    /// added/kept on this compositor (canonical names, see model.rs).
    #[allow(dead_code)] // setup-only
    pub fn source_type_supported(self, kind: &str) -> bool {
        match kind {
            "window" | "workspace" | "workspace_dots" | "taskbar" => {
                self.supports(Feature::CompositorState)
            }
            "keyboard" => self.supports(Feature::Keyboard),
            "layout" => self.supports(Feature::Layouts),
            _ => true,
        }
    }
}

/// The running session's compositor (detected once from the
/// environment).
pub fn detect() -> Compositor {
    static DETECTED: OnceLock<Compositor> = OnceLock::new();
    *DETECTED.get_or_init(|| {
        let hypr = std::env::var("HYPRLAND_INSTANCE_SIGNATURE").ok();
        let niri = std::env::var("NIRI_SOCKET").ok();
        let desktop = std::env::var("XDG_CURRENT_DESKTOP").ok();
        Compositor::detect_from(hypr.as_deref(), niri.as_deref(), desktop.as_deref())
    })
}

pub fn supports(feature: Feature) -> bool {
    detect().supports(feature)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The desktop hint wins over inherited signatures (nested Niri in
    /// Hyprland); sockets take over when the hint is absent, Niri before
    /// Hyprland, and empty values are ignored.
    #[test]
    fn detection_follows_desktop_then_sockets() {
        assert_eq!(
            Compositor::detect_from(Some("sig"), Some("/niri.sock"), Some("niri")),
            Compositor::Niri
        );
        assert_eq!(
            Compositor::detect_from(Some("sig"), Some("/niri.sock"), Some("Hyprland")),
            Compositor::Hyprland
        );
        assert_eq!(
            Compositor::detect_from(None, Some("/run/niri.sock"), None),
            Compositor::Niri
        );
        assert_eq!(
            Compositor::detect_from(Some("sig"), None, Some("GNOME")),
            Compositor::Hyprland
        );
        assert_eq!(
            Compositor::detect_from(None, None, Some("ubuntu:niri")),
            Compositor::Niri
        );
        assert_eq!(
            Compositor::detect_from(None, None, Some("KDE")),
            Compositor::Unknown
        );
        assert_eq!(
            Compositor::detect_from(Some("  "), Some(""), Some("")),
            Compositor::Unknown
        );
    }

    /// Only Hyprland enables the Hyprland-only features; the shared
    /// compositor snapshot works on Hyprland and Niri, never on unknown.
    #[test]
    fn only_hyprland_supports_hyprland_features() {
        let features = [
            Feature::Tweaks,
            Feature::WindowMenu,
            Feature::VideoDim,
            Feature::Layouts,
            Feature::Keyboard,
            Feature::CursorPos,
            Feature::FullscreenCheck,
            Feature::HyprlandEnv,
            Feature::HyprlandWallpaper,
            Feature::StickyWindows,
        ];
        for feature in features {
            assert!(Compositor::Hyprland.supports(feature), "{feature:?}");
            assert!(!Compositor::Niri.supports(feature), "{feature:?}");
            assert!(!Compositor::Unknown.supports(feature), "{feature:?}");
        }
        assert!(Compositor::Hyprland.supports(Feature::CompositorState));
        assert!(Compositor::Niri.supports(Feature::CompositorState));
        assert!(!Compositor::Unknown.supports(Feature::CompositorState));

        for kind in ["window", "workspace", "workspace_dots", "taskbar"] {
            assert!(Compositor::Hyprland.source_type_supported(kind), "{kind}");
            assert!(Compositor::Niri.source_type_supported(kind), "{kind}");
            assert!(!Compositor::Unknown.source_type_supported(kind), "{kind}");
        }
        for kind in ["keyboard", "layout"] {
            assert!(Compositor::Hyprland.source_type_supported(kind), "{kind}");
            assert!(!Compositor::Niri.source_type_supported(kind), "{kind}");
            assert!(!Compositor::Unknown.source_type_supported(kind), "{kind}");
        }
        for kind in ["perc_cpu", "tray", "clock", "coffee"] {
            assert!(Compositor::Niri.source_type_supported(kind), "{kind}");
        }
    }
}
