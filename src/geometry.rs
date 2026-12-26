//! Bar and popup geometry: the panel's layer size/anchor/thickness,
//! per-corner touching and the shared placement rectangle.

use crate::config;
use crate::icons;
use iced_exwlshell::reexport::{Anchor, Margin};
use iced_exwlshell::settings::LayerSize;

/// What a section's title and inset take from the icon's cross axis.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct IconRoom {
    /// The stacked title's room, only on a horizontal panel.
    pub title_extra: u32,
    /// Section content padding on the cross axis: tighter on a vertical
    /// side bar, where the panel width is only a little wider than the
    /// icon.
    pub pad: u16,
}

/// Per-section icon room. A title shares the cross axis only on a
/// HORIZONTAL panel whose sensors are stacked vertically; a vertical
/// panel's title runs along the bar's length, so it never narrows the
/// icons. A section shown on a vertical panel alone gets the narrow
/// inset; one also shown horizontally keeps the normal inset (its icon
/// must fit the tighter panel). Hidden titles consume nothing.
pub(crate) fn section_icon_room(config: &config::Config, font_size: u32) -> Vec<IconRoom> {
    let normal = IconRoom {
        title_extra: 0,
        pad: config.panel.section_content_pad(false),
    };
    let narrow = config.panel.section_content_pad(true);
    let mut rooms = vec![normal; config.panel.sections.len()];
    let titles = config.panel.section_title.unwrap_or(true);
    let mut on_horizontal = vec![false; config.panel.sections.len()];
    for layout in config::panel_layouts(config) {
        let vertical = panel_vertical(config, layout.anchor.as_deref());
        for (index, section) in config.panel.sections.iter().enumerate() {
            let visible = match &layout.sections {
                Some(names) => names.iter().any(|name| name == &section.name),
                None => true,
            };
            if !visible {
                continue;
            }
            if vertical {
                if !on_horizontal[index] {
                    rooms[index].pad = narrow;
                }
            } else {
                on_horizontal[index] = true;
                rooms[index].pad = normal.pad;
                if titles {
                    rooms[index].title_extra = icons::stacked_title_extra(
                        section.layout.as_deref().unwrap_or("horizontal"),
                        &section.name,
                        font_size,
                        u32::from(normal.pad),
                    );
                }
            }
        }
    }
    rooms
}

/// Panel thickness on the cross axis, in pixels: `panel.thickness` from the
/// config (default 32px, minimum 1px). Single source of truth for the surface
/// size and for the exclusive zone hyprland reserves.
pub(crate) fn panel_thickness(config: &config::Config) -> u32 {
    config
        .panel
        .thickness
        .unwrap_or(config::DEFAULT_HEIGHT)
        .max(1)
}

/// Gap (px) between the bar's surface and the screen edge it anchors
/// to: `panel.gap`, 0 when absent (the historic flush bar). Clamped like
/// the thickness, so a hand-edited config cannot push the bar away.
pub(crate) fn panel_gap(config: &config::Config) -> u32 {
    config.panel.gap.unwrap_or(0).min(256)
}

/// Radius of the floating bar's outer corners: `panel.floating_radius`,
/// then the rounded-screen-corners radius, then the section default.
pub(crate) fn floating_radius(config: &config::Config) -> f32 {
    config
        .panel
        .floating_radius
        .or_else(|| config.panel.screen_corners.as_ref().map(|c| c.radius))
        .or_else(|| {
            config
                .panel
                .section_defaults
                .as_ref()
                .and_then(|d| config::style_num(d.border_radius))
        })
        .unwrap_or(0) as f32
}

/// The strip the bar really takes from its screen edge: the gap it
/// floats at plus the surface. wlroots adds the margin to the exclusive
/// zone on its own, so this is for what must stay clear of the bar
/// (popup shifts), not for the layer's `exclusive_zone`.
pub(crate) fn panel_reserved_strip(config: &config::Config) -> i32 {
    (panel_thickness(config) + panel_gap(config)) as i32
}

/// Layer margin that lifts the bar `panel.gap` px off the edge(s) it
/// anchors to: zero while docked, which is the protocol default.
pub(crate) fn panel_margin(config: &config::Config, anchor: Option<&str>) -> Margin {
    let gap = panel_gap(config) as i32;
    if gap == 0 {
        return Margin::default();
    }
    let anchor = panel_anchor_for(config, anchor);
    Margin {
        top: if anchor.contains(Anchor::Top) { gap } else { 0 },
        right: if anchor.contains(Anchor::Right) { gap } else { 0 },
        bottom: if anchor.contains(Anchor::Bottom) { gap } else { 0 },
        left: if anchor.contains(Anchor::Left) { gap } else { 0 },
    }
}

/// Panel size (as the LayerSurface requests it).
///
/// The surface matches the screen on the axis *perpendicular* to the panel
/// orientation, and matches the panel's own thickness on the axis it
/// extends along:
///
/// * horizontal panel -> `screen_width  x thickness`
/// * vertical panel   -> `thickness x screen_height`
///
/// `thickness` comes from `panel.thickness` in the config (default 32px).
pub(crate) fn panel_size(
    config: &config::Config,
    screen_width: u32,
    anchor: Option<&str>,
) -> iced_exwlshell::settings::LayerSize {
    let vertical = panel_vertical(config, anchor);
    let thickness = panel_thickness(config);

    // Mirror mode: one surface per output, so the main axis fills
    // whatever monitor the compositor binds it to instead of one
    // monitor's size.
    let all = config.panel.output.as_deref() == Some("all");
    let fill = iced_exwlshell::settings::Extent::Fill;
    let gap = panel_gap(config);
    let (width, height) = if vertical {
        (
            iced_exwlshell::settings::Extent::px(thickness),
            // Anchored top+bottom (see `panel_anchor_for`): the
            // compositor stretches the bar between the edges, so the
            // other bars' reserved strips are respected.
            fill,
        )
    } else {
        (
            if all {
                // Mirror mode binds the surface to whatever output it
                // lands on, so the width must stay `Fill`: its ends
                // cannot be inset there (see `panel_inset`).
                fill
            } else {
                // The floating bar keeps its ends off the screen too:
                // only the anchored edge is pinned, so the compositor
                // centres this narrower surface.
                iced_exwlshell::settings::Extent::px(
                    screen_width.saturating_sub(2 * gap).max(1),
                )
            },
            iced_exwlshell::settings::Extent::px(thickness),
        )
    };

    iced_exwlshell::settings::LayerSize { width, height }
}

/// Every layer-shell property a bar surface takes from the config and
/// its layout anchor: recomputed on reload for each panel so thickness,
/// gap, anchor and section-layout changes reach every bar.
pub(crate) struct SurfaceGeometry {
    pub size: LayerSize,
    pub anchor: Anchor,
    pub zone: i32,
    pub margin: Margin,
}

pub(crate) fn surface_geometry(
    config: &config::Config,
    screen_width: u32,
    layout_anchor: Option<&str>,
) -> SurfaceGeometry {
    SurfaceGeometry {
        size: panel_size(config, screen_width, layout_anchor),
        anchor: panel_anchor_for(config, layout_anchor),
        // The compositor adds the margin to the exclusive zone: the zone
        // is the surface alone, the gap rides the margin.
        zone: panel_thickness(config) as i32,
        margin: panel_margin(config, layout_anchor),
    }
}

/// Where the bar's surface starts inside its output: the gap it stands
/// off every side at. The thickness side opposite the anchor stays
/// flush, and the mirror mode's `Fill` width leaves the ends at 0.
pub(crate) fn panel_inset(config: &config::Config, anchor: Anchor) -> (i32, i32) {
    let gap = panel_gap(config) as i32;
    let vertical = anchor.contains(Anchor::Left) || anchor.contains(Anchor::Right);
    if !vertical && config.panel.output.as_deref() == Some("all") {
        (0, gap)
    } else {
        (gap, gap)
    }
}

/// Anchor set for the surface.
///
/// The surface is pinned to the screen edge on the axis it extends along.
/// `align` is handled inside the surface by iced (the inner panel is aligned
/// to left/center/right or top/center/bottom), so the anchor only needs the
/// single edge that sticks the panel to the screen border, which comes from
/// `panel.anchor`:
///
/// * horizontal, top    -> `Top`
/// * horizontal, bottom -> `Bottom`
/// * vertical,   left   -> `Left`
/// * vertical,   right  -> `Right`
///
/// Whether the panel runs vertically: `left`/`right` edges make it a
/// side bar (thickness = width, full height), `top`/`bottom` a
/// horizontal one. Only an absent (or legacy corner) anchor falls back
/// to the global `panel.section_layout`, the single-bar setting.
pub(crate) fn panel_vertical(config: &config::Config, anchor: Option<&str>) -> bool {
    match anchor {
        Some("left" | "right") => true,
        Some("top" | "bottom") => false,
        _ => config.panel.section_layout.as_deref() == Some("vertical"),
    }
}

pub(crate) fn panel_anchor(config: &config::Config) -> Anchor {
    panel_anchor_for(config, config.panel.anchor.as_deref())
}

/// Anchor from an explicit per-layout value (`panel.anchor` when `None`).
/// The anchor also decides the orientation (see [`panel_vertical`]): a
/// `left`/`right` edge is a side bar whatever the global layout says.
pub(crate) fn panel_anchor_for(config: &config::Config, anchor: Option<&str>) -> Anchor {
    let vertical = panel_vertical(config, anchor);

    // Edge from `anchor` (default: top for horizontal, left for vertical);
    // `align` positions the panel INSIDE the surface, it does not pick the
    // edge — reading it here ignored `panel.anchor` completely.
    let anchor = anchor.unwrap_or(if vertical { "left" } else { "top" });

    if vertical {
        // Both length-axis edges are anchored so `Extent::Fill` can
        // stretch the height between them (below/above any horizontal
        // bar's reserved strip).
        match anchor {
            "right" => Anchor::Right | Anchor::Top | Anchor::Bottom,
            _ => Anchor::Left | Anchor::Top | Anchor::Bottom,
        }
    } else {
        match anchor {
            "bottom" => Anchor::Bottom,
            _ => Anchor::Top,
        }
    }
}

/// Which sides `[top, right, bottom, left]` of the section at `idx` sit
/// flush on a screen edge (roadmap M3): the bar's anchored side touches for
/// every section (the sections span the full thickness and the surface has
/// no root padding); on the length axis the flush ends follow `align` —
/// `fill` keeps the first/last section at the panel ends (both flush when a
/// single section fills the row), `left`/`top` parks only the first one
/// there, `right`/`bottom` only the last, `center` none.
#[cfg(test)]
pub(crate) fn section_touch(config: &config::Config, idx: usize, count: usize) -> [bool; 4] {
    section_touch_for(
        panel_anchor(config),
        config.panel.align.as_deref().unwrap_or("center"),
        idx,
        count,
    )
}

/// Touch sides of section `idx` of `count` on one panel: the section
/// borders that sit against the screen edge for that panel's anchor and
/// align. The shared styles resolve the root panel's values; the view
/// recomputes with the layout it is drawing.
pub(crate) fn section_touch_for(
    anchor: Anchor,
    align: &str,
    idx: usize,
    count: usize,
) -> [bool; 4] {
    let vertical = anchor.contains(Anchor::Left) || anchor.contains(Anchor::Right);
    // A vertical surface anchors Top|Bottom too, but only to stretch the
    // layer: those are the length axis, not the thickness side flush with
    // the screen. Reading them here squared the top/bottom corners of
    // every section in a side bar, even the ones parked in the middle.
    let mut touch = if vertical {
        [false, anchor.contains(Anchor::Right), false, anchor.contains(Anchor::Left)]
    } else {
        [anchor.contains(Anchor::Top), false, anchor.contains(Anchor::Bottom), false]
    };
    let at_start = if vertical {
        align == "top"
    } else {
        align == "left"
    };
    let at_end = if vertical {
        align == "bottom"
    } else {
        align == "right"
    };
    let (start, end) = if align == "fill" {
        (idx == 0, idx + 1 == count)
    } else if at_start {
        (idx == 0, false)
    } else if at_end {
        (false, idx + 1 == count)
    } else {
        (false, false)
    };
    if vertical {
        touch[0] |= start;
        touch[2] |= end;
    } else {
        touch[3] |= start;
        touch[1] |= end;
    }
    touch
}

/// Border radius per corner for roadmap M3: `touch = [top, right, bottom,
/// left]`; a corner whose sides are flush with an edge renders with
/// `edge_radius` when **either** side is marked, rounded to `radius`
/// otherwise. `edge_radius` is 0 for a docked bar (the screen edge
/// squares it) and the floating radius for a bar that stands off the edge.
pub(crate) fn corner_radius(
    touch: [bool; 4],
    radius: f32,
    edge_radius: f32,
) -> iced::border::Radius {
    let corner = |flush: bool| if flush { edge_radius } else { radius };
    iced::border::Radius {
        top_left: corner(touch[0] || touch[3]),
        top_right: corner(touch[0] || touch[1]),
        bottom_right: corner(touch[2] || touch[1]),
        bottom_left: corner(touch[2] || touch[3]),
    }
}

/// Per-corner radius of the leaf shapes: `right` rounds the top-left and
/// bottom-right corners, `left` rounds the top-right and bottom-left
/// ones; every other corner is square. A corner on a marked edge follows
/// [`corner_radius`]'s rule too.
pub(crate) fn leaf_radius(
    touch: [bool; 4],
    radius: f32,
    edge_radius: f32,
    right: bool,
) -> iced::border::Radius {
    let corner = |enabled: bool, flush: bool| {
        if !enabled {
            0.0
        } else if flush {
            edge_radius
        } else {
            radius
        }
    };
    iced::border::Radius {
        top_left: corner(right, touch[0] || touch[3]),
        top_right: corner(!right, touch[0] || touch[1]),
        bottom_right: corner(right, touch[2] || touch[1]),
        bottom_left: corner(!right, touch[2] || touch[3]),
    }
}

/// Output-space rect `(x0, y0, x1, y1)` of a surface placed by
/// `menu_placement`: the anchored side starts at its margin, the
/// flipped side's margin pins the far edge to the output.
pub(crate) fn placement_rect(
    anchor: Anchor,
    margin: &Margin,
    w: u32,
    h: u32,
    sw: i32,
    sh: i32,
) -> (i32, i32, i32, i32) {
    let (w, h) = (w as i32, h as i32);
    let (x0, x1) = if anchor.contains(Anchor::Left) {
        (margin.left, margin.left + w)
    } else {
        (sw - margin.right - w, sw - margin.right)
    };
    let (y0, y1) = if anchor.contains(Anchor::Top) {
        (margin.top, margin.top + h)
    } else {
        (sh - margin.bottom - h, sh - margin.bottom)
    };
    (x0, y0, x1, y1)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Touching sides `[top, right, bottom, left]` (roadmap M3): the bar's
    /// anchored side always touches; on the length axis `fill` flushes the
    /// first/last section (a single one on both ends), `center` none, and a
    /// vertical bar parked at the top gives its first section the top side.
    #[test]
    fn section_touch_follows_anchor_and_align() {
        let mut cfg = crate::config::default_config(); // horizontal, top, center
        assert_eq!(section_touch(&cfg, 0, 3), [true, false, false, false]);
        assert_eq!(section_touch(&cfg, 2, 3), [true, false, false, false]);

        cfg.panel.align = Some("fill".to_string());
        assert_eq!(section_touch(&cfg, 0, 2), [true, false, false, true]);
        assert_eq!(section_touch(&cfg, 1, 2), [true, true, false, false]);
        assert_eq!(section_touch(&cfg, 0, 1), [true, true, false, true]);

        cfg.panel.section_layout = Some("vertical".to_string());
        cfg.panel.anchor = None;
        cfg.panel.align = Some("top".to_string());
        // A side bar's surface is stretched between top and bottom, but
        // those edges are the length axis: only the first section parked
        // at the top is flush, the rest is rounded there.
        assert_eq!(section_touch(&cfg, 0, 2), [true, false, false, true]);
        assert_eq!(section_touch(&cfg, 1, 2), [false, false, false, true]);

        // Centred on a left side bar: only the screen-edge side touches,
        // the right corners stay rounded.
        cfg.panel.anchor = Some("left".to_string());
        cfg.panel.align = Some("center".to_string());
        assert_eq!(section_touch(&cfg, 0, 1), [false, false, false, true]);
    }
    /// A section on a secondary panel squares the sides of THAT panel:
    /// bottom-anchored, right-aligned, the last section touches bottom+right.
    #[test]
    fn section_touch_for_follows_the_panel_anchor() {
        assert_eq!(
            section_touch_for(Anchor::Bottom, "right", 1, 2),
            [false, true, true, false]
        );
        assert_eq!(
            section_touch_for(Anchor::Top, "left", 0, 2),
            [true, false, false, true]
        );
        // A side bar: the left edge touches; `top` flushes the first
        // section's top side (the length axis is vertical).
        assert_eq!(
            section_touch_for(Anchor::Left, "top", 0, 2),
            [true, false, false, true]
        );
        assert_eq!(
            section_touch_for(Anchor::Right, "fill", 1, 2),
            [false, true, true, false]
        );
    }

    /// The anchor decides the orientation: `left`/`right` make a side
    /// bar even when the global layout is horizontal (and vice versa);
    /// only an absent anchor falls back to `panel.section_layout`.
    #[test]
    fn anchor_decides_the_panel_orientation() {
        let mut cfg = crate::config::default_config(); // horizontal, top
        assert!(!panel_vertical(&cfg, None), "legacy default: horizontal");
        assert!(panel_vertical(&cfg, Some("left")));
        assert!(panel_vertical(&cfg, Some("right")));
        assert!(!panel_vertical(&cfg, Some("top")));
        assert!(!panel_vertical(&cfg, Some("bottom")));

        let left = panel_anchor_for(&cfg, Some("left"));
        assert!(left.contains(Anchor::Left), "side edge: {left:?}");
        assert!(
            left.contains(Anchor::Top) && left.contains(Anchor::Bottom),
            "both length edges, so Fill stretches the height: {left:?}"
        );
        let right = panel_anchor_for(&cfg, Some("right"));
        assert!(right.contains(Anchor::Right), "side edge: {right:?}");
        assert!(right.contains(Anchor::Top) && right.contains(Anchor::Bottom));

        // A left/right anchor sizes the surface as a side bar.
        let thickness = panel_thickness(&cfg);
        let size = panel_size(&cfg, 1920, Some("left"));
        assert_eq!(size.width, iced_exwlshell::settings::Extent::px(thickness));
        assert_eq!(
            size.height,
            iced_exwlshell::settings::Extent::Fill,
            "the anchored edges stretch the height, thickness wide"
        );
        let size = panel_size(&cfg, 1920, Some("top"));
        assert_eq!(size.width, iced_exwlshell::settings::Extent::px(1920));
        assert_eq!(size.height, iced_exwlshell::settings::Extent::px(thickness));

        // The legacy vertical config keeps working with no anchor.
        cfg.panel.section_layout = Some("vertical".to_string());
        assert!(panel_vertical(&cfg, None));
        assert!(panel_anchor_for(&cfg, None).contains(Anchor::Left));
        assert!(
            !panel_vertical(&cfg, Some("top")),
            "an explicit top anchor still wins"
        );
    }

    /// A corner squares when either of its sides touches (roadmap M3): a
    /// top-anchored row's first section keeps only the bottom-right rounding,
    /// and a section touching nothing keeps the pre-M3 look on all corners.
    #[test]
    fn corner_radius_squares_only_corners_by_touching_sides() {
        let r = corner_radius([true, false, false, true], 12.0, 0.0);
        assert_eq!(r.top_left, 0.0); // top AND left touch
        assert_eq!(r.top_right, 0.0); // top touches (right does not)
        assert_eq!(r.bottom_left, 0.0); // left touches (bottom does not)
        assert_eq!(r.bottom_right, 12.0); // neither side touches
        let none = corner_radius([false; 4], 12.0, 0.0);
        assert_eq!(
            (
                none.top_left,
                none.top_right,
                none.bottom_right,
                none.bottom_left
            ),
            (12.0, 12.0, 12.0, 12.0)
        );
        // Floating bar: the same marked sides round to the edge radius
        // instead of squaring, the untouched ones keep the section radius.
        let float = corner_radius([true, false, false, true], 12.0, 6.0);
        assert_eq!(float.top_left, 6.0);
        assert_eq!(float.bottom_right, 12.0);
    }

    /// The leaf shapes round only their diagonal; a marked edge takes the
    /// edge radius (0 squares it, like a docked bar).
    #[test]
    fn leaf_radius_rounds_only_its_diagonal() {
        let right = leaf_radius([false; 4], 10.0, 0.0, true);
        assert_eq!(
            (
                right.top_left,
                right.top_right,
                right.bottom_right,
                right.bottom_left
            ),
            (10.0, 0.0, 10.0, 0.0)
        );
        let left = leaf_radius([false; 4], 10.0, 0.0, false);
        assert_eq!(
            (
                left.top_left,
                left.top_right,
                left.bottom_right,
                left.bottom_left
            ),
            (0.0, 10.0, 0.0, 10.0)
        );
        // The top side is flush: leaf-right loses the top-left round and
        // leaf-left loses the top-right one.
        assert_eq!(leaf_radius([true, false, false, false], 10.0, 0.0, true).top_left, 0.0);
        assert_eq!(
            leaf_radius([true, false, false, false], 10.0, 0.0, false).top_right,
            0.0
        );
        // Floating: that same corner rounds to the edge radius.
        assert_eq!(
            leaf_radius([true, false, false, false], 10.0, 6.0, true).top_left,
            6.0
        );
    }

    /// A bar is docked unless `panel.gap` says otherwise, and the floating
    /// radius falls back through the screen-corner radius to the section one.
    #[test]
    fn floating_bar_geometry_defaults_to_docked() {
        let cfg = serde_json::from_str::<config::Config>(
            r#"{"panel":{"sections":[{"name":"top","sensors":[]}]}}"#,
        )
        .unwrap();
        assert_eq!(panel_gap(&cfg), 0);
        assert_eq!(floating_radius(&cfg), 0.0);

        let cfg = serde_json::from_str::<config::Config>(
            r#"{"panel":{"gap":8,"floating_radius":6,"sections":[{"name":"top","sensors":[]}]}}"#,
        )
        .unwrap();
        assert_eq!(panel_gap(&cfg), 8);
        assert_eq!(floating_radius(&cfg), 6.0);

        // With no explicit radius the rounded screen corners decide.
        let cfg = serde_json::from_str::<config::Config>(
            r##"{"panel":{"gap":8,"screen_corners":{"enable":true,"color":"#000000","radius":14},
                "sections":[{"name":"top","sensors":[]}]}}"##,
        )
        .unwrap();
        assert_eq!(floating_radius(&cfg), 14.0);
    }

    /// A floating bar keeps its ends off the screen too: the surface the
    /// compositor centres is narrower by the gap on both sides, and the
    /// cursor-origin helper follows it — except in mirror mode, whose
    /// width must stay `Fill`.
    #[test]
    fn floating_bar_insets_the_ends() {
        let cfg = serde_json::from_str::<config::Config>(
            r#"{"panel":{"gap":10,"sections":[{"name":"top","sensors":[]}]}}"#,
        )
        .unwrap();
        assert_eq!(
            panel_size(&cfg, 1920, Some("top")).width,
            iced_exwlshell::settings::Extent::px(1900)
        );
        assert_eq!(
            panel_inset(&cfg, panel_anchor_for(&cfg, Some("top"))),
            (10, 10),
            "a top bar stands off the top and both ends"
        );
        assert_eq!(
            panel_inset(&cfg, panel_anchor_for(&cfg, Some("left"))),
            (10, 10),
            "a side bar stands off its side and both ends"
        );

        let mut mirrored = cfg.clone();
        mirrored.panel.output = Some("all".to_string());
        assert_eq!(
            panel_size(&mirrored, 1920, Some("top")).width,
            iced_exwlshell::settings::Extent::Fill
        );
        assert_eq!(
            panel_inset(&mirrored, panel_anchor_for(&mirrored, Some("top"))),
            (0, 10),
            "mirror mode spans whatever output it lands on"
        );

        // Docked: nothing moves, and the width is exactly the screen.
        let docked = serde_json::from_str::<config::Config>(
            r#"{"panel":{"sections":[{"name":"top","sensors":[]}]}}"#,
        )
        .unwrap();
        assert_eq!(
            panel_size(&docked, 1920, Some("top")).width,
            iced_exwlshell::settings::Extent::px(1920)
        );
        assert_eq!(
            panel_inset(&docked, panel_anchor_for(&docked, Some("top"))),
            (0, 0)
        );
    }

    /// The per-surface geometry helper recomputes size, anchor, zone and
    /// margin from the shared config for any panel: gap/thickness and the
    /// section-layout fallback reach secondary panels too.
    #[test]
    fn surface_geometry_follows_shared_and_fallback_settings() {
        let cfg = |gap: u32, thickness: u32, layout: &str| {
            serde_json::from_str::<config::Config>(&format!(
                r#"{{"panel":{{"gap":{gap},"thickness":{thickness},"section_layout":"{layout}","sections":[]}}}}"#
            ))
            .unwrap()
        };
        let horizontal = cfg(0, 26, "horizontal");
        let floated = cfg(10, 30, "horizontal");
        let docked = surface_geometry(&horizontal, 1920, None);
        let floated_geom = surface_geometry(&floated, 1920, None);
        assert_eq!(docked.zone, 26);
        assert_eq!(floated_geom.zone, 30);
        assert_eq!((docked.margin.top, docked.margin.left), (0, 0));
        assert_eq!((floated_geom.margin.top, floated_geom.margin.left), (10, 0));
        assert_eq!(
            floated_geom.size.width,
            iced_exwlshell::settings::Extent::px(1900)
        );

        let vertical = cfg(10, 30, "vertical");
        let side = surface_geometry(&vertical, 1920, None);
        assert_eq!(side.size.width, iced_exwlshell::settings::Extent::px(30));
        assert!(side.anchor.contains(Anchor::Left));
        assert_eq!((side.margin.left, side.margin.top), (10, 10));
        // An explicit bottom anchor on the same global settings stays horizontal.
        let bottom = surface_geometry(&vertical, 1920, Some("bottom"));
        assert_eq!(bottom.anchor, Anchor::Bottom);
        assert_eq!(bottom.margin.bottom, 10);
        assert_eq!(bottom.margin.top, 0);
    }

    /// The zone handed to the compositor is the thickness alone; the gap
    /// rides the margin (which the compositor sums in), and the margin
    /// marks only the sides the bar stands off. A top bar never gets a
    /// bottom margin, or the gap would be counted twice and leave dead
    /// space between the bar and the windows.
    #[test]
    fn floating_gap_rides_the_margin_never_the_zone() {
        let cfg = serde_json::from_str::<config::Config>(
            r#"{"panel":{"gap":10,"thickness":26,"anchor":"top","sections":[{"name":"top","sensors":[]}]}}"#,
        )
        .unwrap();
        assert_eq!(panel_thickness(&cfg), 26);
        assert_eq!(panel_reserved_strip(&cfg), 36);
        let sides = |anchor: &str| {
            let m = panel_margin(&cfg, Some(anchor));
            (m.top, m.right, m.bottom, m.left)
        };
        assert_eq!(sides("top"), (10, 0, 0, 0));
        assert_eq!(sides("bottom"), (0, 0, 10, 0));
        // A side bar stands off its side plus both ends, never the far side.
        assert_eq!(sides("left"), (10, 0, 10, 10));
        assert_eq!(sides("right"), (10, 10, 10, 0));

        // Docked: no margin at all, and the strip is just the surface.
        let docked = serde_json::from_str::<config::Config>(
            r#"{"panel":{"thickness":26,"anchor":"top","sections":[{"name":"top","sensors":[]}]}}"#,
        )
        .unwrap();
        assert_eq!(panel_reserved_strip(&docked), 26);
        let m = panel_margin(&docked, Some("top"));
        assert_eq!((m.top, m.right, m.bottom, m.left), (0, 0, 0, 0));
    }

    /// The content inset is a config value now, so the two setup sliders
    /// drive both the view and the icon fit.
    #[test]
    fn section_padding_comes_from_the_config() {
        let mut cfg = serde_json::from_str::<config::Config>(
            r#"{"panel":{"font_size":11,"sections":[{"name":"top","sensors":[]}]},
                "panels":[{"anchor":"top","sections":["top"]}]}"#,
        )
        .expect("test config");
        cfg.panel.section_defaults = Some(config::SectionDefaults {
            content_padding: Some(8),
            content_padding_narrow: Some(1),
            ..Default::default()
        });
        assert_eq!(section_icon_room(&cfg, 11)[0].pad, 8);
        cfg.panels
            .as_mut()
            .and_then(|panels| panels.first_mut())
            .expect("one panel")
            .anchor = Some("left".to_string());
        assert_eq!(section_icon_room(&cfg, 11)[0].pad, 1);
    }

    /// A stacked title shrinks icons only on a horizontal panel; a
    /// vertical panel's title runs along its length, and a hidden title
    /// consumes nothing at all. A side bar also gets the narrow inset.
    #[test]
    fn icon_room_follows_the_panel_axis() {
        let config = |panels: &str, section_title: bool| {
            serde_json::from_str::<config::Config>(&format!(
                r#"{{"panel":{{"font_size":11,"section_title":{section_title},"sections":[
                    {{"name":"apps","layout":"vertical","sensors":[]}},
                    {{"name":"top","layout":"horizontal","sensors":[]}}
                ]}},"panels":{panels}}}"#
            ))
            .expect("test config")
        };
        let room = |title_extra, pad| IconRoom { title_extra, pad };

        // Vertical section on a horizontal panel with a visible title:
        // font 11 + 2 + 2 × SECTION_CONTENT_PAD (4) = 21.
        assert_eq!(
            section_icon_room(&config(r#"[{"anchor":"top","sections":["apps"]}]"#, true), 11),
            vec![room(21, 4), room(0, 4)]
        );
        // The same section on a vertical panel: no title cost and the
        // narrow side-bar inset.
        assert_eq!(
            section_icon_room(&config(r#"[{"anchor":"left","sections":["apps"]}]"#, true), 11),
            vec![room(0, 2), room(0, 4)]
        );
        // Hidden titles cost nothing anywhere.
        assert_eq!(
            section_icon_room(&config(r#"[{"anchor":"top","sections":["apps"]}]"#, false), 11),
            vec![room(0, 4), room(0, 4)]
        );
        // A horizontal section's title leads the row (length axis).
        assert_eq!(
            section_icon_room(&config(r#"[{"anchor":"top","sections":["top"]}]"#, true), 11),
            vec![room(0, 4), room(0, 4)]
        );
        // Shown on both: the horizontal panel's room wins.
        assert_eq!(
            section_icon_room(
                &config(
                    r#"[{"anchor":"top","sections":["apps"]},{"anchor":"left","sections":["apps"]}]"#,
                    true
                ),
                11
            ),
            vec![room(21, 4), room(0, 4)]
        );
    }
}
