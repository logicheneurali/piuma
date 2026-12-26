//! The tweaks menu: one toggle per `panel.tweaks` block, opened by the
//! `tweaks` sensor's click. A toggle is written straight back to
//! `piuma.json` and the bar applies it on the next tick; the menu stays
//! open so several can be flipped, and closes on leaving it, on a bar
//! click, or after its linger.

use iced::widget::{button, container, text, Column};
use iced::{Background, Color, Element, Length};
use iced_exwlshell::reexport::{
    Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption,
};
use iced_exwlshell::settings::LayerSize;
use std::time::{Duration, Instant};

use crate::menus::menu_row_h;
use crate::text_util::panel_font;
use crate::{popup_style, text_width, tweaks, Command, Message, Panel};

/// Gap between two rows.
const GAP: u32 = 2;

/// The menu gives up after this, like the theme picker.
const LINGER: Duration = Duration::from_secs(20);

/// The row's text: a check on the enabled tweaks and the same two cells
/// of blank when off, so every label lines up.
fn label(tweak: tweaks::Tweak, on: bool) -> String {
    format!("{}{}", if on { "✓ " } else { "  " }, tweak.label())
}

fn menu_height(font_size: u32, padding: u32) -> u32 {
    let rows = tweaks::available().len() as u32;
    2 * padding + rows * menu_row_h(font_size) + rows.saturating_sub(1) * GAP
}

fn menu_width(panel: &Panel, style: &crate::PopupStyle, padding: u32) -> u32 {
    let font = panel_font(&panel.config);
    // Measured on the widest state the check mark gives, so a toggle
    // never re-sizes the surface under the pointer.
    let labels: Vec<String> = tweaks::available()
        .iter()
        .map(|tweak| label(*tweak, true))
        .collect();
    let text = u32::from(text_width::widest(&font, style.font_size, &labels));
    (text + 2 * padding + 32).clamp(180, 340)
}

/// Open the menu, or close it when the sensor is clicked again.
pub(crate) fn open(panel: &mut Panel) -> Command<Message> {
    if panel.tweaks_menu.is_some() {
        return close(panel);
    }
    let st = popup_style(&panel.config, panel.palette.as_ref());
    let padding = st.padding.max(10);
    let (id, open) = Message::layershell_open(NewLayerShellSettings {
        size: LayerSize::px(
            menu_width(panel, &st, padding),
            menu_height(st.font_size, padding),
        ),
        layer: Layer::Overlay,
        anchor: Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right,
        exclusive_zone: Some(-1),
        margin: None,
        keyboard_interactivity: KeyboardInteractivity::None,
        output_option: OutputOption::Active,
        events_transparent: false,
        namespace: Some("piuma-tweaks".to_string()),
        blur_option: crate::glass_blur(&panel.config),
    });
    panel.tweaks_menu = Some((id, Instant::now()));
    open
}

pub(crate) fn close(panel: &mut Panel) -> Command<Message> {
    panel
        .tweaks_menu
        .take()
        .map(|(id, _)| iced::window::close(id))
        .unwrap_or_else(Command::none)
}

pub(crate) fn is_window(panel: &Panel, window: iced::window::Id) -> bool {
    panel.tweaks_menu.is_some_and(|(id, _)| id == window)
}

/// Close the menu once its linger elapsed.
pub(crate) fn sync(panel: &mut Panel) -> Command<Message> {
    if panel
        .tweaks_menu
        .is_some_and(|(_, opened)| Instant::now().saturating_duration_since(opened) >= LINGER)
    {
        return close(panel);
    }
    Command::none()
}

/// Whether the menu opened long enough ago that a bar click can close it
/// (the opening click also lands on the bar).
pub(crate) fn settled(panel: &Panel) -> bool {
    panel.tweaks_menu.is_some_and(|(_, opened)| {
        Instant::now().saturating_duration_since(opened) > Duration::from_millis(400)
    })
}

pub(crate) fn view(panel: &Panel) -> Element<'_, Message> {
    let st = popup_style(&panel.config, panel.palette.as_ref());
    let font = panel_font(&panel.config);
    let row_h = menu_row_h(st.font_size) as f32;
    let mut list = Column::new().spacing(GAP).width(Length::Fill);
    for tweak in tweaks::available() {
        let on = tweaks::enabled(&panel.config.panel, tweak);
        list = list.push(
            button(
                text(label(tweak, on))
                    .size(st.font_size)
                    .font(font)
                    .color(if on { st.text_hover } else { st.text }),
            )
            .on_press(Message::TweakToggled(tweak))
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
                text_color: st.text,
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Every tweak gets a row, and both states occupy the same width so
    /// a toggle never re-lays the menu.
    #[test]
    fn every_tweak_has_a_row_of_its_own_width() {
        assert_eq!(tweaks::Tweak::ALL.len(), 8);
        for tweak in tweaks::Tweak::ALL {
            assert!(!tweak.label().is_empty(), "{tweak:?} needs a label");
            assert_eq!(
                label(tweak, false).chars().count(),
                label(tweak, true).chars().count(),
                "{tweak:?}: the check must not shift the label"
            );
        }
    }
}
