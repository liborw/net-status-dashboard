use std::fmt::Write;

use topcoat::{
    context::Cx,
    view::{View, component, view},
};

use super::utc;
use crate::store::{BUCKETS, Bucket};

const LEFT: f64 = 52.0;
const RIGHT: f64 = 700.0;
const TOP: f64 = 18.0;
const BOTTOM: f64 = 122.0;
const WIDTH: f64 = (RIGHT - LEFT) / BUCKETS as f64;

pub(super) struct Charts {
    time_labels: [String; 3],
    max_checks: i64,
    max_ms: f64,
    bars: Vec<Bar>,
    points: Vec<Point>,
    path: String,
    totals: [i64; 3],
}

struct Bar {
    x: f64,
    tooltip: String,
    segments: Vec<(&'static str, f64, f64)>,
}

struct Point {
    x: f64,
    y: f64,
    tooltip: String,
}

impl Charts {
    pub(super) fn new(buckets: &[Bucket], start: i64, end: i64) -> Self {
        let max_checks = buckets
            .iter()
            .map(|b| b.replies + b.missed + b.errors)
            .max()
            .unwrap_or(1);
        let max_ms = buckets
            .iter()
            .filter_map(|b| b.mean_ms)
            .fold(0.001_f64, f64::max);
        let time_labels = [start, start + (end - start) / 2, end].map(|ms| utc(ms, "%m-%d %H:%M"));
        let mut charts = Self {
            time_labels,
            max_checks,
            max_ms,
            bars: Vec::new(),
            points: Vec::new(),
            path: String::new(),
            totals: [0; 3],
        };
        let mut previous_point = None;
        for b in buckets {
            let x = LEFT + b.index as f64 * WIDTH;
            let time = utc(
                start + b.index * ((end - start) / BUCKETS),
                "%m-%d %H:%M:%S",
            );
            let mut y = BOTTOM;
            let segments = ["reply", "missed", "error"]
                .into_iter()
                .zip([b.replies, b.missed, b.errors])
                .zip(&mut charts.totals)
                .filter_map(|((class, count), total)| {
                    *total += count;
                    if count == 0 {
                        return None;
                    }
                    let height = (BOTTOM - TOP) * count as f64 / max_checks as f64;
                    y -= height;
                    Some((class, y, height))
                })
                .collect();
            charts.bars.push(Bar {
                x,
                segments,
                tooltip: format!(
                    "{time} UTC: {} replies, {} no replies, {} probe errors",
                    b.replies, b.missed, b.errors
                ),
            });

            if let Some(ms) = b.mean_ms {
                let x = x + WIDTH / 2.0;
                let y = BOTTOM - (BOTTOM - TOP) * (ms / max_ms);
                let command = if previous_point == Some(b.index - 1) {
                    'L'
                } else {
                    'M'
                };
                write!(charts.path, "{command}{x:.2},{y:.2} ")
                    .expect("writing to a String cannot fail");
                charts.points.push(Point {
                    x,
                    y,
                    tooltip: format!("{time} UTC: {ms:.3} ms mean RTT"),
                });
                previous_point = Some(b.index);
            }
        }
        charts
    }
}

#[component]
pub(super) async fn render(cx: &Cx, charts: Charts) -> topcoat::Result<impl View> {
    let counts = charts.totals;
    let attempts = counts[0] + counts[1];
    let rate = if attempts == 0 {
        "—".to_owned()
    } else {
        format!("{:.1}%", 100.0 * counts[0] as f64 / attempts as f64)
    };
    let rtt_labels = charts.time_labels.clone();
    Ok(view! {
        <figure>
            <figcaption>"Check outcomes"</figcaption>
            <div class="legend">
                <span class="reply">(format!("{} replies", counts[0]))</span>
                <span class="missed">(format!("{} no replies", counts[1]))</span>
                <span class="error">(format!("{} probe errors", counts[2]))</span>
            </div>
            if charts.bars.is_empty() {
                <p>"No checks recorded in this range."</p>
            } else {
                <div class="plot">
                    <svg
                        viewBox="0 0 720 148"
                        role="img"
                        aria-label="Stacked counts of check outcomes over time"
                    >
                        axes(
                            labels: charts.time_labels,
                            maximum: charts.max_checks.to_string()
                        )
                        for bar in charts.bars {
                            <g>
                                <title>(bar.tooltip)</title>
                                for (class, y, height) in bar.segments {
                                    <rect
                                        class=(class)
                                        x=(bar.x.to_string())
                                        y=(y.to_string())
                                        width=((WIDTH - 0.6).to_string())
                                        height=(height.to_string())
                                    ></rect>
                                }
                            </g>
                        }
                    </svg>
                </div>
                <p>
                    "Reply rate: "
                    (rate)
                    " (excludes probe errors)"
                </p>
            }
        </figure>
        <figure>
            <figcaption>"Mean round-trip time (ms)"</figcaption>
            if charts.points.is_empty() {
                <p>"No latency measurements in this range."</p>
            } else {
                <div class="plot">
                    <svg
                        viewBox="0 0 720 148"
                        role="img"
                        aria-label="Mean latency of successful replies over time"
                    >
                        axes(
                            labels: rtt_labels,
                            maximum: format!("{:.3}", charts.max_ms)
                        )
                        <path d=(charts.path)></path>
                        for point in charts.points {
                            <circle
                                cx=(point.x.to_string())
                                cy=(point.y.to_string())
                                r="2.5"
                            >
                                <title>(point.tooltip)</title>
                            </circle>
                        }
                    </svg>
                </div>
            }
        </figure>
    })
}

#[component]
async fn axes(cx: &Cx, labels: [String; 3], maximum: String) -> topcoat::Result<impl View> {
    let [start, mid, end] = labels;
    Ok(view! {
        <g aria-hidden="true">
            <line class="grid" x1="52" x2="700" y1="18" y2="18"></line>
            <line class="grid" x1="52" x2="700" y1="70" y2="70"></line>
            <line class="grid" x1="52" x2="700" y1="122" y2="122"></line>
            <text x="46" y="22" text-anchor="end">(maximum)</text>
            <text x="46" y="126" text-anchor="end">"0"</text>
            <text x="52" y="142">(start)</text>
            <text x="376" y="142" text-anchor="middle">(mid)</text>
            <text x="700" y="142" text-anchor="end">(end)</text>
        </g>
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latency_path_leaves_gaps_for_missing_measurements() {
        let bucket = |index, mean_ms| Bucket {
            index,
            replies: 1,
            missed: 1,
            errors: 0,
            mean_ms,
        };
        let charts = Charts::new(
            &[
                bucket(0, Some(1.0)),
                bucket(1, Some(2.0)),
                bucket(2, None),
                bucket(3, Some(2.0)),
                bucket(5, Some(1.0)),
            ],
            0,
            3_600_000,
        );
        let commands: String = charts
            .path
            .split_whitespace()
            .map(|command| command.chars().next().unwrap())
            .collect();
        assert_eq!(commands, "MLMM");
        assert_eq!(charts.totals, [5, 5, 0]);
    }
}
