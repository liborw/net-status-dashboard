use std::fmt::Write;

use topcoat::{
    context::Cx,
    view::{View, component, view},
};

use super::utc;
use crate::store::{Bucket, CheckSample};

const LEFT: f64 = 52.0;
const RIGHT: f64 = 700.0;
const TOP: f64 = 18.0;
const BOTTOM: f64 = 122.0;

pub(super) struct Timeline {
    time_labels: [String; 3],
    max_ms: Option<f64>,
    marks: Vec<Mark>,
    latency_path: String,
    is_overview: bool,
    totals: [usize; 3],
}

struct Mark {
    x: f64,
    width: f64,
    class: &'static str,
    tooltip: String,
}

impl Timeline {
    pub(super) fn new(checks: &[CheckSample], start: i64, end: i64, interval_ms: i64) -> Self {
        let max_ms = checks
            .iter()
            .filter_map(latency)
            .reduce(f64::max)
            .map(|ms| ms.max(0.001));
        let span = (end - start).max(1);
        let time_labels = time_labels(start, end);
        let x_at = |time| LEFT + (RIGHT - LEFT) * (time - start) as f64 / span as f64;
        let mut totals = [0; 3];
        let mut latency_path = String::new();
        let mut previous_until = None;
        let marks = checks
            .iter()
            .enumerate()
            .map(|(index, check)| {
                let next = checks.get(index + 1).map_or(end, |next| next.checked_at);
                // Don't carry the last observed status through a long monitoring gap.
                let until = next.min(check.checked_at + 2 * interval_ms);
                let (index, class, label) = match check.status.as_str() {
                    "up" => (0, "reply", "Reply"),
                    "no reply" => (1, "missed", "No reply"),
                    _ => (2, "error", "Probe error"),
                };
                totals[index] += 1;
                let x = x_at(check.checked_at);
                let width = x_at(until) - x;
                let ms = latency(check);
                if let Some((ms, max)) = ms.zip(max_ms) {
                    let y = BOTTOM - (BOTTOM - TOP) * ms / max;
                    let command = if previous_until == Some(check.checked_at) {
                        'L'
                    } else {
                        'M'
                    };
                    write!(latency_path, "{command}{x:.3},{y:.2}")
                        .expect("writing to a String cannot fail");
                    previous_until = Some(until);
                } else {
                    previous_until = None;
                }
                let rtt = ms.map_or_else(String::new, |ms| format!(" · {ms:.3} ms RTT"));
                let time = utc(check.checked_at, "%Y-%m-%d %H:%M:%S%.3f");
                Mark {
                    x,
                    width,
                    class,
                    tooltip: format!("{time} UTC · {label}{rtt}"),
                }
            })
            .collect();
        Self {
            time_labels,
            max_ms,
            marks,
            latency_path,
            is_overview: false,
            totals,
        }
    }

    pub(super) fn overview(buckets: &[Bucket], start: i64, end: i64, bucket_ms: i64) -> Self {
        let max_ms = buckets
            .iter()
            .filter_map(|b| b.mean_ms)
            .reduce(f64::max)
            .map(|ms| ms.max(0.001));
        let x_at = |time| LEFT + (RIGHT - LEFT) * (time - start) as f64 / (end - start) as f64;
        let mut totals = [0; 3];
        let mut latency_path = String::new();
        let mut previous_end = None;
        let marks = buckets
            .iter()
            .map(|bucket| {
                let until = (bucket.start + bucket_ms).min(end);
                let x = x_at(bucket.start);
                let width = x_at(until) - x;
                let class = if bucket.missed > 0 {
                    "missed"
                } else if bucket.errors > 0 {
                    "error"
                } else {
                    "reply"
                };
                totals[0] += bucket.replies;
                totals[1] += bucket.missed;
                totals[2] += bucket.errors;
                let mean = if let Some((ms, max)) = bucket.mean_ms.zip(max_ms) {
                    let midpoint = x + width / 2.0;
                    let y = BOTTOM - (BOTTOM - TOP) * ms / max;
                    let command = if previous_end == Some(bucket.start) {
                        'L'
                    } else {
                        'M'
                    };
                    write!(latency_path, "{command}{midpoint:.3},{y:.2}")
                        .expect("writing to a String cannot fail");
                    previous_end = Some(until);
                    format!(" · Mean RTT {ms:.3} ms")
                } else {
                    previous_end = None;
                    String::new()
                };
                let from = utc(bucket.start, "%m-%d %H:%M:%S");
                let to = utc(until, "%m-%d %H:%M:%S");
                Mark {
                    x,
                    width,
                    class,
                    tooltip: format!(
                        "{from} – {to} UTC · {} replies, {} no replies, {} probe errors{mean}",
                        bucket.replies, bucket.missed, bucket.errors
                    ),
                }
            })
            .collect();
        Self {
            time_labels: time_labels(start, end),
            max_ms,
            marks,
            latency_path,
            is_overview: true,
            totals,
        }
    }
}

fn time_labels(start: i64, end: i64) -> [String; 3] {
    let format = if end - start < 3_600_000 {
        "%H:%M:%S"
    } else {
        "%m-%d %H:%M"
    };
    [start, start + (end - start) / 2, end].map(|ms| utc(ms, format))
}

fn latency(check: &CheckSample) -> Option<f64> {
    check
        .latency_ms
        .filter(|ms| check.status == "up" && ms.is_finite() && *ms >= 0.0)
}

#[component]
pub(super) async fn render(cx: &Cx, timeline: Timeline) -> topcoat::Result<impl View> {
    let [replies, missed, errors] = timeline.totals;
    let [start, mid, end] = timeline.time_labels;
    let attempts = replies + missed;
    let rate = if attempts == 0 {
        "—".to_owned()
    } else {
        format!("{:.1}%", 100.0 * replies as f64 / attempts as f64)
    };
    Ok(view! {
        <figure class="space-y-2">
            <figcaption class="font-semibold">
                "Check outcomes and round-trip time"
            </figcaption>
            <div class="chart-legend flex flex-wrap gap-x-4 gap-y-1 text-sm">
                <span class="reply">(format!("{} replies", replies))</span>
                <span class="missed">(format!("{} no replies", missed))</span>
                <span class="error">(format!("{} probe errors", errors))</span>
                <span class="rtt">
                    (if timeline.is_overview {
                        "Mean round-trip time (ms)"
                    } else {
                        "Round-trip time (ms)"
                    })
                </span>
            </div>
            if timeline.is_overview {
                <p class="text-sm text-muted-foreground">
                    "Red marks any missed reply in the interval; otherwise violet marks a probe error. Blank intervals have no checks."
                </p>
            }
            if timeline.marks.is_empty() {
                <p class="text-sm text-muted-foreground">
                    "No checks recorded in this window."
                </p>
            } else {
                <div class="plot">
                    <svg
                        viewBox="0 0 720 149"
                        role="img"
                        aria-label="Ping status over time, with measured round-trip times overlaid"
                    >
                        for mark in &timeline.marks {
                            <rect
                                class=(mark.class)
                                x=(format!("{:.3}", mark.x))
                                y=(TOP)
                                width=(format!("{:.3}", mark.width))
                                height=(BOTTOM - TOP)
                            >
                                <title>(&mark.tooltip)</title>
                            </rect>
                        }
                        <g aria-hidden="true">
                            if let Some(maximum) = timeline.max_ms {
                                <line class="chart-grid" x1="52" x2="700" y1="18" y2="18"></line>
                                <line class="chart-grid" x1="52" x2="700" y1="70" y2="70"></line>
                                <line
                                    class="chart-grid"
                                    x1="52"
                                    x2="700"
                                    y1="122"
                                    y2="122"
                                ></line>
                                <text x="46" y="22" text-anchor="end">
                                    (format!("{maximum:.3}"))
                                </text>
                                <text x="46" y="126" text-anchor="end">"0"</text>
                            } else {
                                <text x="376" y="74" text-anchor="middle">
                                    "No round-trip times measured"
                                </text>
                            }
                            <text x="52" y="142">(start)</text>
                            <text x="376" y="142" text-anchor="middle">(mid)</text>
                            <text x="700" y="142" text-anchor="end">(end)</text>
                        </g>
                        <path class="rtt-line" d=(timeline.latency_path)></path>
                    </svg>
                </div>
                <p class="text-sm text-muted-foreground">
                    "Reply rate for shown checks: "
                    (rate)
                    " (excludes probe errors)"
                </p>
            }
        </figure>
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plots_individual_outcomes_and_only_successful_latency() {
        let check = |checked_at, status: &str, latency_ms| CheckSample {
            checked_at,
            status: status.to_owned(),
            latency_ms,
        };
        let timeline = Timeline::new(
            &[
                check(0, "up", Some(10.0)),
                check(1_000, "no reply", None),
                check(2_000, "error", Some(100.0)),
                check(9_000, "up", Some(5.0)),
                check(10_000, "up", None),
            ],
            0,
            10_000,
            1_000,
        );
        let marks = timeline.marks;
        assert_eq!(
            marks.iter().map(|mark| mark.class).collect::<Vec<_>>(),
            ["reply", "missed", "error", "reply", "reply"]
        );
        assert_eq!(timeline.latency_path, "M52.000,18.00M635.200,70.00");
        assert!((marks[0].x + marks[0].width - marks[1].x).abs() < 1e-9);
        let gap_end = marks[2].x + marks[2].width;
        assert!((gap_end - (LEFT + (RIGHT - LEFT) * 0.4)).abs() < 1e-9);
        assert!(gap_end < marks[3].x);
        assert_eq!(marks[4].x, RIGHT);
        assert_eq!(marks[4].width, 0.0);
        assert!(marks[0].tooltip.contains("10.000 ms RTT"));
        assert_eq!(timeline.totals, [3, 1, 1]);
    }

    #[test]
    fn overview_highlights_misses_and_errors_without_filling_empty_buckets() {
        let timeline = Timeline::overview(
            &[
                Bucket {
                    start: 0,
                    replies: 5,
                    missed: 1,
                    errors: 2,
                    mean_ms: Some(1.0),
                },
                Bucket {
                    start: 1_000,
                    replies: 4,
                    missed: 0,
                    errors: 1,
                    mean_ms: Some(2.0),
                },
                Bucket {
                    start: 3_000,
                    replies: 1,
                    missed: 0,
                    errors: 0,
                    mean_ms: Some(1.5),
                },
            ],
            0,
            4_000,
            1_000,
        );
        assert_eq!(
            timeline
                .marks
                .iter()
                .map(|mark| mark.class)
                .collect::<Vec<_>>(),
            ["missed", "error", "reply"]
        );
        assert_eq!(timeline.totals, [10, 1, 3]);
        assert_eq!(
            timeline.latency_path,
            "M133.000,70.00L295.000,18.00M619.000,44.00"
        );
        assert!(
            timeline.marks[0]
                .tooltip
                .contains("5 replies, 1 no replies, 2 probe errors")
        );
    }

    #[test]
    fn latency_line_connects_consecutive_measurements_without_bridging_gaps() {
        let timeline = Timeline::new(
            &[
                (0, Some(1.0)),
                (1_000, Some(2.0)),
                (2_000, None),
                (3_000, Some(1.0)),
                (8_000, Some(2.0)),
                (9_000, Some(1.0)),
            ]
            .map(|(checked_at, latency_ms)| CheckSample {
                checked_at,
                status: "up".to_owned(),
                latency_ms,
            }),
            0,
            10_000,
            1_000,
        );
        assert_eq!(
            timeline.latency_path,
            "M52.000,70.00L116.800,18.00M246.400,70.00M570.400,18.00L635.200,70.00"
        );
    }
}
