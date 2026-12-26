//! The video dim: after the idle delay, everything but a playing video's
//! window fades to black on every output. The detection is the
//! screensaver's (`playback`), the window lookup the compositor's
//! (`hyprctl clients -j`); this module keeps the layer-shell surfaces and
//! knows when to take them down.
//!
//! Limits (the setup card lists them too): the player must report a video
//! `media.role` (mpv needs `audio-set-media-role=yes`) or expose MPRIS,
//! and its window must be found by process id or by name; a video on
//! another workspace (not visible) is left alone.

use std::time::{Duration, Instant};

use iced::widget::canvas::{self, Canvas, Frame, Geometry};
use iced::{Color, Element, Length, Rectangle};
use iced_exwlshell::reexport::{
    Anchor, KeyboardInteractivity, Layer, NewLayerShellSettings, OutputOption,
};
use iced_exwlshell::settings::LayerSize;
use iced_exwlshell::shell;

use crate::wallpaper_ui::{forget_closed, wallpaper_plan};
use crate::{monitor_names, playback, windows, Command, Message, Panel};

/// The fade-in and its frame cadence; zero frames once it is done.
const FADE: Duration = Duration::from_millis(400);
pub(crate) const FRAME: Duration = Duration::from_millis(33);
/// How often the wait looks for a video again (the screensaver's cadence).
const RETRY: Duration = Duration::from_secs(60);

/// The lookup worker's answer: the player window's global rect and the
/// outputs' origins, enough for every surface to place its hole.
#[derive(Clone, Debug)]
pub(crate) struct Found {
    /// `(x, y, w, h)` in Hyprland's layout coordinates.
    pub rect: (i32, i32, i32, i32),
    pub origins: Vec<(String, i32, i32)>,
}

/// The worker pass (`smol::unblock`): is a video playing, and where is
/// its window? `None` = nothing to dim.
pub(crate) fn lookup() -> Option<Found> {
    if !crate::compositor::supports(crate::compositor::Feature::VideoDim) {
        return None;
    }
    let target = playback::video_target()?;
    let clients = crate::hypr::fresh_clients()?;
    let row = windows::find_player(&clients, target.pid, &target.names)?;
    Some(Found {
        rect: (row.x, row.y, row.w, row.h),
        origins: crate::output::monitor_origins(),
    })
}

/// Open the surfaces on every output and start the fade. The caller has
/// stored the rect and origins from the lookup.
pub(crate) fn show(panel: &mut Panel) -> Command<Message> {
    panel.video_dim_on = true;
    panel.video_dim_wait = false;
    panel.video_dim_retry = None;
    panel.video_dim_start = Some(Instant::now());
    sync_surfaces(panel)
}

/// Take every surface down at once: input, a stopped video and a config
/// reload all want the screen back now (no fade-out).
pub(crate) fn close(panel: &mut Panel) -> Command<Message> {
    let cmds: Vec<Command<Message>> = panel
        .video_dim
        .drain(..)
        .map(|(_, id)| iced::window::close(id))
        .collect();
    panel.video_dim_on = false;
    panel.video_dim_wait = false;
    panel.video_dim_retry = None;
    panel.video_dim_rect = None;
    panel.video_dim_start = None;
    Command::batch(cmds)
}

/// The tick's work: the wait's minute retry, the live re-check while the
/// dim is up (a stopped video or a closed window lifts it within a
/// second) and the outputs that joined or left since.
pub(crate) fn sync(panel: &mut Panel) -> Command<Message> {
    let mut cmds: Vec<Command<Message>> = Vec::new();
    if !crate::compositor::supports(crate::compositor::Feature::VideoDim) {
        if panel.video_dim_on {
            cmds.push(close(panel));
        }
        panel.video_dim_wait = false;
        panel.video_dim_retry = None;
        return Command::batch(cmds);
    }
    if panel.config.video_dim().is_none() {
        if panel.video_dim_on {
            cmds.push(close(panel));
        }
        panel.video_dim_wait = false;
        panel.video_dim_retry = None;
        return Command::batch(cmds);
    }
    if panel.screensaver_on && panel.video_dim_on {
        // The lock covers everything: the dim would only sit under it.
        cmds.push(close(panel));
        return Command::batch(cmds);
    }
    if !panel.video_dim_on {
        let due = panel.video_dim_wait
            && panel
                .video_dim_retry
                .is_none_or(|at| Instant::now() >= at);
        if due {
            panel.video_dim_retry = Some(Instant::now() + RETRY);
            cmds.push(Command::perform(
                smol::unblock(lookup),
                Message::VideoDimLookup,
            ));
        }
        return Command::batch(cmds);
    }
    cmds.push(Command::perform(
        smol::unblock(lookup),
        Message::VideoDimLookup,
    ));
    cmds.push(sync_surfaces(panel));
    Command::batch(cmds)
}

/// One surface per output (`wallpaper_plan`): a hotplugged monitor joins,
/// a removed one closes.
fn sync_surfaces(panel: &mut Panel) -> Command<Message> {
    let desired = monitor_names();
    let (to_open, to_close) = wallpaper_plan(&panel.video_dim, &desired);
    forget_closed(&mut panel.video_dim, &to_close);
    let mut cmds: Vec<Command<Message>> = to_close.into_iter().map(iced::window::close).collect();
    for name in to_open {
        cmds.push(open_surface(panel, name));
    }
    Command::batch(cmds)
}

/// The dim itself: an Overlay surface covering the output, clicks and
/// keys passing through (the first input already lifts it through the
/// idle notification).
fn open_surface(panel: &mut Panel, output: String) -> Command<Message> {
    let (id, open) = Message::layershell_open(NewLayerShellSettings {
        size: LayerSize::FILL,
        layer: Layer::Overlay,
        anchor: Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right,
        // The bar's reserved strip included: the dim covers the output.
        exclusive_zone: Some(-1),
        margin: None,
        keyboard_interactivity: KeyboardInteractivity::None,
        output_option: OutputOption::OutputName(output.clone()),
        events_transparent: true,
        namespace: Some("piuma-video-dim".to_string()),
        ..Default::default()
    });
    panel.video_dim.push((output, id));
    open
}

/// A surface the compositor closed under us (an output going away):
/// forget it, so the tick's plan can reopen it.
pub(crate) fn on_shell(panel: &mut Panel, event: &shell::ShellEvent) {
    if let shell::ShellEvent::Closed(window) = event {
        panel.video_dim.retain(|(_, id)| id != window);
    }
}

pub(crate) fn is_window(panel: &Panel, window: iced::window::Id) -> bool {
    panel.video_dim.iter().any(|(_, id)| *id == window)
}

/// Whether the fade-in is still running: the frame subscription's gate.
pub(crate) fn fading(panel: &Panel) -> bool {
    panel.video_dim_start.is_some_and(|start| start.elapsed() < FADE)
}

/// The overlay's black alpha: the configured strength times the fade.
fn alpha(panel: &Panel) -> f32 {
    let strength = panel
        .config
        .video_dim()
        .map_or(0.0, |(_, strength)| strength);
    let progress = panel
        .video_dim_start
        .map(|start| (start.elapsed().as_secs_f32() / FADE.as_secs_f32()).min(1.0))
        .unwrap_or(0.0);
    strength * progress
}

pub(crate) fn view(panel: &Panel, window: iced::window::Id) -> Element<'_, Message> {
    Canvas::new(Dim {
        hole: hole(panel, window),
        color: Color {
            a: alpha(panel),
            ..Color::BLACK
        },
    })
    .width(Length::Fill)
    .height(Length::Fill)
    .into()
}

/// The player window's rect in this surface's coordinates: the output
/// origin is subtracted from the global rect, the canvas clamps it.
fn hole(panel: &Panel, window: iced::window::Id) -> Option<Rectangle> {
    let (name, _) = panel.video_dim.iter().find(|(_, id)| *id == window)?;
    let (_, x, y) = panel
        .video_dim_origins
        .iter()
        .find(|(output, _, _)| output == name)?;
    let (rx, ry, w, h) = panel.video_dim_rect?;
    Some(Rectangle {
        x: (rx - x) as f32,
        y: (ry - y) as f32,
        width: w as f32,
        height: h as f32,
    })
}

struct Dim {
    hole: Option<Rectangle>,
    color: Color,
}

impl canvas::Program<Message> for Dim {
    type State = ();

    fn draw(
        &self,
        _state: &Self::State,
        renderer: &iced::Renderer,
        _theme: &iced::Theme,
        bounds: Rectangle,
        _cursor: iced::mouse::Cursor,
    ) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        for rect in dim_rects(bounds, self.hole) {
            frame.fill_rectangle(rect.position(), rect.size(), self.color);
        }
        vec![frame.into_geometry()]
    }
}

/// The strips around the hole, clamped to the output: no hole (or no
/// overlap) is the whole surface. A hole covering the output — a
/// fullscreen video — leaves nothing to draw. Pure, so it is tested.
fn dim_rects(bounds: Rectangle, hole: Option<Rectangle>) -> Vec<Rectangle> {
    let Some(hole) = hole
        .map(|hole| clamp(hole, bounds))
        .filter(|hole| hole.width > 0.0 && hole.height > 0.0)
    else {
        return vec![bounds];
    };
    let right = hole.x + hole.width;
    let bottom = hole.y + hole.height;
    [
        Rectangle {
            x: bounds.x,
            y: bounds.y,
            width: bounds.width,
            height: hole.y - bounds.y,
        },
        Rectangle {
            x: bounds.x,
            y: bottom,
            width: bounds.width,
            height: bounds.y + bounds.height - bottom,
        },
        Rectangle {
            x: bounds.x,
            y: hole.y,
            width: hole.x - bounds.x,
            height: hole.height,
        },
        Rectangle {
            x: right,
            y: hole.y,
            width: bounds.x + bounds.width - right,
            height: hole.height,
        },
    ]
    .into_iter()
    .filter(|rect| rect.width > 0.0 && rect.height > 0.0)
    .collect()
}

/// `rect` clipped to `bounds`; the size may go negative (the caller
/// filters it), so a hole fully outside disappears.
fn clamp(rect: Rectangle, bounds: Rectangle) -> Rectangle {
    let x = rect.x.max(bounds.x);
    let y = rect.y.max(bounds.y);
    Rectangle {
        x,
        y,
        width: (rect.x + rect.width).min(bounds.x + bounds.width) - x,
        height: (rect.y + rect.height).min(bounds.y + bounds.height) - y,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x: f32, y: f32, w: f32, h: f32) -> Rectangle {
        Rectangle {
            x,
            y,
            width: w,
            height: h,
        }
    }

    /// The strips cover the output minus the hole exactly: a hole in the
    /// middle leaves four strips whose area adds up.
    #[test]
    fn a_hole_in_the_middle_leaves_four_strips() {
        let bounds = rect(0.0, 0.0, 100.0, 80.0);
        let strips = dim_rects(bounds, Some(rect(20.0, 10.0, 40.0, 30.0)));
        let area: f32 = strips.iter().map(|r| r.width * r.height).sum();
        assert_eq!(strips.len(), 4);
        assert!((area - (100.0 * 80.0 - 40.0 * 30.0)).abs() < 1e-3);
        assert!(strips.iter().all(|r| r.x >= 0.0 && r.y >= 0.0));
        assert!(strips
            .iter()
            .all(|r| r.x + r.width <= 100.0 && r.y + r.height <= 80.0));
    }

    /// A hole flush with an edge drops the strips on that side, and one
    /// fully outside the output is no hole at all.
    #[test]
    fn edge_and_absent_holes_degenerate_correctly() {
        let bounds = rect(0.0, 0.0, 100.0, 80.0);
        let strips = dim_rects(bounds, Some(rect(0.0, 0.0, 100.0, 40.0)));
        assert_eq!(strips.len(), 1, "only the strip below remains");
        assert_eq!(strips[0].height, 40.0);
        let strips = dim_rects(bounds, Some(rect(200.0, 200.0, 10.0, 10.0)));
        assert_eq!(strips, vec![bounds]);
        assert_eq!(dim_rects(bounds, None), vec![bounds]);
    }

    /// A fullscreen video's hole covers the whole output: nothing dims
    /// on that output (other outputs keep their own hole-less surface).
    #[test]
    fn a_hole_covering_the_output_dims_nothing() {
        let bounds = rect(0.0, 0.0, 100.0, 80.0);
        assert!(dim_rects(bounds, Some(rect(0.0, 0.0, 100.0, 80.0))).is_empty());
    }
}
