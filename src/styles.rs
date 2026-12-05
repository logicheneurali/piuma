//! The style matrix: colours resolved from config + palette, the
//! background, and applying a resolved matrix to the panel.

use crate::config;
use crate::palette;
use crate::{
    icons, icons_theme, panel_thickness, Panel, SectionStyle, SensorStyle, DEFAULT_BG_COLOR,
    DEFAULT_FONT_SIZE, DEFAULT_TEXT_COLOR,
};
use iced::Color;

pub(crate) fn resolve_color(cfg: Option<Color>, default: Color) -> Color {
    cfg.unwrap_or(default)
}

/// The panel's background: the wallpaper palette's base tone when it's
/// active — keeping the configured colour's TRANSPARENCY (a `#000000ff`
/// bar renders opaque in the palette's hue, a `#00000000` one stays
/// see-through) — else the configured `default_bg_color`, else the
/// built-in default. Used by both the surface's container and the
/// sections' fallback, so they can't disagree.
pub(crate) fn panel_background(config: &config::Config, pal: Option<&palette::Palette>) -> Color {
    panel_bg(&config.panel, pal)
}

/// The background tone from `PanelConfig` alone, with the palette's
/// precedence (palette base tone with the configured alpha, else the
/// configured colour, else the built-in). Shared with the GTK bridge
/// (`app_theme`) so both surfaces always show the same colour.
pub(crate) fn panel_bg(cfg: &config::PanelConfig, pal: Option<&palette::Palette>) -> Color {
    let configured = cfg
        .default_bg_color
        .as_ref()
        .and_then(|s| config::parse_color(s).ok());
    let mut color = pal
        .and_then(|p| config::parse_color(&p.bg).ok())
        .map(|mut c| {
            if let Some(b) = configured {
                c.a = b.a;
            }
            c
        })
        .or(configured)
        .unwrap_or(DEFAULT_BG_COLOR);
    // The glass tweak lowers the bar's alpha so the compositor blur
    // behind it shows; the configured colour keeps its hue.
    if let Some(alpha) = cfg
        .tweaks
        .as_ref()
        .and_then(|t| t.glass.as_ref())
        .filter(|g| g.enabled)
        .map(|g| g.opacity.clamp(0.05, 1.0))
    {
        color.a = alpha;
    }
    color
}

/// The default text tone with the same precedence the style matrix uses
/// (wallpaper palette > configured default > built-in), alpha kept.
/// Shared with the GTK bridge.
pub(crate) fn default_text(cfg: &config::PanelConfig, pal: Option<&palette::Palette>) -> Color {
    pal.and_then(|p| config::parse_color(&p.text).ok())
        .or_else(|| {
            cfg.default_text_color
                .as_ref()
                .and_then(|s| config::parse_color(s).ok())
        })
        .unwrap_or(DEFAULT_TEXT_COLOR)
}

/// Every section's and sensor's resolved style: the precedence chains
/// the tick used to re-run per sensor per second — `parse_color` on
/// every colour, `to_string` on every shape field — computed once per
/// config load and once per wallpaper-palette change instead. The
/// readings stay out of it: the tick pairs them with these styles.
pub(crate) fn resolve_styles(
    cfg: &config::Config,
    pal: Option<&palette::Palette>,
) -> Vec<SectionStyle> {
    let icon_theme = icons_theme(cfg);
    let thickness = panel_thickness(cfg);
    let font_size = cfg.panel.font_size.unwrap_or(DEFAULT_FONT_SIZE);
    let icon_rooms = crate::geometry::section_icon_room(cfg, font_size);
    let default_bg = panel_background(cfg, pal);
    cfg.panel
        .sections
        .iter()
        .enumerate()
        .map(|(section_idx, section_cfg)| {
            let section_default_txt = default_text(&cfg.panel, pal);

            // Text colour chain: section > wallpaper palette (when
            // active) > section_defaults > panel > built-in. The
            // palette keeps the configured transparency, like bg.
            let section_text_color = section_cfg
                .text_color
                .as_ref()
                .and_then(|s| config::parse_color(s).ok())
                .or_else(|| {
                    let configured = cfg
                        .panel
                        .section_defaults
                        .as_ref()
                        .and_then(|sd| sd.text_color.as_ref())
                        .and_then(|s| config::parse_color(s).ok());
                    pal.and_then(|p| config::parse_color(&p.text).ok())
                        .map(|mut t| {
                            if let Some(c) = configured {
                                t.a = c.a;
                            }
                            t
                        })
                })
                .or_else(|| {
                    cfg.panel
                        .section_defaults
                        .as_ref()
                        .and_then(|sd| sd.text_color.as_ref())
                        .and_then(|s| config::parse_color(s).ok())
                })
                .unwrap_or(section_default_txt);

            let sensors: Vec<SensorStyle> = section_cfg
                .sensors
                .iter()
                .map(|s| {
                    // Style precedence, per style GROUP: a sensor takes a
                    // group over only when it defines the group's key
                    // colour (`border_color`, `bg_color`, `text_color`).
                    // When that key is null on the sensor, every override
                    // of that group on the sensor is ignored and
                    // `cfg.panel.sensor_defaults` applies as a whole. When
                    // the key is set, the sensor's own fields win and the
                    // remaining ones fall back to the defaults.
                    // `padding` is a single value: sensor when set,
                    // otherwise the default. It also feeds the icon fit
                    // below, so it is resolved before the icon.
                    let defaults = cfg.panel.sensor_defaults.as_ref();
                    let padding = config::style_num(s.padding)
                        .or(defaults.and_then(|sd| config::style_num(sd.padding)))
                        .unwrap_or(0) as u16;
                    // Roadmap N1: theme file for the sensor's icon, sized
                    // to this sensor row's real height — the fit the tray
                    // already uses (thickness minus the layout chrome,
                    // clamped), so the icon fills its box instead of
                    // trailing the font size. The size travels with the
                    // path (resolve and widget must agree on it); the
                    // lookup is memoized, so a rebuild only clones the
                    // cached path. With `icon_theme == None` (gate) this
                    // arm never runs.
                    // No vertical inset is spent on the box any more
                    // (padding is horizontal only), so the icon gets the
                    // full row height instead of shrinking with it.
                    let room = icon_rooms
                        .get(section_idx)
                        .copied()
                        .unwrap_or(crate::geometry::IconRoom {
                            title_extra: 0,
                            pad: cfg.panel.section_content_pad(false),
                        });
                    let auto_size = icons::row_icon_target(
                        thickness,
                        u32::from(room.pad),
                        room.title_extra,
                        0,
                    );
                    // `panel.icon_size` overrides that fit, never past it;
                    // auto keeps the built-in bell one notch smaller:
                    // Papirus' `stock_bell` fills its whole box while the
                    // other sensor glyphs sit inside theirs, and an
                    // explicit size is the user's call.
                    let icon_size = icons::icon_edge(cfg.panel.icon_size, auto_size);
                    let builtin_bell = s.icon.is_none()
                        && matches!(s.source, config::SensorSource::Notifications {});
                    let icon_size = if builtin_bell && cfg.panel.icon_size.is_none() {
                        icon_size.saturating_sub(2)
                    } else {
                        icon_size
                    };
                    let icon_name = s.icon.as_deref().or(match &s.source {
                        config::SensorSource::VolumeMeter { .. } => Some(icons::VOLUME_ICON),
                        config::SensorSource::Notifications {} => {
                            Some(icons::NOTIFICATION_ICON)
                        }
                        config::SensorSource::Wifi {} => Some(icons::WIFI_ICON),
                        _ => None,
                    });
                    let icon = match (icon_theme, icon_name) {
                        (Some(theme), Some(name)) if name == icons::NOTIFICATION_ICON => {
                            icons::resolve_any(theme, &icons::NOTIFICATION_ICONS, icon_size)
                        }
                        (Some(theme), Some(name)) if name == icons::WIFI_ICON => {
                            icons::resolve_any(theme, &icons::WIFI_ICONS, icon_size)
                        }
                        (Some(theme), Some(name)) => icons::resolve(theme, name, icon_size),
                        _ => None,
                    };
                    let own_border = s.border_color.is_some();
                    // Key fields: per-sensor, then the wallpaper
                    // palette (when active), then defaults, then
                    // section/built-in. The palette overrides the
                    // configured defaults only — an explicit
                    // per-sensor value always wins — and the
                    // configured TRANSPARENCY survives it (a
                    // `#..80` default keeps its alpha in the
                    // wallpaper's hue).
                    let tc_pal = pal.map(|p| {
                        palette::keep_config_alpha(
                            &p.text,
                            defaults.and_then(|sd| sd.text_color.as_deref()),
                        )
                    });
                    let tc_str = s
                        .text_color
                        .as_deref()
                        .or(tc_pal.as_deref())
                        .or(defaults.and_then(|sd| sd.text_color.as_deref()));
                    let bg_pal = pal.map(|p| {
                        palette::keep_config_alpha(
                            &p.card,
                            defaults.and_then(|sd| sd.bg_color.as_deref()),
                        )
                    });
                    let bg_str = s
                        .bg_color
                        .as_deref()
                        .or(bg_pal.as_deref())
                        .or(defaults.and_then(|sd| sd.bg_color.as_deref()));
                    let bc_str = s
                        .border_color
                        .as_deref()
                        .or(defaults.and_then(|sd| sd.border_color.as_deref()));
                    // The hover border is an override of its own, like the
                    // hover bg/text: it shows with or without a resting
                    // border colour of the same group.
                    let bc_h_str = s
                        .border_color_hover
                        .as_deref()
                        .or(defaults.and_then(|sd| sd.border_color_hover.as_deref()));
                    // Hover colours are independent overrides: setting only
                    // "Hover BG" (or "Hover Text") must show, with or
                    // without a base colour of the same group.
                    let bg_h_pal = pal.map(|p| {
                        palette::keep_config_alpha(
                            &p.card_hover,
                            defaults.and_then(|sd| sd.bg_color_hover.as_deref()),
                        )
                    });
                    let bg_h_str = s
                        .bg_color_hover
                        .as_deref()
                        .or(bg_h_pal.as_deref())
                        .or(defaults.and_then(|sd| sd.bg_color_hover.as_deref()));
                    let tc_h_pal = pal.map(|p| {
                        palette::keep_config_alpha(
                            &p.text_hover,
                            defaults.and_then(|sd| sd.text_color_hover.as_deref()),
                        )
                    });
                    let tc_h_str = s
                        .text_color_hover
                        .as_deref()
                        .or(tc_h_pal.as_deref())
                        .or(defaults.and_then(|sd| sd.text_color_hover.as_deref()));
                    // Numeric style fields follow the -1 = disabled rule:
                    // only an enabled value (>= 0) overrides the defaults.
                    let bw_val = (if own_border {
                        config::style_num(s.border_width)
                    } else {
                        None
                    })
                    .or(defaults.and_then(|sd| config::style_num(sd.border_width)))
                    .unwrap_or(0);
                    let br_val = (if own_border {
                        config::style_num(s.border_radius)
                    } else {
                        None
                    })
                    .or(defaults.and_then(|sd| config::style_num(sd.border_radius)))
                    .unwrap_or(0);
                    let bt_str = (if own_border {
                        s.border_type.as_deref()
                    } else {
                        None
                    })
                    .or(defaults.and_then(|sd| sd.border_type.as_deref()))
                    .unwrap_or("full");
                    // Hover thickness follows the -1 = disabled rule of the
                    // resting width; `None` keeps that width.
                    let bwh_val = (if own_border {
                        config::style_num(s.border_width_hover)
                    } else {
                        None
                    })
                    .or(defaults.and_then(|sd| config::style_num(sd.border_width_hover)));

                    let sensor_tc = tc_str
                        .and_then(|sc| config::parse_color(sc).ok())
                        .unwrap_or(section_text_color);
                    let sensor_bg: Option<Color> =
                        bg_str.and_then(|sc| config::parse_color(sc).ok());
                    let sensor_bg_hover: Option<Color> =
                        bg_h_str.and_then(|sc| config::parse_color(sc).ok());
                    let sensor_tc_hover: Option<iced::Color> =
                        tc_h_str.and_then(|sc| config::parse_color(sc).ok());
                    let sensor_border: Option<Color> =
                        bc_str.and_then(|sc| config::parse_color(sc).ok());
                    let sensor_border_hover: Option<Color> =
                        bc_h_str.and_then(|sc| config::parse_color(sc).ok());
                    // Threshold colour rules, colours resolved once and
                    // sorted ascending: the view picks the highest rule
                    // the reading reaches.
                    let mut color_rules: Vec<(f32, Color)> = s
                        .color_rules
                        .as_deref()
                        .unwrap_or_default()
                        .iter()
                        .filter_map(|r| {
                            config::parse_color(&r.color)
                                .ok()
                                .map(|c| (r.min as f32, c))
                        })
                        .collect();
                    color_rules.sort_by(|a, b| a.0.total_cmp(&b.0));
                    SensorStyle {
                        // static_text and tray sensors render only their
                        // content: the name stays in the config (setup
                        // keeps editing it) but never appears on the bar.
                        name: if matches!(
                            s.source,
                            config::SensorSource::StaticText { .. }
                                | config::SensorSource::Tray {}
                                // The buttons carry the names already.
                                | config::SensorSource::Workspace {}
                        ) {
                            String::new()
                        } else {
                            s.name.clone()
                        },
                        description: s
                            .description
                            .as_ref()
                            .map(|d| d.to_string())
                            .unwrap_or_default(),
                        action: s.action.clone(),
                        is_notifications: matches!(
                            s.source,
                            config::SensorSource::Notifications {}
                        ),
                        padding,
                        text_color: sensor_tc,
                        bg_color: sensor_bg,
                        text_color_hover: sensor_tc_hover,
                        bg_color_hover: sensor_bg_hover,
                        border_color: sensor_border,
                        border_color_hover: sensor_border_hover,
                        border_width: bw_val as u16,
                        border_width_hover: bwh_val.map(|w| w as u16),
                        border_radius: br_val as u16,
                        border_type: bt_str.to_string(),
                        color_rules,
                        icon,
                        icon_size,
                    }
                })
                .collect();

            // Section style precedence, per style GROUP (the same rule as
            // `cfg.panel.sensor_defaults`): the border group belongs to the
            // section only when it sets `border_color`; otherwise the
            // whole group comes from `cfg.panel.section_defaults`. bg/text
            // are single keys: section value when set, then the active
            // wallpaper palette, else the default.
            let sdefaults = cfg.panel.section_defaults.as_ref();
            let own_border = section_cfg.border_color.is_some();
            let bg_pal = pal.map(|p| {
                palette::keep_config_alpha(&p.card, sdefaults.and_then(|sd| sd.bg_color.as_deref()))
            });
            let bg_str = section_cfg
                .bg_color
                .as_deref()
                .or(bg_pal.as_deref())
                .or(sdefaults.and_then(|sd| sd.bg_color.as_deref()));
            let bc_str = section_cfg
                .border_color
                .as_deref()
                .or(sdefaults.and_then(|sd| sd.border_color.as_deref()));
            // Numeric fields follow the -1 = disabled rule: only an
            // enabled value (>= 0) overrides the defaults.
            let bw_val = (if own_border {
                config::style_num(section_cfg.border_width)
            } else {
                None
            })
            .or(sdefaults.and_then(|sd| config::style_num(sd.border_width)))
            .unwrap_or(0);
            let br_val = (if own_border {
                config::style_num(section_cfg.border_radius)
            } else {
                None
            })
            .or(sdefaults.and_then(|sd| config::style_num(sd.border_radius)))
            .unwrap_or(0);
            let bt_str = (if own_border {
                section_cfg.border_type.as_deref()
            } else {
                None
            })
            .or(sdefaults.and_then(|sd| sd.border_type.as_deref()))
            .unwrap_or("full");

            SectionStyle {
                name: section_cfg.name.clone(),
                layout: section_cfg
                    .layout
                    .as_ref()
                    .map(|s| s.to_string())
                    .unwrap_or("horizontal".to_string()),
                bg_color: resolve_color(
                    bg_str.and_then(|s| config::parse_color(s).ok()),
                    default_bg,
                ),
                text_color: section_text_color,
                // Title = section text colour at 80% alpha (same chain).
                title_color: section_text_color.scale_alpha(0.8),
                border_color: bc_str.and_then(|s| config::parse_color(s).ok()),
                border_width: bw_val as u16,
                border_radius: br_val as u16,
                border_type: bt_str.to_string(),
                sensors,
            }
        })
        .collect()
}

/// Re-resolve every colour chain: the config (reload) or the runtime
/// wallpaper palette moved, and both feed the same precedence.
pub(crate) fn restyle(panel: &mut Panel) {
    panel.styles = resolve_styles(&panel.config, panel.palette.as_ref());
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hover overrides stand on their own: a sensor with only `Hover BG`
    /// (no base `BG`) shows the configured colour, not the palette's.
    #[test]
    fn hover_only_overrides_apply_without_a_base_colour() {
        let cfg: config::Config = serde_json::from_str(
            r##"{"panel":{"sections":[{"name":"s","sensors":[{"name":"x","source":{"type":"static_text","static_text":"a"},"bg_color_hover":"#ff0000","text_color_hover":"#00ff00"}]}]}}"##,
        )
        .unwrap();
        let styles = resolve_styles(&cfg, None);
        assert_eq!(
            styles[0].sensors[0].bg_color_hover,
            Some(config::parse_color("#ff0000").unwrap())
        );
        assert_eq!(
            styles[0].sensors[0].text_color_hover,
            Some(config::parse_color("#00ff00").unwrap())
        );
    }

    /// The hover border resolves like the other hover overrides — sensor
    /// keys win over the defaults — and stays `None` when nothing sets
    /// it, which is what keeps the resting border on hover.
    #[test]
    fn hover_border_overrides_resolve() {
        let cfg: config::Config = serde_json::from_str(
            r##"{"panel":{"sensor_defaults":{"border_color_hover":"#00ffff","border_width_hover":3},
              "sections":[{"name":"s","sensors":[{"name":"x","source":{"type":"static_text","static_text":"a"}}]}]}}"##,
        )
        .unwrap();
        let styles = resolve_styles(&cfg, None);
        assert_eq!(
            styles[0].sensors[0].border_color_hover,
            Some(config::parse_color("#00ffff").unwrap())
        );
        assert_eq!(styles[0].sensors[0].border_width_hover, Some(3));

        let plain: config::Config = serde_json::from_str(
            r##"{"panel":{"sections":[{"name":"s","sensors":[{"name":"x","source":{"type":"static_text","static_text":"a"}}]}]}}"##,
        )
        .unwrap();
        let styles = resolve_styles(&plain, None);
        assert_eq!(styles[0].sensors[0].border_color_hover, None);
        assert_eq!(styles[0].sensors[0].border_width_hover, None);
    }

    /// The panel background follows the active palette's base tone,
    /// keeping the configured colour's transparency — and the configured
    /// colour itself when no palette is active.
    #[test]
    fn panel_background_follows_the_palette() {
        let opaque: config::Config =
            serde_json::from_str(r##"{"panel":{"sections":[],"default_bg_color":"#000000ff"}}"##)
                .unwrap();
        let pal = palette::Palette {
            bg: "#481919".to_string(),
            card: "#481919".to_string(),
            card_hover: "#8a3a3a".to_string(),
            text: "#e0d2d2".to_string(),
            text_hover: "#f6f4f4".to_string(),
        };
        assert_eq!(
            panel_background(&opaque, Some(&pal)),
            config::parse_color("#481919").unwrap(),
            "an opaque configured bar renders the palette's hue opaque"
        );
        assert_eq!(
            panel_background(&opaque, None),
            config::parse_color("#000000ff").unwrap()
        );
        let clear: config::Config =
            serde_json::from_str(r##"{"panel":{"sections":[],"default_bg_color":"#00000000"}}"##)
                .unwrap();
        assert_eq!(
            panel_background(&clear, Some(&pal)),
            config::parse_color("#48191900").unwrap(),
            "a transparent configured bar stays see-through in the hue"
        );
    }
}

/// Resolved popup card style: `panel.notifications` values, with the
/// popup defaults for absent/invalid keys — white text on black, grey
/// border (the bar's own colors are not inherited here).
#[derive(Debug, PartialEq)]
pub(crate) struct PopupStyle {
    /// Base text size (body); the summary is +3 bold, the ✕ +2.
    pub(crate) font_size: u32,
    pub(crate) text: Color,
    pub(crate) text_hover: Color,
    pub(crate) bg: Color,
    pub(crate) bg_hover: Color,
    pub(crate) border: Color,
    pub(crate) border_hover: Color,
    pub(crate) border_width: u32,
    pub(crate) border_radius: u32,
    pub(crate) border_type: String,
    pub(crate) padding: u32,
}

impl Default for PopupStyle {
    fn default() -> Self {
        Self {
            font_size: 12,
            text: Color::WHITE,
            text_hover: Color::WHITE,
            bg: Color::BLACK,
            bg_hover: Color::BLACK,
            border: Color::from_rgb(0.5, 0.5, 0.5),
            border_hover: Color::from_rgb(0.5, 0.5, 0.5),
            border_width: 1,
            border_radius: 10,
            border_type: "full".to_string(),
            padding: 12,
        }
    }
}

/// The popup style from `panel.notifications`: negative/absent numerics
/// and unparsable colors fall back to `PopupStyle::default()`, an unknown
/// `border_type` to `full` (the `styled_box` rule). An active wallpaper
/// palette replaces the card's configured COLOURS (bg/hover from the
/// tones, borders from the vibrant one, text from the text tone);
/// sizes and the border type stay configured.
pub(crate) fn popup_style(config: &config::Config, pal: Option<&palette::Palette>) -> PopupStyle {
    let d = PopupStyle::default();
    let Some(n) = config.panel.notifications.as_ref() else {
        return d;
    };
    let color = |key: &Option<String>, tone: Option<&str>, fallback: Color| {
        let configured = key.as_deref().and_then(|s| config::parse_color(s).ok());
        tone.and_then(|t| config::parse_color(t).ok())
            .map(|mut t| {
                // The configured transparency survives the palette's hue.
                if let Some(c) = configured {
                    t.a = c.a;
                }
                t
            })
            .or(configured)
            .unwrap_or(fallback)
    };
    let num = |key: Option<i32>, fallback: u32| {
        key.filter(|v| *v >= 0).map(|v| v as u32).unwrap_or(fallback)
    };
    PopupStyle {
        font_size: n
            .font_size
            .filter(|v| (8..=64).contains(v))
            .unwrap_or(d.font_size),
        text: color(&n.text_color, pal.map(|p| p.text.as_str()), d.text),
        text_hover: color(
            &n.text_color_hover,
            pal.map(|p| p.text_hover.as_str()),
            d.text,
        ),
        bg: color(&n.bg_color, pal.map(|p| p.card.as_str()), d.bg),
        bg_hover: color(&n.bg_color_hover, pal.map(|p| p.card_hover.as_str()), d.bg),
        border: color(
            &n.border_color,
            pal.map(|p| p.card_hover.as_str()),
            d.border,
        ),
        border_hover: color(
            &n.border_color_hover,
            pal.map(|p| p.card_hover.as_str()),
            d.border,
        ),
        border_width: num(n.border_width, d.border_width),
        border_radius: num(n.border_radius, d.border_radius),
        border_type: n
            .border_type
            .as_deref()
            .filter(|t| {
                matches!(
                    *t,
                    "full"
                        | "corners"
                        | "underline"
                        | "upperline"
                        | "left"
                        | "right"
                        | "leaf-right"
                        | "leaf-left"
                )
            })
            .unwrap_or(&d.border_type)
            .to_string(),
        padding: num(n.padding, d.padding),
    }
}

/// Card height for the surface math: 2×padding + five lines of font —
/// the default style gives exactly the F3 geometry (2×12 + 5×12 = 84),
/// so the stack stays click-exact for every style.
pub(crate) fn popup_card_h(style: &PopupStyle) -> u32 {
    2 * style.padding + 8 * style.font_size
}




// ── tray menu window ────────────────────────────────────────────────







// ── notification list popup ─────────────────────────────────────────



// ── bar tooltip window ──────────────────────────────────────────────
