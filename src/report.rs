mod chart;

use jiff::Timestamp;
use topcoat::{
    Result,
    context::{Cx, context},
    router::{page, query_params},
    view::{View, view},
};

use crate::store;

pub struct State {
    pub db: toasty::Db,
    pub targets: Vec<String>,
}

#[query_params(error = bad_request)]
struct HistoryQuery {
    range: Option<String>,
}

const RANGES: [(&str, &str, i64, &str); 3] = [
    ("1h", "1 hour", 3_600_000, "30 seconds"),
    ("24h", "24 hours", 86_400_000, "12 minutes"),
    ("7d", "7 days", 604_800_000, "84 minutes"),
];

#[page("/")]
pub async fn index(cx: &Cx) -> Result<impl View> {
    let state: &State = context(cx);
    let requested = query_params::<HistoryQuery>(cx)?.range.as_deref();
    let (selected, label, duration, resolution) = RANGES
        .into_iter()
        .find(|range| Some(range.0) == requested)
        .unwrap_or(RANGES[1]);
    let end = Timestamp::now().as_millisecond();
    let start = end - duration;
    let mut rows = Vec::with_capacity(state.targets.len());
    for target in &state.targets {
        let history = store::history(&state.db, target, start, end).await?;
        let latest = match history.latest {
            Some((status, checked_at, latency)) => {
                let status = match status.as_str() {
                    "up" => "Up",
                    "no reply" => "No reply",
                    _ => "Probe error",
                };
                let time = utc(checked_at, "%Y-%m-%d %H:%M:%S");
                let rtt = latency.map_or_else(String::new, |ms| format!(" · {ms:.3} ms RTT"));
                format!("{status} · Last checked {time} UTC{rtt}")
            }
            None => "Pending · No checks recorded".to_owned(),
        };
        rows.push((
            target.clone(),
            latest,
            chart::Charts::new(&history.buckets, start, end),
        ));
    }

    Ok(view! {
        <!DOCTYPE html>
        <html lang="en">
            <head>
                <meta charset="utf-8">
                <meta name="viewport" content="width=device-width, initial-scale=1">
                <meta http-equiv="refresh" content="30">
                <title>"Connection status"</title>
                <style>
                    ":root { color-scheme: light dark; --reply: #248a58; --missed: #cc502d;
                       --error: #9665c6; --latency: #367cc4; }
                    body { font: 1rem system-ui, sans-serif; margin: 1.5rem auto; padding: 0 1rem;
                           max-width: 62rem; }
                    nav { display: flex; flex-wrap: wrap; gap: .5rem; }
                    nav a { color: inherit; border: 1px solid #888; border-radius: .4rem;
                            padding: .35rem .7rem; text-decoration: none; }
                    nav a[aria-current] { background: CanvasText; color: Canvas; }
                    section { border: 1px solid #888; border-radius: .65rem;
                              padding: 1rem; margin-block: 1rem; }
                    h2 { margin: 0; overflow-wrap: anywhere; }
                    figure { margin: 1.25rem 0 0; }
                    figcaption { font-weight: 600; }
                    .plot { overflow-x: auto; }
                    svg { display: block; width: 100%; min-width: 28rem; }
                    svg text { fill: currentColor; font-size: 13px; }
                    svg .grid { stroke: currentColor; opacity: .25; }
                    .legend { display: flex; flex-wrap: wrap; gap: .4rem 1rem; font-size: .9rem; }
                    .legend span::before { content: ''; display: inline-block; width: .75em;
                                           height: .75em; margin-right: .4em; border-radius: .15em; }
                    .reply, .legend .reply::before { fill: var(--reply); background: var(--reply); }
                    .missed, .legend .missed::before { fill: var(--missed); background: var(--missed); }
                    .error, .legend .error::before { fill: var(--error); background: var(--error); }
                    circle { fill: var(--latency); }
                    path { fill: none; stroke: var(--latency); stroke-width: 2; }"
                </style>
            </head>
            <body>
                <h1>"Connection status"</h1>
                <nav aria-label="History range">
                    for (key, name, _, _) in RANGES {
                        <a
                            href=(format!("?range={key}"))
                            if key == selected {
                                aria-current="page"
                            }
                        >
                            (name)
                        </a>
                    }
                </nav>
                <p>
                    "Last "
                    (label)
                    " · UTC · Each bucket covers "
                    (resolution)
                    " · Refreshes every 30 seconds"
                </p>
                for (target, latest, charts) in rows {
                    <section>
                        <h2>(target)</h2>
                        <p>(latest)</p>
                        chart::render(charts: charts)
                    </section>
                }
                <p>
                    "A missing ICMP reply does not necessarily mean a service is down. Probe errors are shown separately."
                </p>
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
