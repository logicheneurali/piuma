//! The "shut down in…" picker: one row per preset delay, opened by the
//! power menu's last row. Picking a delay arms an in-memory timer; when
//! it expires Piuma spawns `systemctl poweroff` itself — the same call
//! its Shut down row makes, so no root and no external scripts.
//!
//! shortcut: the timer lives only in memory, a Piuma restart drops a
//! pending shutdown; move it to a state file if that ever hurts.

use std::time::{Duration, SystemTime};

use iced::widget::{button, container, text, Column};
use iced::{Background, Color, Element, Length};
use iced_exwlshell::reexport::{
    Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption,
};
use iced_exwlshell::settings::LayerSize;

use crate::menus::menu_row_h;
use crate::text_util::panel_font;
use crate::{popup_style, text_width, Command, Message, Panel};

/// The offered delays, in minutes.
pub(crate) const PRESETS: [u32; 6] = [5, 10, 15, 30, 60, 120];

/// Gap between two rows: tight, the picker is one block.
const GAP: u32 = 2;

/// The picker gives up after this, like the other menus.
const LINGER: Duration = Duration::from_secs(8);

fn label(minutes: u32) -> String {
    format!("{minutes} min")
}

/// The surface height: the rows plus the card padding and the gaps, so
/// the last row never touches the border.
fn menu_height(font_size: u32, padding: u32) -> u32 {
    let rows = PRESETS.len() as u32;
    2 * padding + rows * menu_row_h(font_size) + (rows - 1) * GAP
}

/// The surface width: the longest label plus the card padding and a
/// little breathing room — a compact picker, not the notification
/// popup's text width.
fn menu_width(panel: &Panel, style: &crate::PopupStyle, padding: u32) -> u32 {
    let font = panel_font(&panel.config);
    let labels: Vec<String> = PRESETS.iter().map(|&m| label(m)).collect();
    let text = u32::from(text_width::widest(&font, style.font_size, &labels));
    (text + 2 * padding + 24).clamp(140, 320)
}

/// Open the picker.
pub(crate) fn open(panel: &mut Panel) -> Command<Message> {
    if panel.delay_menu.is_some() {
        return Command::none();
    }
    let st = popup_style(&panel.config, panel.palette.as_ref());
    let padding = st.padding.max(10);
    let (id, open) = Message::layershell_open(NewLayerShellSettings {
        size: LayerSize::px(
            menu_width(panel, &st, padding),
            menu_height(st.font_size, padding),
        ),
        layer: Layer::Overlay,
        // Opposite anchors with a fixed size centre the surface.
        anchor: Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right,
        exclusive_zone: Some(-1),
        margin: None,
        keyboard_interactivity: KeyboardInteractivity::None,
        output_option: OutputOption::Active,
        events_transparent: false,
        namespace: Some("piuma-shutdown-delay".to_string()),
        blur_option: crate::glass_blur(&panel.config),
    });
    panel.delay_menu = Some((id, std::time::Instant::now()));
    open
}

pub(crate) fn close(panel: &mut Panel) -> Command<Message> {
    panel
        .delay_menu
        .take()
        .map(|(id, _)| iced::window::close(id))
        .unwrap_or_else(Command::none)
}

pub(crate) fn is_window(panel: &Panel, window: iced::window::Id) -> bool {
    panel.delay_menu.is_some_and(|(id, _)| id == window)
}

/// Close the picker once its linger elapsed.
pub(crate) fn sync(panel: &mut Panel) -> Command<Message> {
    if panel.delay_menu.is_some_and(|(_, opened)| {
        std::time::Instant::now().saturating_duration_since(opened) >= LINGER
    }) {
        return close(panel);
    }
    Command::none()
}

/// Whether the picker opened long enough ago that a bar click can close
/// it (the opening click also lands on the bar).
pub(crate) fn settled(panel: &Panel) -> bool {
    panel.delay_menu.is_some_and(|(_, opened)| {
        std::time::Instant::now().saturating_duration_since(opened)
            > Duration::from_millis(400)
    })
}

pub(crate) fn view(panel: &Panel) -> Element<'_, Message> {
    let st = popup_style(&panel.config, panel.palette.as_ref());
    let font = panel_font(&panel.config);
    let row_h = menu_row_h(st.font_size) as f32;
    let mut list = Column::new().spacing(GAP).width(Length::Fill);
    for minutes in PRESETS {
        list = list.push(
            button(
                text(label(minutes))
                    .size(st.font_size)
                    .font(font)
                    .color(st.text)
                    .width(Length::Fill)
                    .align_x(iced::Alignment::Center),
            )
            .on_press(Message::DelayShutdown(minutes))
            .height(Length::Fixed(row_h))
            .padding([0.0, st.padding.max(10) as f32])
            .width(Length::Fill)
            .style(move |_t, status| iced::widget::button::Style {
                background: Some(Background::Color(match status {
                    iced::widget::button::Status::Hovered => st.bg_hover,
                    iced::widget::button::Status::Pressed => Color {
                        a: 0.8,
                        ..st.bg_hover
                    },
                    _ => Color::TRANSPARENT,
                })),
                text_color: match status {
                    iced::widget::button::Status::Hovered => st.text_hover,
                    _ => st.text,
                },
                border: iced::Border {
                    radius: 8.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }),
        );
    }
    container(list)
        .padding(st.padding.max(10) as f32)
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

/// Arm the shutdown `minutes` from now, replacing any pending one.
pub(crate) fn schedule(panel: &mut Panel, minutes: u32) {
    panel.shutdown_at = Some(SystemTime::now() + Duration::from_secs(60 * u64::from(minutes)));
}

/// Drop the pending shutdown, if any.
pub(crate) fn cancel(panel: &mut Panel) {
    panel.shutdown_at = None;
}

/// Whole minutes left, rounded up; `None` while nothing is pending.
pub(crate) fn left_minutes(panel: &Panel) -> Option<u64> {
    panel
        .shutdown_at
        .map(|at| minutes_until(at, SystemTime::now()))
}

/// Whether the pending shutdown is due.
pub(crate) fn expired(panel: &Panel) -> bool {
    panel.shutdown_at.is_some_and(|at| SystemTime::now() >= at)
}

/// Whole minutes from `now` to `at`, rounded up; a past target is 0.
fn minutes_until(at: SystemTime, now: SystemTime) -> u64 {
    let left = at.duration_since(now).unwrap_or_default();
    left.as_secs().div_ceil(60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minutes_round_up_and_never_go_negative() {
        let now = SystemTime::UNIX_EPOCH;
        let at = |secs: u64| now + Duration::from_secs(secs);
        assert_eq!(minutes_until(at(5 * 60 + 1), now), 6);
        assert_eq!(minutes_until(at(60), now), 1);
        assert_eq!(minutes_until(at(0), now), 0);
        assert_eq!(minutes_until(now, at(1)), 0);
    }

    #[test]
    fn presets_are_positive_and_ordered() {
        assert!(PRESETS.windows(2).all(|pair| pair[0] < pair[1]));
    }
}
