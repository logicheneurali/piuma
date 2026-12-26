//! Font resolution: the configured family (or the bundled default)
//! and the two fonts the bar draws with.

use crate::config;
use crate::text_width;
use crate::Message;
use crate::DEFAULT_FONT;
use iced::font::Font;
use iced::widget::{container, Text};
use iced::Element;

/// Configured family names kept alive for [`Font::Name`]'s `'static`
/// bound: a name is leaked the first time it is used and the same
/// pointer is reused after, so reloads — even alternating between two
/// fonts — never leak a fresh copy per change.
pub(crate) static FONT_NAMES: std::sync::Mutex<Vec<(&'static str, String)>> =
    std::sync::Mutex::new(Vec::new());

/// The `'static` family name of `name` (roadmap M2): one leak per
/// distinct family, so `Font::with_name` can take it repeatedly.
pub(crate) fn family_name_static(name: &str) -> &'static str {
    let mut names = FONT_NAMES
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((leaked, _)) = names.iter().find(|(_, original)| original == name) {
        return leaked;
    }
    let leaked = Box::leak(name.to_string().into_boxed_str());
    names.push((leaked, name.to_string()));
    leaked
}

/// The panel font exactly as configured: family from `panel.font` (default
/// [`DEFAULT_FONT`]) and the `panel.bold` flag as the weight (roadmap M2).
/// Single source for every bar text and for the M5 width measurement.
pub(crate) fn panel_font(config: &config::Config) -> Font {
    let weight = if config.panel.bold.unwrap_or(false) {
        iced::font::Weight::Bold
    } else {
        iced::font::Weight::Normal
    };
    Font {
        weight,
        ..Font::with_name(family_name_static(
            config.panel.font.as_deref().unwrap_or(DEFAULT_FONT),
        ))
    }
}

/// The font of the sensors' value texts: `panel.value_font` when set
/// (a monospaced family keeps the digits one width wide, so the
/// values never jitter), the panel font otherwise — same weight.
pub(crate) fn value_font(config: &config::Config) -> Font {
    let weight = if config.panel.bold.unwrap_or(false) {
        iced::font::Weight::Bold
    } else {
        iced::font::Weight::Normal
    };
    match config.panel.value_font.as_deref() {
        Some(name) => Font {
            weight,
            ..Font::with_name(family_name_static(name))
        },
        None => panel_font(config),
    }
}

/// The line-box reduction and asymmetric padding that put the font's
/// cap-height centre on the box centre. The rendered baseline is
/// quantised by the renderer (truncated text top plus rounded line_y),
/// so every candidate integer shift is evaluated against that grid and
/// the closest to `line_height / 2 + cap_half` wins. Total height stays
/// the original line height, so rows and stacked lines do not move.
fn bar_text_shift(baseline_offset: f32, cap_half: f32, line_height: f32) -> (f32, iced::Padding) {
    let target = line_height / 2.0 + cap_half;
    let continuous = cap_half - baseline_offset;
    let mut best: Option<(i32, f32, iced::Padding, f32)> = None;
    for shift in (continuous.floor() as i32 - 1)..=(continuous.ceil() as i32 + 1) {
        let pad = 2.0 * shift.abs() as f32;
        let line = line_height - pad;
        if line < 1.0 {
            continue;
        }
        let top = if shift > 0 { pad } else { 0.0 };
        let bottom = if shift < 0 { pad } else { 0.0 };
        // cosmic-text's line_y (rounded by the renderer) plus the padded top.
        let rendered = top + (line / 2.0 + baseline_offset).round();
        let error = (rendered - target).abs();
        let better = best.as_ref().is_none_or(|(_, _, _, best_error)| {
            error < best_error - f32::EPSILON
                || ((error - best_error).abs() <= f32::EPSILON
                    && shift.abs() < best.as_ref().unwrap().0.abs())
        });
        if better {
            best = Some((
                shift,
                line,
                iced::Padding {
                    top,
                    bottom,
                    ..iced::Padding::ZERO
                },
                error,
            ));
        }
    }
    match best {
        Some((0, _, _, _)) | None => (line_height, iced::Padding::ZERO),
        Some((_, line, padding, _)) => (line, padding),
    }
}

pub(crate) fn bar_text_metrics(
    font: &Font,
    font_size: u32,
    line_height: f32,
) -> (f32, iced::Padding) {
    let metrics = text_width::vertical_metrics(font, font_size);
    bar_text_shift(metrics.baseline_offset, metrics.cap_half, line_height)
}

/// A bar text with the font-specific vertical correction applied: the
/// line box shrinks by the padding and the total height stays the
/// original `line_height`.
pub(crate) fn bar_text<'a>(
    text: Text<'a>,
    font: Font,
    font_size: u32,
    line_height: f32,
) -> Element<'a, Message> {
    let (line, padding) = bar_text_metrics(&font, font_size, line_height);
    let text: Element<'a, Message> = text
        .line_height(iced::widget::text::LineHeight::Absolute(line.into()))
        .into();
    if padding.top == 0.0 && padding.bottom == 0.0 {
        text
    } else {
        container(text).padding(padding).into()
    }
}

/// `text` cut to `max` characters; the cut one is replaced by an ellipsis,
/// so the result never exceeds `max` (the bar's labels, the notification
/// cards and the dashboard share this rule).
pub(crate) fn truncate_chars(text: &str, max: usize) -> String {
    if text.chars().count() <= max {
        return text.to_string();
    }
    let cut: String = text.chars().take(max.saturating_sub(1)).collect();
    format!("{cut}…")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncation_keeps_the_limit() {
        assert_eq!(truncate_chars("short", 10), "short");
        let out = truncate_chars("0123456789abcdef", 8);
        assert_eq!(out.chars().count(), 8);
        assert!(out.ends_with('…'));
        assert_eq!(truncate_chars("0123456789", 5), "0123…");
    }

    /// The shift picks the integer padding whose *renderer-quantised*
    /// baseline lands closest to the cap-height centre, pads only the
    /// needed side and keeps `line_height + padding` equal to the box.
    #[test]
    fn bar_text_shift_preserves_the_line_box() {
        // Nimbus Sans 10px: baseline 2.29, cap half 3.59, box 12.
        // Ideal baseline 9.59 -> integer shift 2 renders 10 (error .41).
        let (line, pad) = bar_text_shift(2.29, 3.59, 12.0);
        assert_eq!((line, pad.top, pad.bottom), (8.0, 4.0, 0.0));
        assert_eq!(line + pad.top + pad.bottom, 12.0);
        // Nimbus Sans 12px: ideal baseline 11.31 -> shift 1 renders 11.
        let (line, pad) = bar_text_shift(2.748, 4.308, 14.0);
        assert_eq!((line, pad.top, pad.bottom), (12.0, 2.0, 0.0));
        assert_eq!(line + pad.top + pad.bottom, 14.0);
        // Noto Sans 10px: ideal baseline 9.57 -> no shift needed.
        assert_eq!(
            bar_text_shift(3.88, 3.57, 12.0),
            (12.0, iced::Padding::ZERO)
        );
        // Negative continuous shift pads the bottom.
        let (line, pad) = bar_text_shift(5.0, 3.0, 14.0);
        assert_eq!((line, pad.top, pad.bottom), (10.0, 0.0, 4.0));
        assert_eq!(line + pad.top + pad.bottom, 14.0);
    }
}
