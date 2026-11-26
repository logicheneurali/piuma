//! Whether a video (or other media) is playing, for the screensaver's
//! gate and the video dim. Two signals, layered so the check stays
//! portable:
//!
//! 1. The sound server's streams (`pactl list sink-inputs`): PulseAudio
//!    and PipeWire's pulse layer both report `media.role`, so a browser
//!    playing a video says `Movie` while music says `Music`. When streams
//!    are reported, only a video role counts — music does not.
//! 2. MPRIS: when no stream is visible (a muted video, a player writing
//!    straight to ALSA, no sound server at all) any player in `Playing`
//!    blocks. This is the backend-independent fallback.
//!
//! Known limits: a bare-ALSA system has no stream metadata, so a silent
//! windowed video from a player without MPRIS is invisible to both; a
//! player that reports no role (mpv, unless `audio-set-media-role=yes`)
//! is only visible through MPRIS.

use crate::mpris;

/// Roles that mean "a video is running". Chromium-based browsers send
/// `Movie` for `<video>` and Firefox `video`; `Game` covers full-screen
/// games feeding the mixer.
fn is_video(role: &str) -> bool {
    matches!(role.to_ascii_lowercase().as_str(), "movie" | "video" | "game")
}

/// One streaming client's properties, as far as the bar needs them.
#[derive(Debug, Default, PartialEq, Eq)]
struct Stream {
    role: String,
    /// `application.process.id` when the client reports it: the exact
    /// window match for the video dim.
    pid: Option<u32>,
    /// `application.process.binary`, `application.name` and
    /// `application.id`, in file order: matched against a window class
    /// when no pid is there (mpv reports its name but no process id).
    names: Vec<String>,
    /// `Corked: yes` streams are skipped: paused media does not count.
    corked: bool,
}

/// The value after `key =`, unquoted.
fn property(value: &str) -> &str {
    value.trim_start_matches([' ', '=']).trim().trim_matches('"')
}

/// The properties of every stream, in order. Only `Properties` blocks
/// carry them; a stream without a role (music players, filters) is
/// dropped: it can never be the video.
fn active_streams(output: &str) -> Vec<Stream> {
    let mut streams = Vec::new();
    let mut current = Stream::default();
    let mut in_properties = false;
    for line in output.lines() {
        let line = line.trim();
        if line.starts_with("Sink Input #") {
            let done = std::mem::take(&mut current);
            if !done.corked && !done.role.is_empty() {
                streams.push(done);
            }
            in_properties = false;
            continue;
        }
        if line == "Properties:" {
            in_properties = true;
            continue;
        }
        if !in_properties {
            if let Some(state) = line.strip_prefix("Corked:") {
                current.corked = state.trim() == "yes";
            }
            continue;
        }
        if let Some(value) = line.strip_prefix("media.role") {
            current.role = property(value).to_ascii_lowercase();
        } else if let Some(value) = line.strip_prefix("application.process.id") {
            current.pid = property(value).parse().ok();
        } else {
            let name = line
                .strip_prefix("application.process.binary")
                .or_else(|| line.strip_prefix("application.name"))
                .or_else(|| line.strip_prefix("application.id"));
            if let Some(value) = name {
                let name = property(value);
                if !name.is_empty() {
                    current.names.push(name.to_string());
                }
            }
        }
    }
    let done = current;
    if !done.corked && !done.role.is_empty() {
        streams.push(done);
    }
    streams
}

/// The streams from the sound server, or `None` when there is no server
/// or `pactl` is missing (bare ALSA).
fn pactl_streams() -> Option<Vec<Stream>> {
    let out = std::process::Command::new("pactl")
        .args(["list", "sink-inputs"])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    Some(active_streams(&String::from_utf8_lossy(&out.stdout)))
}

/// The decision, without I/O: a visible video role blocks; visible
/// streams without one (music) do not; with no stream information the
/// MPRIS fallback decides.
fn blocks_from(roles: Option<&[String]>, mpris_playing: bool) -> bool {
    match roles {
        Some(roles) if !roles.is_empty() => roles.iter().any(|role| is_video(role)),
        _ => mpris_playing,
    }
}

/// Whether the idle screensaver must stay off.
pub(crate) fn blocks_screensaver() -> bool {
    let roles: Option<Vec<String>> = pactl_streams().map(|streams| {
        streams.into_iter().map(|stream| stream.role).collect()
    });
    blocks_from(roles.as_deref(), mpris::any_playing())
}

/// The process behind the playing video, for the video dim's window
/// lookup. `None` = no video is playing.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct VideoTarget {
    pub pid: Option<u32>,
    pub names: Vec<String>,
}

/// Where the decision points, without I/O: a video-role stream names its
/// process; no stream information (or music only) leaves it to MPRIS.
enum Target {
    Video(VideoTarget),
    None,
    Mpris,
}

fn target_from(streams: Option<&[Stream]>) -> Target {
    match streams {
        Some(streams) if !streams.is_empty() => {
            match streams.iter().find(|stream| is_video(&stream.role)) {
                Some(stream) => Target::Video(VideoTarget {
                    pid: stream.pid,
                    names: stream.names.clone(),
                }),
                None => Target::None,
            }
        }
        _ => Target::Mpris,
    }
}

/// The playing video as the dim needs it: its process when the sound
/// server names one, the MPRIS player's when only MPRIS sees it.
pub(crate) fn video_target() -> Option<VideoTarget> {
    let streams = pactl_streams();
    match target_from(streams.as_deref()) {
        Target::Video(target) => Some(target),
        Target::None => None,
        Target::Mpris => mpris::any_playing().then(|| VideoTarget {
            pid: mpris::playing_pid(),
            names: Vec::new(),
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"Sink Input #12
	Driver: PipeWire
	Corked: no
	Properties:
		media.name = "YouTube"
		media.role = "Movie"
		application.name = "Vivaldi"
		application.process.id = "4242"
		application.process.binary = "vivaldi"

Sink Input #13
	Driver: PipeWire
	Corked: yes
	Properties:
		media.role = "Movie"

Sink Input #14
	Driver: PipeWire
	Corked: no
	Properties:
		media.role = "Music"
		application.name = "Spotify"
"#;

    /// Only streaming (uncorked) inputs count, and role and identity
    /// come from the `Properties` block: a paused video is not "playing".
    #[test]
    fn only_uncorked_streams_report_role_and_identity() {
        let streams = active_streams(SAMPLE);
        assert_eq!(streams.len(), 2, "the corked movie drops out");
        assert_eq!(streams[0].role, "movie");
        assert_eq!(streams[0].pid, Some(4242));
        assert_eq!(streams[0].names, vec!["Vivaldi", "vivaldi"]);
        assert_eq!(streams[1].role, "music");
        assert_eq!(streams[1].pid, None);
        assert!(active_streams("").is_empty());
    }

    /// A video role blocks even with music next to it; music alone does
    /// not; no stream information falls back to MPRIS.
    #[test]
    fn video_blocks_music_does_not() {
        let video = vec!["movie".to_string()];
        let music = vec!["music".to_string()];
        assert!(blocks_from(Some(&video), false));
        assert!(blocks_from(Some(&["music".into(), "movie".into()]), false));
        assert!(!blocks_from(Some(&music), true), "music is allowed");
        assert!(blocks_from(Some(&[]), true), "no stream: MPRIS decides");
        assert!(!blocks_from(Some(&[]), false));
        assert!(blocks_from(None, true), "no sound server: MPRIS decides");
        assert!(!blocks_from(None, false));
        assert!(is_video("VIDEO"));
        assert!(is_video("game"));
        assert!(!is_video("music"));
    }

    /// The dim's target: the first video stream's identity; music-only
    /// streams say "not a video"; with no stream at all MPRIS decides.
    #[test]
    fn the_dim_target_is_the_first_video_stream_else_mpris() {
        let streams = active_streams(SAMPLE);
        match target_from(Some(&streams)) {
            Target::Video(target) => {
                assert_eq!(target.pid, Some(4242));
                assert_eq!(target.names, vec!["Vivaldi", "vivaldi"]);
            }
            _ => panic!("the movie stream must name the process"),
        }
        let music = vec![Stream {
            role: "music".to_string(),
            ..Stream::default()
        }];
        assert!(matches!(target_from(Some(&music)), Target::None));
        assert!(matches!(target_from(Some(&[])), Target::Mpris));
        assert!(matches!(target_from(None), Target::Mpris));
    }
}
