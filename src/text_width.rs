//! Pixel width measurement for pinned sensor text (roadmap M5).
//!
//! cosmic-text is the very shaper iced renders with (iced_graphics drives it
//! directly), so a width measured here equals the drawn width for whatever
//! font, weight and size the config selects — no assumption about a specific
//! font's figures (tabular or not).

use iced::font::{Family, Font, Weight};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{Mutex, OnceLock, PoisonError};

/// Width of the longest measured sample, in px: any text that far can't be
/// reached in practice, it only exists to disable line wrapping.
const UNBOUNDED: f32 = 100_000.0;

/// Marked on a label that does not fit its budget (see [`fit`]).
const ELLIPSIS: &str = "…";

/// How many distinct measurements stay shaped: the bar's own questions
/// are few (section labels, pinned samples, one menu, one popup) — the
/// value texts that change every tick simply push out the entries nobody
/// asks for anymore.
const CAP: usize = 128;

/// Identity of a measured width: font, weight, size AND the pattern list
/// (a different list is a different question and must be measured again).
#[derive(Clone, PartialEq, Eq, Hash)]
struct MeasureKey {
    family: String,
    weight: Weight,
    size: u32,
    patterns: u64,
}

/// A cached width with its last-use stamp (a monotonic clock): an
/// overflow drops the least-recently-used entry.
struct Hit {
    width: u16,
    used: u64,
}

/// The width cache: bounded map, least-recently-used out. The previous
/// single-slot version ping-ponged between the sensors' two per-tick
/// questions and re-shaped on every pass; a hit now only bumps its
/// stamp, so stable labels stay hot while dynamic texts drift out.
struct MeasureCache {
    map: HashMap<MeasureKey, Hit>,
    clock: u64,
}

impl MeasureCache {
    fn new() -> Self {
        Self {
            map: HashMap::new(),
            clock: 0,
        }
    }

    /// The width for `key`, its stamp refreshed on a hit.
    fn get(&mut self, key: &MeasureKey) -> Option<u16> {
        let hit = self.map.get_mut(key)?;
        self.clock += 1;
        hit.used = self.clock;
        Some(hit.width)
    }

    /// Remember `width`; the coldest entry leaves once over `CAP`.
    fn put(&mut self, key: MeasureKey, width: u16) {
        self.clock += 1;
        self.map.insert(
            key,
            Hit {
                width,
                used: self.clock,
            },
        );
        if self.map.len() > CAP {
            let coldest = self
                .map
                .iter()
                .min_by_key(|(_, hit)| hit.used)
                .map(|(key, _)| key.clone());
            if let Some(key) = coldest {
                self.map.remove(&key);
            }
        }
    }
}

/// The cache, recovered from poisoning (a panic while holding it can only
/// make the cache stale, never wrong) — same pattern as `icons::cache`.
fn cache() -> std::sync::MutexGuard<'static, MeasureCache> {
    static CACHE: OnceLock<Mutex<MeasureCache>> = OnceLock::new();
    CACHE
        .get_or_init(|| Mutex::new(MeasureCache::new()))
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

/// The key `widest` looks up — shared with the tests that pin the
/// cache's behaviour.
fn key_for(font: &Font, font_size: u32, patterns: &[String]) -> MeasureKey {
    let mut hasher = std::hash::DefaultHasher::new();
    for pattern in patterns {
        pattern.hash(&mut hasher);
    }
    MeasureKey {
        family: format!("{:?}", font.family),
        weight: font.weight,
        size: font_size,
        patterns: hasher.finish(),
    }
}

/// The font system itself, built on first use and reused after: it used
/// to scan and keep every font on the disk (~1000 faces parsed and held
/// for the process' life) while measurements only ever shape the one
/// family the bar renders with — now [`build_system`] loads just that
/// family's files (through `fc-match`), so both the ~125 ms scan and
/// the resident face database are gone. Reuse makes each measurement
/// shaping only — cheap enough to run per hover frame and per fitting
/// candidate. Fonts installed while the bar runs are picked up at the
/// next restart (the scan never repeats); the slot remembers the family
/// it was built for and rebuilds when a config reload changes it.
static SYSTEM: Mutex<Option<(String, cosmic_text::FontSystem)>> = Mutex::new(None);

/// Widest pixel width among `patterns`, shaped with `font` at `font_size` px.
/// Both shaping modes iced may use are measured and the larger result wins,
/// so the pin can never be narrower than what gets drawn; fractional widths
/// round up (a sub-pixel under-measure would make iced wrap the text).
pub fn widest(font: &Font, font_size: u32, patterns: &[String]) -> u16 {
    let key = key_for(font, font_size, patterns);
    if let Some(hit) = cache().get(&key) {
        return hit;
    }
    let width = measure(font, font_size, patterns);
    cache().put(key, width);
    width
}

/// Ellipsize `jobs` — `(text, budget px)` pairs — each to its own budget: a
/// label already narrow enough comes back unchanged, an overlong one is cut
/// at a character boundary with [`ELLIPSIS`] appended, and a budget too
/// small even for the ellipsis yields an empty string. Candidates are
/// shaped inside one shared font system session: a binary search measures
/// ~log2(len) of them per cut, and building a font system per candidate
/// would mean a ~125 ms disk scan each.
pub fn fit(font: &Font, font_size: u32, jobs: &[(String, u32)]) -> Vec<String> {
    let attrs = attrs(font);
    with_system(font, |font_system| {
        jobs.iter()
            .map(|(text, budget)| {
                let budget = u16::try_from(*budget).unwrap_or(u16::MAX);
                if width_px(font_system, &attrs, font_size, text) <= budget {
                    return text.clone();
                }
                if width_px(font_system, &attrs, font_size, ELLIPSIS) > budget {
                    return String::new();
                }
                // Character boundaries: a cut must not split a character.
                let mut cuts: Vec<usize> = text.char_indices().map(|(i, _)| i).collect();
                cuts.push(text.len());
                // Invariant: `lo` fits (0 = the lone ellipsis), `hi` does not.
                let (mut lo, mut hi) = (0, cuts.len() - 1);
                while lo + 1 < hi {
                    let mid = (lo + hi) / 2;
                    let candidate = format!("{}{}", &text[..cuts[mid]], ELLIPSIS);
                    if width_px(font_system, &attrs, font_size, &candidate) <= budget {
                        lo = mid;
                    } else {
                        hi = mid;
                    }
                }
                format!("{}{}", &text[..cuts[lo]], ELLIPSIS)
            })
            .collect()
    })
}

/// The fontconfig query for a family: the configured name, or the
/// generic keyword for iced's generic families.
fn family_query(font: &Font) -> String {
    match &font.family {
        Family::Name(name) => (*name).to_string(),
        Family::SansSerif => "sans-serif".to_string(),
        Family::Serif => "serif".to_string(),
        Family::Cursive => "cursive".to_string(),
        Family::Fantasy => "fantasy".to_string(),
        Family::Monospace => "monospace".to_string(),
    }
}

/// The font system for the configured family only: `fc-match` resolves
/// the family — regular and bold, the bar can pin either weight — to
/// their files, and the full system scan (parsing and keeping every
/// face on the disk) never happens. `sans-serif` rides along as the
/// glyph-fallback candidate cosmic-text looks for. A resolution that
/// yields no file at all falls back to the full scan, so a missing
/// font can never measure every width as zero (the M5 pin would then
/// wrap the text it is meant to fix).
fn build_system(family: &str) -> cosmic_text::FontSystem {
    let mut files: Vec<std::path::PathBuf> = Vec::new();
    for query in [
        family.to_string(),
        format!("{family}:bold"),
        "sans-serif".to_string(),
    ] {
        let Ok(output) = std::process::Command::new("fc-match")
            .args(["-f", "%{file}\n", &query])
            .output()
        else {
            break;
        };
        let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
        if path.is_empty() {
            continue;
        }
        // Probe the file before trusting it: a path fc-match knows is
        // not a guarantee the font parses.
        let mut probe = cosmic_text::fontdb::Database::new();
        if probe.load_font_file(&path).is_ok() {
            files.push(path.into());
        }
    }
    if files.is_empty() {
        return cosmic_text::FontSystem::new();
    }
    cosmic_text::FontSystem::new_with_fonts(
        files.into_iter().map(cosmic_text::fontdb::Source::File),
    )
}

/// Run `f` on the shared font system (see [`SYSTEM`]): it buffers shape
/// results in place, so access must be exclusive. The system is built
/// for the family in play and rebuilt when a config reload points the
/// bar at a different one. Lock order is always `CACHE` → `SYSTEM`
/// ([`fit`] takes `SYSTEM` alone), so the two can't deadlock against
/// each other.
fn with_system<T>(font: &Font, f: impl FnOnce(&mut cosmic_text::FontSystem) -> T) -> T {
    let family = family_query(font);
    let mut slot = SYSTEM.lock().unwrap_or_else(PoisonError::into_inner);
    let system = slot.get_or_insert_with(|| (family.clone(), build_system(&family)));
    if system.0 != family {
        *system = (family.clone(), build_system(&family));
    }
    f(&mut system.1)
}

/// The attributes iced shapes the configured font with.
fn attrs(font: &Font) -> cosmic_text::Attrs<'_> {
    cosmic_text::Attrs {
        family: cosmic_family(font),
        weight: to_cosmic_weight(font.weight),
        ..cosmic_text::Attrs::new()
    }
}

fn cosmic_family(font: &Font) -> cosmic_text::Family<'_> {
    match &font.family {
        Family::Name(name) => cosmic_text::Family::Name(name),
        Family::SansSerif => cosmic_text::Family::SansSerif,
        Family::Serif => cosmic_text::Family::Serif,
        Family::Cursive => cosmic_text::Family::Cursive,
        Family::Fantasy => cosmic_text::Family::Fantasy,
        Family::Monospace => cosmic_text::Family::Monospace,
    }
}

/// Vertical metrics of a font at a given size (px): where cosmic-text
/// puts the baseline in its line box (`baseline_offset` from the box
/// centre), and half the cap height (the ink centre above the baseline).
/// Different ascender/descender asymmetries otherwise leave some fonts
/// reading high or low in the same sensor box.
pub(crate) struct VerticalMetrics {
    pub baseline_offset: f32,
    pub cap_half: f32,
}

/// Pure fonts-units formula, pinned by tests: `baseline` is
/// `(ascent - descent_positive) / 2` from the line-box centre (descent in
/// font tables is negative), `cap_half` is half the cap height.
fn vertical_em(cap_height: f32, ascent: f32, descent: f32, units_per_em: f32) -> (f32, f32) {
    if units_per_em <= 0.0 {
        return (0.0, 0.0);
    }
    let upem = 2.0 * units_per_em;
    ((ascent + descent) / upem, cap_height / upem)
}

/// The em metrics for `font`, measured once per family/weight; a missing
/// `cap_height` falls back to the usual 0.7 em cap height.
fn vertical_em_for(font: &Font) -> (f32, f32) {
    static METRICS: OnceLock<Mutex<HashMap<String, (f32, f32)>>> = OnceLock::new();
    let key = format!("{:?}|{:?}", font.family, font.weight);
    let cache = || METRICS.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(value) = cache()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .get(&key)
        .copied()
    {
        return value;
    }
    let value = with_system(font, |font_system| {
        let families = [cosmic_family(font)];
        let weight = to_cosmic_weight(font.weight);
        let query = cosmic_text::fontdb::Query {
            families: &families,
            weight,
            stretch: cosmic_text::fontdb::Stretch::Normal,
            style: cosmic_text::fontdb::Style::Normal,
        };
        let Some(id) = font_system.db_mut().query(&query) else {
            return (0.0, 0.0);
        };
        let Some(face) = font_system.get_font(id, weight) else {
            return (0.0, 0.0);
        };
        let metrics = face.metrics();
        let upem = metrics.units_per_em as f32;
        if upem <= 0.0 {
            return (0.0, 0.0);
        }
        let cap = metrics.cap_height.unwrap_or(0.7 * upem);
        vertical_em(cap, metrics.ascent, metrics.descent, upem)
    });
    cache()
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .insert(key, value);
    value
}

pub(crate) fn vertical_metrics(font: &Font, font_size: u32) -> VerticalMetrics {
    let (baseline, cap_half) = vertical_em_for(font);
    let size = font_size as f32;
    VerticalMetrics {
        baseline_offset: baseline * size,
        cap_half: cap_half * size,
    }
}

/// Width of `text` on a single unbounded line (never wrapped), the larger
/// of both shaping modes iced may use — a measured value must never be
/// narrower than what gets drawn.
fn shape(
    font_system: &mut cosmic_text::FontSystem,
    attrs: &cosmic_text::Attrs,
    font_size: u32,
    text: &str,
) -> f32 {
    let mut widest = 0.0_f32;
    for shaping in [cosmic_text::Shaping::Basic, cosmic_text::Shaping::Advanced] {
        let mut buffer = cosmic_text::Buffer::new(
            font_system,
            cosmic_text::Metrics::new(font_size as f32, font_size as f32),
        );
        buffer.set_size(font_system, Some(UNBOUNDED), Some(UNBOUNDED));
        buffer.set_wrap(font_system, cosmic_text::Wrap::None);
        buffer.set_text(font_system, text, attrs, shaping, None);
        widest = widest.max(
            buffer
                .layout_runs()
                .map(|run| run.line_w)
                .fold(0.0_f32, f32::max),
        );
    }
    widest
}

/// Width of `text` as the layout takes it (rounded up), so a fit never
/// spills past the budget by a sub-pixel.
fn width_px(
    font_system: &mut cosmic_text::FontSystem,
    attrs: &cosmic_text::Attrs,
    font_size: u32,
    text: &str,
) -> u16 {
    shape(font_system, attrs, font_size, text)
        .ceil()
        .min(u16::MAX as f32) as u16
}

/// Shape every pattern in both modes and return the maximum line width
/// (one shared font system, the widest result cached by [`widest`]).
fn measure(font: &Font, font_size: u32, patterns: &[String]) -> u16 {
    let attrs = attrs(font);
    with_system(font, |font_system| {
        patterns
            .iter()
            .map(|pattern| shape(font_system, &attrs, font_size, pattern))
            .fold(0.0_f32, f32::max)
            .ceil()
            .min(u16::MAX as f32) as u16
    })
}

/// Map iced's weight enum onto fontdb's numeric weights (re-exported by
/// cosmic-text as a struct with constants).
fn to_cosmic_weight(weight: Weight) -> cosmic_text::Weight {
    match weight {
        Weight::Thin => cosmic_text::Weight::THIN,
        Weight::ExtraLight => cosmic_text::Weight::EXTRA_LIGHT,
        Weight::Light => cosmic_text::Weight::LIGHT,
        Weight::Normal => cosmic_text::Weight::NORMAL,
        Weight::Medium => cosmic_text::Weight::MEDIUM,
        Weight::Semibold => cosmic_text::Weight::SEMIBOLD,
        Weight::Bold => cosmic_text::Weight::BOLD,
        Weight::ExtraBold => cosmic_text::Weight::EXTRA_BOLD,
        Weight::Black => cosmic_text::Weight::BLACK,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The measurement runs against a real system font: a longer pattern is
    /// never narrower than a shorter one made of the same shape, and the
    /// result is stable across calls (cache returns the same value).
    #[test]
    fn widest_orders_patterns_by_length() {
        let font = Font::with_name("Noto Sans");
        let samples: Vec<String> = ["1023.9 M", "1.0 M"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        let wide = widest(&font, 12, &samples);
        let one = widest(&font, 12, &samples[1..]);
        assert!(wide > one, "wide {wide} should exceed {one}");
        assert_eq!(wide, widest(&font, 12, &samples));
        // A different size invalidates the cache and measures again.
        assert!(widest(&font, 24, &samples) > wide);
    }

    /// Several questions stay shaped at once (the sensors ask two per
    /// tick; the single-slot cache re-shaped one of them every pass) and
    /// the coldest entry is the one an overflow drops.
    #[test]
    fn cache_holds_many_keys_and_drops_the_coldest() {
        let font = Font::with_name("Noto Sans");
        let alpha = key_for(&font, 12, &["alpha".to_string()]);
        widest(&font, 12, &["alpha".to_string()]);
        widest(&font, 12, &["beta".to_string()]);
        assert!(
            cache().map.len() >= 2,
            "two live questions must coexist: {}",
            cache().map.len()
        );
        assert!(cache().map.contains_key(&alpha), "alpha still warm");
        for i in 0..=CAP {
            widest(&font, 12, &[format!("evict-{i}")]);
        }
        assert!(
            !cache().map.contains_key(&alpha),
            "the coldest entry must leave the bounded cache"
        );
        assert!(
            cache().map.len() <= CAP,
            "hard bound: {}",
            cache().map.len()
        );
    }

    /// A short label passes through untouched; an overlong one comes back
    /// with the ellipsis and — measured with the same shaper — fits its
    /// budget exactly.
    #[test]
    fn fit_keeps_short_labels_and_cuts_long_ones_to_budget() {
        let font = Font::with_name("Noto Sans");
        let short = "Apply".to_string();
        let long = "A menu label that is far too long to ever fit a narrow row".to_string();
        let budget = 60_u16;
        let fitted = fit(&font, 12, &[(short.clone(), 500), (long.clone(), u32::from(budget))]);
        assert_eq!(fitted[0], short);
        assert!(fitted[1].ends_with(ELLIPSIS), "{}", fitted[1]);
        assert!(fitted[1].len() < long.len());
        let width = with_system(&font, |font_system| width_px(font_system, &attrs(&font), 12, &fitted[1]));
        assert!(width <= budget, "{width} > {budget}");
    }

    /// The lean system (family files only, resolved by `fc-match`)
    /// still shapes real glyphs: a resolution failure falls back to the
    /// full scan instead of measuring everything as zero.
    #[test]
    fn lean_system_shapes_the_configured_family() {
        let font = Font::with_name("Noto Sans");
        let width =
            with_system(&font, |font_system| width_px(font_system, &attrs(&font), 12, "0123456789"));
        assert!(width > 0, "digits must have a width in the configured family");
    }

    /// A budget too small even for the ellipsis drops the text entirely
    /// (the row still renders its indent and toggle glyph).
    #[test]
    fn fit_returns_empty_when_the_ellipsis_does_not_fit() {
        let font = Font::with_name("Noto Sans");
        let fitted = fit(&font, 12, &[("Something".to_string(), 0)]);
        assert_eq!(fitted, vec![String::new()]);
    }

    /// The vertical metrics follow the font tables: Noto Sans's deep
    /// descender leaves its baseline low enough to look centred, while
    /// Nimbus Sans's symmetric ascender/descender puts the baseline too
    /// high relative to the cap-height centre.
    #[test]
    fn vertical_metrics_follow_the_font_tables() {
        // Noto Sans Bold: cap 714, ascent 1069, descent -293, upem 1000.
        let (baseline, cap_half) = vertical_em(714.0, 1069.0, -293.0, 1000.0);
        assert!((baseline - 0.388).abs() < 0.001, "{baseline}");
        assert!((cap_half - 0.357).abs() < 0.001, "{cap_half}");
        // Nimbus Sans Bold: cap 718, ascent 729, descent -271, upem 1000.
        let (baseline, cap_half) = vertical_em(718.0, 729.0, -271.0, 1000.0);
        assert!((baseline - 0.229).abs() < 0.001, "{baseline}");
        assert!((cap_half - 0.359).abs() < 0.001, "{cap_half}");
        assert_eq!(vertical_em(700.0, 800.0, -200.0, 0.0), (0.0, 0.0));
    }
}
