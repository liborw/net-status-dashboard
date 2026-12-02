mod chart;

use jiff::Timestamp;
use topcoat::{
    Result,
    context::{Cx, context},
    router::{href, page, query_params, route},
    view::{View, view},
};

use crate::{
    components::{
        badge::{BadgeVariant, badge},
        button::{ButtonSize, ButtonVariant, button_variants},
        card::{card, card_content, card_description, card_header},
    },
    store,
};

#[route(GET "/styles.css")]
pub async fn stylesheet(cx: &Cx) -> Result<impl topcoat::router::response::IntoResponse> {
    Ok((
        [("content-type", "text/css; charset=utf-8")],
        include_str!(concat!(env!("OUT_DIR"), "/tailwind.css")),
    ))
}

pub struct State {
    pub db: toasty::Db,
    pub targets: Vec<String>,
    pub interval_ms: i64,
}

#[query_params(error = bad_request)]
struct HistoryQuery {
    range: Option<String>,
    until: Option<i64>,
}

const RANGES: [(&str, &str, i64, Option<i64>); 3] = [
    ("1h", "1 hour", 3_600_000, None),
    ("24h", "24 hours", 86_400_000, Some(300_000)),
    ("7d", "7 days", 604_800_000, Some(1_800_000)),
];

#[page("/")]
pub async fn index(cx: &Cx) -> Result<impl View> {
    let state: &State = context(cx);
    let query = query_params::<HistoryQuery>(cx)?;
    let (selected, label, duration, bucket_ms) = RANGES
        .into_iter()
        .find(|range| Some(range.0) == query.range.as_deref())
        .unwrap_or(RANGES[1]);
    let now = Timestamp::now().as_millisecond();
    let start = now - duration;
    let mut timelines = Vec::with_capacity(state.targets.len());
    let (earlier, showing_older, visible_range) = if let Some(bucket_ms) = bucket_ms {
        for target in &state.targets {
            let (latest, buckets) =
                store::overview(&state.db, target, start, now, bucket_ms).await?;
            timelines.push((
                target.clone(),
                latest,
                chart::Timeline::overview(&buckets, start, now, bucket_ms),
            ));
        }
        (
            None,
            false,
            format!("{}-minute intervals · UTC", bucket_ms / 60_000),
        )
    } else {
        let end = query
            .until
            .filter(|end| (start..now).contains(end))
            .unwrap_or(now);
        let mut graph_start = start;
        let mut histories = Vec::with_capacity(state.targets.len());
        for target in &state.targets {
            let history = store::history(&state.db, target, start, end, now).await?;
            if history.has_earlier
                && let Some(first) = history.checks.first()
            {
                // Every target uses the same horizontal time axis.
                graph_start = graph_start.max(first.checked_at);
            }
            histories.push((target.clone(), history));
        }
        for (target, history) in histories {
            let checks = &history.checks[history
                .checks
                .partition_point(|check| check.checked_at < graph_start)..];
            timelines.push((
                target,
                history.latest,
                chart::Timeline::new(checks, graph_start, end, state.interval_ms),
            ));
        }
        let visible_range = if graph_start != start || end != now {
            format!(
                "Showing {} – {} UTC",
                utc(graph_start, "%m-%d %H:%M:%S"),
                utc(end, "%m-%d %H:%M:%S")
            )
        } else {
            "Individual checks · UTC".to_owned()
        };
        (
            (graph_start > start).then_some(graph_start - 1),
            end != now,
            visible_range,
        )
    };
    let mut rows = Vec::with_capacity(timelines.len());
    for (target, latest, timeline) in timelines {
        let (status, variant, detail) = match latest {
            Some(store::CheckSample {
                status,
                checked_at,
                latency_ms,
            }) => {
                let (status, variant) = match status.as_str() {
                    "up" => ("Up", BadgeVariant::Primary),
                    "no reply" => ("No reply", BadgeVariant::Destructive),
                    _ => ("Probe error", BadgeVariant::Destructive),
                };
                let time = utc(checked_at, "%Y-%m-%d %H:%M:%S");
                let rtt = latency_ms.map_or_else(String::new, |ms| format!(" · {ms:.3} ms RTT"));
                (status, variant, format!("Last checked {time} UTC{rtt}"))
            }
            None => (
                "Pending",
                BadgeVariant::Secondary,
                "No checks recorded".to_owned(),
            ),
        };
        rows.push((target, status, variant, detail, timeline));
    }

    Ok(view! {
        <!DOCTYPE html>
        <html lang="en">
            <head>
                <meta charset="utf-8">
                <meta name="viewport" content="width=device-width, initial-scale=1">
                <meta http-equiv="refresh" content="30">
                <title>"Connection status"</title>
                <link rel="stylesheet" href=(href!(stylesheet))>
            </head>
            <body>
                <main
                    class="mx-auto flex max-w-5xl flex-col gap-5 px-4 py-6 sm:px-6 sm:py-10"
                >
                    <h1 class="text-3xl font-semibold tracking-tight">
                        "Connection status"
                    </h1>
                    <nav class="flex flex-wrap gap-2" aria-label="History range">
                        for (key, name, _, _) in RANGES {
                            <a
                                href=(format!("?range={key}"))
                                class=(button_variants(
                                    if key == selected {
                                        ButtonVariant::Primary
                                    } else {
                                        ButtonVariant::Outline
                                    },
                                    ButtonSize::Sm,
                                ))
                                if key == selected {
                                    aria-current="page"
                                }
                            >
                                (name)
                            </a>
                        }
                    </nav>
                    <p class="text-sm text-muted-foreground">
                        "Last "
                        (label)
                        " · "
                        (visible_range)
                        " · Refreshes every 30 seconds"
                    </p>
                    if earlier.is_some() || showing_older {
                        <nav
                            class="flex flex-wrap gap-2"
                            aria-label="Check history pages"
                        >
                            if let Some(until) = earlier {
                                <a
                                    class=(button_variants(
                                        ButtonVariant::Outline,
                                        ButtonSize::Sm,
                                    ))
                                    href=(format!("?range={selected}&until={until}"))
                                >
                                    "Earlier checks"
                                </a>
                            }
                            if showing_older {
                                <a
                                    class=(button_variants(
                                        ButtonVariant::Outline,
                                        ButtonSize::Sm,
                                    ))
                                    href=(format!("?range={selected}"))
                                >
                                    "Latest checks"
                                </a>
                            }
                        </nav>
                    }
                    for (target, status, variant, detail, timeline) in rows {
                        card(
                            card_header(
                                <div class="flex flex-wrap items-center gap-2">
                                    <h2 class="text-lg font-semibold wrap-anywhere">
                                        (target)
                                    </h2>
                                    badge(variant: variant, (status))
                                </div>
                                card_description((detail))
                            )
                            card_content(chart::render(timeline: timeline))
                        )
                    }
                    <p class="text-sm text-muted-foreground">
                        "A missing ICMP reply does not necessarily mean a service is down. Probe errors are shown separately."
                    </p>
                </main>
            </body>
        </html>
    })
}

fn utc(ms: i64, format: &str) -> String {
    Timestamp::from_millisecond(ms).map_or_else(
        |_| "—".to_owned(),
        |timestamp| timestamp.strftime(format).to_string(),
    )
}
