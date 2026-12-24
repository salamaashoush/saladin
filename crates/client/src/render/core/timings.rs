use std::time::Duration;

use bevy::diagnostic::{Diagnostic, DiagnosticPath, DiagnosticsStore};
use bevy::platform::time::Instant;
use bevy::prelude::*;
use bevy::render::diagnostic::RenderDiagnosticsPlugin;

pub struct GpuTimingsPlugin;

impl Plugin for GpuTimingsPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(RenderDiagnosticsPlugin);
    }
}

/// Recent GPU milliseconds per frame for each render span, slowest first.
/// Nested spans keep their full path, so a parent's time includes its
/// children's.
pub fn gpu_spans(diagnostics: &DiagnosticsStore) -> Vec<(String, f64)> {
    let mut spans: Vec<_> = diagnostics
        .iter()
        .filter_map(|diagnostic| {
            let name = span_name(diagnostic.path())?;
            Some((name.to_owned(), per_frame(diagnostic)?))
        })
        .collect();
    spans.sort_by(|a, b| b.1.total_cmp(&a.1));
    spans
}

/// Some passes run twice a frame under one name, shadows for instance, and a
/// plain average would then halve their cost. One frame's readings arrive
/// together, so readings closer than any frame is long belong to one frame.
fn per_frame(diagnostic: &Diagnostic) -> Option<f64> {
    const SAME_FRAME: Duration = Duration::from_micros(400);
    let mut frames = 0;
    let mut total = 0.0;
    let mut last: Option<Instant> = None;
    for measurement in diagnostic.measurements() {
        if last.is_none_or(|last| measurement.time.duration_since(last) > SAME_FRAME) {
            frames += 1;
        }
        last = Some(measurement.time);
        total += measurement.value;
    }
    (frames > 0).then(|| total / f64::from(frames))
}

fn span_name(path: &DiagnosticPath) -> Option<&str> {
    path.as_str().strip_prefix("render/")?.strip_suffix("/elapsed_gpu")
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::diagnostic::DiagnosticMeasurement;

    #[test]
    fn spans_come_out_slowest_first_and_skip_other_diagnostics() {
        let mut store = DiagnosticsStore::default();
        for (path, value) in [("render/ssao/elapsed_gpu", 0.9), ("render/bloom/elapsed_cpu", 9.0),
            ("render/shadows/elapsed_gpu", 1.4), ("fps", 60.0)] {
            let mut diagnostic = Diagnostic::new(DiagnosticPath::new(path));
            diagnostic.add_measurement(DiagnosticMeasurement {
                time: Instant::now(), value,
            });
            store.add(diagnostic);
        }
        let names: Vec<_> = gpu_spans(&store).into_iter().map(|span| span.0).collect();
        assert_eq!(names, ["shadows", "ssao"]);
    }

    #[test]
    fn a_pass_that_runs_twice_a_frame_costs_the_sum_of_both() {
        let mut diagnostic = Diagnostic::new(DiagnosticPath::new("render/shadows/elapsed_gpu"));
        let start = Instant::now();
        for frame in 0..5 {
            let time = start + Duration::from_millis(frame * 8);
            for (late, value) in [(0, 1.5), (3, 0.5)] {
                diagnostic.add_measurement(DiagnosticMeasurement { time: time + Duration::from_micros(late), value });
            }
        }
        assert!((per_frame(&diagnostic).unwrap() - 2.0).abs() < 1e-9);
    }
}
