//! The popup menus: the tray app menu (dbusmenu rows) and the
//! taskbar window menu, plus the row metrics they share.

use crate::dbusmenu;
use crate::text_width;
use crate::{corner_radius, panel_font, popup_style, styled_box, DEFAULT_FONT_SIZE, TrayMenu};
use crate::{Message, Panel};
use iced::font::Font;
use iced::widget::container::Style as ContainerStyle;
use iced::widget::{container, text, Column, MouseArea, Space};
use iced::{Alignment, Background, Color, Element, Length};
use iced_exwlshell::reexport::{Anchor, Margin};
/// Padding around the entry list (all four sides).
pub(crate) const MENU_PAD: u32 = 6;

/// Indent per submenu level (rows and the width estimate agree on it).
pub(crate) const MENU_INDENT: u32 = 14;

/// Width bounds: a one-item menu stays grabbable, a long label does
/// not take half the screen (it gets clipped instead).
pub(crate) const MENU_MIN_W: u32 = 120;

pub(crate) const MENU_MAX_W: u32 = 420;

/// Rows a tray menu shows at once; the rest scrolls by wheel. The load
/// path may lower this further to fit the output height.
pub(crate) const MENU_MAX_ROWS: usize = 20;

/// Vertical rhythm of one menu row: the text line (~1.2× the font)
/// plus a little air, so centered rows never clip at any font size.
pub(crate) fn menu_row_h(font_size: u32) -> u32 {
    font_size + font_size / 2 + 4
}

/// Height of the top/bottom scroll-arrow band in a tray menu.
pub(crate) fn menu_arrow_h(font_size: u32) -> u32 {
    (font_size + 4).max(14)
}

/// Surface size for `entries`: the height is exact (one `menu_row_h`
/// per row plus padding — nothing clips, every row stays hit-exact);
/// the width measures the widest label with the same shaper iced
/// renders with (`text_width::widest`), adds the deepest indent and
/// the horizontal margins on both sides — two `MENU_PAD` layers per
/// side (the list container's and each row's own) — and is clamped so
/// a one-item menu is still grabbable and a long label does not take
/// half the screen.
pub(crate) fn menu_size(
    entries: &[dbusmenu::MenuEntry],
    font: &Font,
    font_size: u32,
) -> (u32, u32) {
    let patterns: Vec<String> = entries
        .iter()
        .map(|e| format!("{}{}", dbusmenu::toggle_glyph(e), e.label))
        .collect();
    let text_w = u32::from(text_width::widest(font, font_size, &patterns));
    let max_depth = entries.iter().map(|e| e.depth).max().unwrap_or(0);
    let w = text_w
        .saturating_add(max_depth * MENU_INDENT)
        .saturating_add(4 * MENU_PAD)
        .clamp(MENU_MIN_W, MENU_MAX_W);
    let h = entries.len() as u32 * menu_row_h(font_size) + 2 * MENU_PAD;
    (w, h)
}

/// Surface size for a tray menu that shows at most `visible` rows: the
/// width still measures every label (a scrolled row must not re-wrap or
/// jump), the height only the rows actually drawn. The remaining rows
/// are reached by the wheel offset.
pub(crate) fn menu_size_shown(
    entries: &[dbusmenu::MenuEntry],
    font: &Font,
    font_size: u32,
    visible: usize,
    arrows: bool,
) -> (u32, u32) {
    let (w, _) = menu_size(entries, font, font_size);
    let rows = visible.min(entries.len()) as u32;
    let arrows_h = if arrows { 2 * menu_arrow_h(font_size) } else { 0 };
    let h = rows
        .saturating_mul(menu_row_h(font_size))
        .saturating_add(arrows_h)
        .saturating_add(2 * MENU_PAD);
    (w, h)
}

/// Cut every label to its row budget inside the finished surface width `w`
/// (the deepest indent narrows the text area of its own row, and the
/// budget keeps both `MENU_PAD` layers per side — the list container's
/// and the row's own — so a cut label ends with the same margin as a
/// short one): the toggle glyph measures with the label, so it is fitted
/// too and then stripped back off. Runs once when the menu loads —
/// [`tray_menu_view`] renders the result on a single line, so a too-long
/// label ends with an ellipsis instead of spilling over the next row.
pub(crate) fn fit_menu_labels(
    entries: &mut [dbusmenu::MenuEntry],
    w: u32,
    font: &Font,
    font_size: u32,
) {
    let jobs: Vec<(String, u32)> = entries
        .iter()
        .map(|e| {
            (
                format!("{}{}", dbusmenu::toggle_glyph(e), e.label),
                w.saturating_sub(4 * MENU_PAD + e.depth * MENU_INDENT),
            )
        })
        .collect();
    for (entry, fitted) in entries
        .iter_mut()
        .zip(text_width::fit(font, font_size, &jobs))
    {
        let glyph = dbusmenu::toggle_glyph(entry);
        entry.label = fitted.strip_prefix(glyph).unwrap_or_default().to_string();
    }
}

/// Anchor + edge margins for the menu at the output-relative point
/// (x, y): it opens right/down from the cursor — the natural quadrant
/// under a top/left bar — and flips to the opposite side when the
/// surface would leave the output, with the flipped edge **clamped to
/// the output**: a menu that doesn't fit on that side is cut at the
/// output edge instead of being pinned at the cursor and leaving the
/// screen (the 116-row Cachy-Update menu used to open with its base at
/// the top bar and ~2300 px of it above the screen). Cursor-driven
/// callers pin the surface to the bar's own output via
/// [`popup_output_option`], since `OutputOption::LastOutput` lands on
/// another output once a second monitor joins.
pub(crate) fn menu_placement(x: i32, y: i32, w: u32, h: u32, sw: i32, sh: i32) -> (Anchor, Margin) {
    let (w, h) = (w as i32, h as i32);
    // Fits: anchored at the point. Overflows: the far edge sticks to the
    // output and the surface ends at the point — unless that would push
    // the near edge off-screen, in which case the surface sits flush
    // with the output edge (cut, not lost).
    let (anchor_h, left, right) = if x + w <= sw {
        (Anchor::Left, x, 0)
    } else {
        (Anchor::Right, 0, (sw - x).clamp(0, (sw - w).max(0)))
    };
    let (anchor_v, top, bottom) = if y + h <= sh {
        (Anchor::Top, y, 0)
    } else {
        (Anchor::Bottom, 0, (sh - y).clamp(0, (sh - h).max(0)))
    };
    (
        anchor_h | anchor_v,
        Margin {
            top,
            right,
            bottom,
            left,
        },
    )
}

/// The tray menu surface: one row per entry inside the styled box
/// (shared with the sensors and the notification cards), the whole list
/// wrapped in a MouseArea whose exit dismisses the menu (the approved
/// auto-close). Clickable rows carry their own MouseArea — press reports
/// the entry, enter/leave drive the hover style.
pub(crate) fn tray_menu_view(panel: &Panel) -> Element<'_, Message> {
    let Some((_, menu)) = panel.tray_menu.as_ref() else {
        // The window id exists only together with its state.
        return container(text(""))
            .width(Length::Fill)
            .height(Length::Fill)
            .into();
    };
    tray_menu_view_with(panel, menu)
}

/// The menu view for a given state: a closing popup's ghost owns the
/// menu data after the live state has been cleared.
pub(crate) fn tray_menu_view_with<'a>(
    panel: &'a Panel,
    menu: &'a TrayMenu,
) -> Element<'a, Message> {
    let st = popup_style(&panel.config, panel.palette.as_ref());
    let font = panel_font(&panel.config);
    let font_size = panel.config.panel.font_size.unwrap_or(DEFAULT_FONT_SIZE);
    let row_h = menu_row_h(font_size) as f32;
    let dim = Color::from_rgba(st.text.r, st.text.g, st.text.b, 0.45);
    // The configured hover colors equal the base ones — a color swap on
    // hover would be invisible, so the feedback is an underline bar under
    // the label (plus a hand pointer on the row itself).
    let underline_hover = st.text_hover == st.text && st.bg_hover == st.bg;
    // The surface height is exact for the visible slice; the wheel moves
    // this offset and the remaining entries stay reachable instead of
    // the menu being clamped at the screen edge with its head cut off.
    let visible = menu.visible.max(1);
    let offset = menu.offset as usize;
    let scrollable = menu.entries.len() > visible;
    let arrow_h = menu_arrow_h(font_size) as f32;
    let arrow = |up: bool, visible: bool| -> Element<'_, Message> {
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
                    .color(st.text)
                    .font(font),
            )
            .width(Length::Fill)
            .height(Length::Fixed(arrow_h))
            .center_x(Length::Fill)
            .align_y(Alignment::Center),
        )
        .on_press(Message::TrayMenuArrow(up))
        .interaction(iced::mouse::Interaction::Pointer)
        .into()
    };
    let top_visible = scrollable && offset > 0;
    let bottom_visible = scrollable && offset + visible < menu.entries.len();
    let mut list: Column<'_, Message> = Column::new();
    if scrollable {
        list = list.push(arrow(true, top_visible));
    }
    for entry in menu.entries.iter().skip(offset).take(visible) {
        let padding = iced::Padding {
            top: 0.0,
            right: MENU_PAD as f32,
            bottom: 0.0,
            left: (MENU_PAD + entry.depth * MENU_INDENT) as f32,
        };
        let row: Element<'_, Message> = match entry.kind {
            dbusmenu::EntryKind::Separator => {
                container(container(Space::new().width(Length::Fill).height(1)).style(
                    move |_theme| ContainerStyle {
                        background: Some(Background::Color(st.border)),
                        ..ContainerStyle::default()
                    },
                ))
                .width(Length::Fill)
                .height(Length::Fixed(row_h))
                .align_y(Alignment::Center)
                .padding(padding)
                .into()
            }
            // A submenu header is a section label, never a target.
            dbusmenu::EntryKind::Header => container(
                text(&entry.label)
                    .size(font_size)
                    .color(st.text)
                    .font(font)
                    .width(Length::Fill)
                    .wrapping(iced::widget::text::Wrapping::None),
            )
            .width(Length::Fill)
            .height(Length::Fixed(row_h))
            .align_y(Alignment::Center)
            .padding(padding)
            .into(),
            dbusmenu::EntryKind::Item => {
                let hovered = entry.enabled && panel.tray_menu_hover == Some(entry.id);
                let fg = if !entry.enabled {
                    dim
                } else if hovered {
                    st.text_hover
                } else {
                    st.text
                };
                let label = text(format!("{}{}", dbusmenu::toggle_glyph(entry), entry.label))
                    .size(font_size)
                    .color(fg)
                    .font(font)
                    .wrapping(iced::widget::text::Wrapping::None);
                // In underline mode the column shrinks to the label and the
                // bar fills it — the text's exact width without measuring,
                // and the bar is laid out even while transparent (only its
                // color changes on hover), so nothing jumps.
                let inner: Element<'_, Message> = if underline_hover {
                    Column::new()
                        .push(label.width(Length::Shrink))
                        .push(
                            container(Space::new().width(Length::Fill).height(Length::Fixed(2.0)))
                                .style(move |_theme| ContainerStyle {
                                    background: hovered.then_some(Background::Color(fg)),
                                    ..ContainerStyle::default()
                                }),
                        )
                        .spacing(1)
                        .into()
                } else {
                    label.width(Length::Fill).into()
                };
                let body = container(inner)
                    .width(Length::Fill)
                    .height(Length::Fixed(row_h))
                    .align_y(Alignment::Center)
                    .padding(padding);
                let styled = if hovered {
                    body.style(move |_theme| ContainerStyle {
                        background: Some(Background::Color(st.bg_hover)),
                        ..ContainerStyle::default()
                    })
                } else {
                    body.style(move |_theme| ContainerStyle::default())
                };
                if entry.enabled {
                    MouseArea::new(styled)
                        .on_press(Message::TrayMenuClicked(entry.id))
                        .on_enter(Message::TrayMenuEnter(entry.id))
                        .on_exit(Message::TrayMenuLeave(entry.id))
                        .interaction(iced::mouse::Interaction::Pointer)
                        .into()
                } else {
                    styled.into()
                }
            }
        };
        list = list.push(row);
    }
    if scrollable {
        list = list.push(arrow(false, bottom_visible));
    }
    let surface = styled_box(
        container(list)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(iced::Padding::from(MENU_PAD as f32))
            .into(),
        Some(st.bg),
        Some(st.border),
        st.border_width.min(u16::MAX as u32) as u16,
        st.border_radius.min(u16::MAX as u32) as u16,
        &st.border_type,
        [false, false, false, false],
        0.0,
        // The list carries the padding; the box only draws its border.
        iced::Padding::ZERO,
        Length::Fill,
        Length::Fill,
    );
    MouseArea::new(surface)
        .on_exit(Message::TrayMenuClosed)
        .on_scroll(move |delta| match delta {
            iced::mouse::ScrollDelta::Pixels { y, .. } if y != 0.0 => {
                Message::TrayMenuScrolled(y)
            }
            _ => Message::TrayMenuScrolled(0.0),
        })
        .into()
}

/// One row of the taskbar's right-click menu: the three window actions
/// on top, then the workspace targets.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum TaskbarRow {
    Action(crate::window_menu::Action),
    Workspace(u32),
}

/// Every row, top to bottom, with its label for the given actions.
fn taskbar_rows_for(actions: &[crate::window_menu::Action]) -> Vec<(TaskbarRow, String)> {
    actions
        .iter()
        .map(|action| (TaskbarRow::Action(*action), action.label().to_string()))
        .chain((1..=9).map(|n| (TaskbarRow::Workspace(n), n.to_string())))
        .collect()
}

/// Every row on the running compositor (Sticky is Hyprland-only).
fn taskbar_rows() -> Vec<(TaskbarRow, String)> {
    taskbar_rows_for(&crate::window_menu::Action::available())
}

/// Surface size for the taskbar menu with the given actions: one
/// `menu_row_h` row per action and workspace row, width from the widest
/// label — exact, so every row stays hit-exact.
fn taskbar_menu_size_for(
    font: &Font,
    font_size: u32,
    actions: &[crate::window_menu::Action],
) -> (u32, u32) {
    let rows = taskbar_rows_for(actions);
    let labels: Vec<String> = rows.iter().map(|(_, label)| label.clone()).collect();
    let text_w = u32::from(text_width::widest(font, font_size, &labels));
    // A couple of px of slack: the shaper and the renderer disagree by a
    // hinting pixel, and a clipped "Sticky" looks broken.
    let w = text_w.saturating_add(2 * MENU_PAD + 4).max(48);
    let h = (rows.len() as u32)
        .saturating_mul(menu_row_h(font_size))
        .saturating_add(2 * MENU_PAD);
    (w, h)
}

/// [`taskbar_menu_size_for`] with the actions the running compositor
/// supports.
pub(crate) fn taskbar_menu_size(font: &Font, font_size: u32) -> (u32, u32) {
    taskbar_menu_size_for(font, font_size, &crate::window_menu::Action::available())
}

/// The taskbar's window menu: close/float/sticky on top, then workspace
/// rows 1..9, the hovered one highlighted. A press runs its action on
/// the menu's window and closes the menu, and leaving the surface closes
/// without acting (same exit rule as the tray menu).
pub(crate) fn taskbar_menu_view(panel: &Panel) -> Element<'_, Message> {
    if panel.taskbar_menu.is_none() {
        // The window id exists only together with its state.
        return container(text(""))
            .width(Length::Fill)
            .height(Length::Fill)
            .into();
    }
    taskbar_menu_view_with(panel)
}

/// The menu view for a closing ghost: the rows come from the taskbar,
/// not from the (already taken) menu state.
pub(crate) fn taskbar_menu_view_with(panel: &Panel) -> Element<'_, Message> {
    let st = popup_style(&panel.config, panel.palette.as_ref());
    let font = panel_font(&panel.config);
    let font_size = panel.config.panel.font_size.unwrap_or(DEFAULT_FONT_SIZE);
    let row_h = menu_row_h(font_size);
    // A hover row rounds at most to half its own height.
    let radius = (st.border_radius as f32).min(row_h as f32 / 2.0);
    let rows = taskbar_rows();
    let last = rows.len() - 1;
    let mut list: Column<'_, Message> = Column::new();
    for (index, (row, label)) in rows.into_iter().enumerate() {
        // The hover fill follows the menu's own corners: the top row
        // rounds up, the last rounds down, the middle rows meet their
        // neighbours square (`corner_radius`: touching sides are flat).
        let touch = [index > 0, false, index < last, false];
        let cell = container(text(label).size(font_size).color(st.text).font(font))
            .width(Length::Fill)
            .height(Length::Fixed(row_h as f32))
            .center_x(Length::Fill)
            .align_y(Alignment::Center)
            .style(move |_theme| ContainerStyle {
                background: (panel.taskbar_menu_hover == Some(row))
                    .then_some(Background::Color(st.bg_hover)),
                border: iced::Border {
                    radius: corner_radius(touch, radius, 0.0),
                    ..Default::default()
                },
                ..ContainerStyle::default()
            });
        let press = match row {
            TaskbarRow::Action(action) => Message::TaskbarMenuAction(action),
            TaskbarRow::Workspace(workspace) => Message::TaskbarMenuWs(workspace),
        };
        list = list.push(
            MouseArea::new(cell)
                .on_press(press)
                .on_enter(Message::TaskbarMenuHover(Some(row)))
                // The exit names its row: a stale one (arriving after
                // the next row's enter) must not clear the new hover.
                .on_exit(Message::TaskbarMenuLeft(row))
                .interaction(iced::mouse::Interaction::Pointer),
        );
    }
    let surface = styled_box(
        container(list)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(iced::Padding::from(MENU_PAD as f32))
            .into(),
        Some(st.bg),
        Some(st.border),
        st.border_width.min(u16::MAX as u32) as u16,
        st.border_radius.min(u16::MAX as u32) as u16,
        &st.border_type,
        [false, false, false, false],
        0.0,
        // The list carries the padding; the box only draws its border.
        iced::Padding::ZERO,
        Length::Fill,
        Length::Fill,
    );
    MouseArea::new(surface)
        .on_exit(Message::TaskbarMenuClosed)
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The height is exact (rows × row height + padding — the surface
    /// must match the view pixel for pixel) and the width honours the
    /// minimum/maximum bounds whatever the labels are.
    #[test]
    fn menu_size_is_exact_and_width_stays_in_bounds() {
        let font = Font::with_name("Noto Sans");
        let entry = |depth: u32, label: &str| dbusmenu::MenuEntry {
            id: 1,
            label: label.to_string(),
            enabled: true,
            toggle: 0,
            depth,
            kind: dbusmenu::EntryKind::Item,
        };
        let rows = vec![entry(0, "one"), entry(1, "two"), entry(2, "three")];
        let (_, h) = menu_size(&rows, &font, 14);
        assert_eq!(h, 3 * menu_row_h(14) + 2 * MENU_PAD);
        // A tiny menu never shrinks below the minimum…
        let (w, _) = menu_size(&[entry(0, "x")], &font, 14);
        assert_eq!(w, MENU_MIN_W);
        // …nor a huge label past the maximum.
        let (w, _) = menu_size(&[entry(0, &"l".repeat(400))], &font, 14);
        assert_eq!(w, MENU_MAX_W);
    }
    /// The shown-rows size keeps the full-width measurement but caps the
    /// height: scrolled rows cannot change the surface width, and the
    /// first rows are never cut off by an over-tall surface.
    #[test]
    fn menu_size_shown_caps_height_but_not_width() {
        let font = Font::with_name("Noto Sans");
        let entries: Vec<dbusmenu::MenuEntry> = (0..5)
            .map(|n| dbusmenu::MenuEntry {
                id: n,
                label: format!("row {n} with a label"),
                enabled: true,
                toggle: 0,
                depth: 0,
                kind: dbusmenu::EntryKind::Item,
            })
            .collect();
        let (w_all, h_all) = menu_size(&entries, &font, 14);
        let (w_cap, h_cap) = menu_size_shown(&entries, &font, 14, 2, false);
        assert_eq!(w_cap, w_all);
        assert_eq!(h_cap, 2 * menu_row_h(14) + 2 * MENU_PAD);
        assert!(h_cap < h_all);
        // Asking for more rows than exist still sizes the real list.
        let (_, h_all_again) = menu_size_shown(&entries, &font, 14, 99, false);
        assert_eq!(h_all_again, h_all);
        // Scrollable menus reserve both arrow bands.
        let (_, h_arrows) = menu_size_shown(&entries, &font, 14, 2, true);
        assert_eq!(h_arrows, h_cap + 2 * menu_arrow_h(14));
    }

    /// Labels are cut to their row budget inside the finished surface (the
    /// toggle glyph measures with them and comes back stripped off), while
    /// short labels pass through untouched.
    #[test]
    fn fit_menu_labels_cuts_long_and_keeps_short_labels() {
        let font = Font::with_name("Noto Sans");
        let entry = |label: &str, toggle: i32| dbusmenu::MenuEntry {
            id: 1,
            label: label.to_string(),
            enabled: true,
            toggle,
            depth: 0,
            kind: dbusmenu::EntryKind::Item,
        };
        // The narrowest legal surface: the long label cannot fit it.
        let w = MENU_MIN_W;
        let mut rows = vec![entry("Short", 0), entry(&"L".repeat(400), 1)];
        fit_menu_labels(&mut rows, w, &font, 12);
        assert_eq!(rows[0].label, "Short");
        assert!(rows[1].label.ends_with('…'), "{}", rows[1].label);
        // The drawn string (glyph included) measures within the budget,
        // which carries both MENU_PAD layers per side (list + row).
        let drawn = format!("{}{}", dbusmenu::toggle_glyph(&rows[1]), rows[1].label);
        let budget = w - 4 * MENU_PAD;
        assert!(text_width::widest(&font, 12, &[drawn]) <= budget as u16);
    }
    /// In the unclamped middle of the range, depth costs exactly
    /// `MENU_INDENT` per level (the rows' indent and the estimate agree).
    #[test]
    fn menu_size_prices_submenus_by_indent() {
        let font = Font::with_name("Noto Sans");
        let entry = |depth: u32| dbusmenu::MenuEntry {
            id: 1,
            label: "Clickable menu entry row".to_string(),
            enabled: true,
            toggle: 0,
            depth,
            kind: dbusmenu::EntryKind::Item,
        };
        let (flat, _) = menu_size(&[entry(0)], &font, 14);
        let (deep, _) = menu_size(&[entry(3)], &font, 14);
        // Both widths must sit in the unclamped middle for the diff to
        // be exact (guards against a pathological font measure).
        assert!(flat > MENU_MIN_W && deep < MENU_MAX_W, "{flat} / {deep}");
        assert_eq!(deep - flat, 3 * MENU_INDENT);
    }
    /// The taskbar menu is exactly nine workspace rows (1..9) plus the
    /// actions and pad layers; without Sticky (Niri) it loses one row,
    /// and it is never narrower than a hit-friendly minimum.
    #[test]
    fn taskbar_menu_size_prices_nine_workspace_rows() {
        use crate::window_menu::Action;
        let font = Font::with_name("Noto Sans");
        let (w, h) = taskbar_menu_size_for(&font, 14, &Action::ALL);
        assert_eq!(
            h,
            12 * menu_row_h(14) + 2 * MENU_PAD,
            "three actions + nine workspaces"
        );
        let no_sticky = [Action::Close, Action::Float];
        let (_, h_niri) = taskbar_menu_size_for(&font, 14, &no_sticky);
        assert_eq!(
            h_niri,
            11 * menu_row_h(14) + 2 * MENU_PAD,
            "two actions + nine workspaces without Sticky"
        );
        assert!(h_niri < h);
        assert_eq!(taskbar_rows_for(&no_sticky).len(), 11);
        assert_eq!(taskbar_rows_for(&Action::ALL).len(), 12);
        assert!(w >= 48, "the menu keeps a hit-friendly minimum, got {w}");
        let (w_big, h_big) = taskbar_menu_size_for(&font, 24, &Action::ALL);
        assert!(w_big >= w, "a bigger font never measures narrower");
        assert!(h_big > h, "a bigger font never measures shorter");
    }
    /// Down-right from the cursor; flips to the opposite edge when the
    /// surface would leave the output (margins never go negative).
    #[test]
    fn menu_placement_opens_down_right_and_flips_on_overflow() {
        let (anchor, m) = menu_placement(100, 50, 200, 100, 1920, 1080);
        assert_eq!(anchor, Anchor::Left | Anchor::Top);
        assert_eq!((m.left, m.top, m.right, m.bottom), (100, 50, 0, 0));

        // Near the right edge → the menu opens to the cursor's left…
        let (anchor, m) = menu_placement(1850, 50, 200, 100, 1920, 1080);
        assert_eq!(anchor, Anchor::Right | Anchor::Top);
        assert_eq!((m.right, m.left), (1920 - 1850, 0));

        // …near the bottom → above it; an oversized surface is cut at
        // the output edge (flush with the bottom-right corner), not
        // pinned at the cursor.
        let (anchor, m) = menu_placement(100, 1050, 200, 100, 1920, 1080);
        assert_eq!(anchor, Anchor::Left | Anchor::Bottom);
        assert_eq!((m.bottom, m.top), (1080 - 1050, 0));

        let (anchor, m) = menu_placement(10, 10, 4000, 4000, 1920, 1080);
        assert_eq!(anchor, Anchor::Right | Anchor::Bottom);
        assert_eq!((m.right, m.bottom), (0, 0));

        // Regression: the 116-row Cachy-Update menu under a top bar (at
        // = the tray icon, h ≈ 2332 px) used to open with its base at
        // the cursor and 2300 px above the screen — only a sliver at
        // the bar was visible. It now hangs from the right edge and is
        // cut at the screen bottom.
        let (anchor, m) = menu_placement(1700, 14, 240, 2332, 1920, 1080);
        assert_eq!(anchor, Anchor::Right | Anchor::Bottom);
        assert_eq!((m.right, m.bottom), (1920 - 1700, 0));

        // Mid-screen cursor: a menu too tall to open downward flips up
        // and stays fully visible (clamped to the top edge, not to the
        // cursor).
        let (anchor, m) = menu_placement(100, 500, 200, 600, 1920, 1080);
        assert_eq!(anchor, Anchor::Left | Anchor::Bottom);
        assert_eq!((m.bottom, m.top), (1080 - 600, 0));
    }
}
