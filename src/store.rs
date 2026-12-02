use std::path::Path;

use toasty::{
    Connection, Db, Model,
    stmt::{List, Query, Type, Value},
};
use toasty_driver_sqlite::Sqlite;

use crate::probe::Probe;

static MIGRATIONS: toasty::migration::MigrationSet = toasty::embed_migrations!();

#[derive(Debug, Model)]
#[table = "checks"]
struct Check {
    #[key]
    #[auto]
    id: i64,
    target: String,
    checked_at: i64,
    status: String,
    latency_ms: Option<f64>,
}

pub async fn open(path: &Path) -> toasty::Result<Db> {
    let db = Db::builder()
        .models(toasty::models!(Check))
        .build(Sqlite::open(path))
        .await?;
    MIGRATIONS.apply(&db).await?;
    Ok(db)
}

pub async fn record(db: &Db, target: &str, probe: Probe) -> toasty::Result<()> {
    toasty::create!(Check {
        target: target,
        checked_at: probe.checked_at.as_millisecond(),
        status: probe.status.as_str(),
        latency_ms: probe.latency_ms,
    })
    .exec(&mut db.connection().await?)
    .await?;
    Ok(())
}

pub const CHECKS_PER_PAGE: usize = 600;

#[derive(Clone, Debug, PartialEq)]
pub struct CheckSample {
    pub checked_at: i64,
    pub status: String,
    pub latency_ms: Option<f64>,
}

impl From<(i64, String, Option<f64>)> for CheckSample {
    fn from((checked_at, status, latency_ms): (i64, String, Option<f64>)) -> Self {
        Self {
            checked_at,
            status,
            latency_ms,
        }
    }
}

pub struct History {
    pub latest: Option<CheckSample>,
    pub checks: Vec<CheckSample>,
    pub has_earlier: bool,
}

pub async fn history(
    db: &Db,
    target: &str,
    start: i64,
    end: i64,
    now: i64,
) -> toasty::Result<History> {
    let mut conn = db.connection().await?;
    let fields = Check::fields();
    let checks = Query::<List<Check>>::all().filter(fields.target().eq(target));
    let mut rows: Vec<_> = checks
        .clone()
        .filter(fields.checked_at().ge(start))
        .filter(fields.checked_at().le(end))
        .order_by((fields.checked_at().desc(), fields.id().desc()))
        .limit(CHECKS_PER_PAGE + 1)
        .select((fields.checked_at(), fields.status(), fields.latency_ms()))
        .exec(&mut conn)
        .await?
        .into_iter()
        .map(CheckSample::from)
        .collect();
    let latest = match rows.first() {
        Some(check) if end == now => Some(check.clone()),
        _ => latest_check(&mut conn, target, now).await?,
    };
    let has_earlier = rows.len() > CHECKS_PER_PAGE;
    rows.truncate(CHECKS_PER_PAGE);
    rows.reverse();
    Ok(History {
        latest,
        checks: rows,
        has_earlier,
    })
}

async fn latest_check(
    conn: &mut Connection,
    target: &str,
    now: i64,
) -> toasty::Result<Option<CheckSample>> {
    let fields = Check::fields();
    Ok(Query::<List<Check>>::all()
        .filter(fields.target().eq(target))
        .filter(fields.checked_at().le(now))
        .order_by((fields.checked_at().desc(), fields.id().desc()))
        .select((fields.checked_at(), fields.status(), fields.latency_ms()))
        .first()
        .exec(conn)
        .await?
        .map(CheckSample::from))
}

#[derive(Debug, PartialEq)]
pub struct Bucket {
    pub start: i64,
    pub replies: usize,
    pub missed: usize,
    pub errors: usize,
    pub mean_ms: Option<f64>,
}

pub async fn overview(
    db: &Db,
    target: &str,
    start: i64,
    end: i64,
    bucket_ms: i64,
) -> toasty::Result<(Option<CheckSample>, Vec<Bucket>)> {
    let mut conn = db.connection().await?;
    let latest = latest_check(&mut conn, target, end).await?;
    // SQLite returns only populated buckets. Include a check exactly at the end in the last bucket.
    let rows = toasty::sql::query(
        "SELECT ?2 + (min(checked_at, ?3 - 1) - ?2) / ?4 * ?4 AS bucket_start,
                COUNT(CASE WHEN status = 'up' THEN 1 END),
                COUNT(CASE WHEN status = 'no reply' THEN 1 END),
                COUNT(CASE WHEN status = 'error' THEN 1 END),
                AVG(CASE WHEN status = 'up' AND latency_ms >= 0 THEN latency_ms END)
         FROM checks WHERE target = ?1 AND checked_at BETWEEN ?2 AND ?3
         GROUP BY bucket_start ORDER BY bucket_start",
    )
    .bind(target)
    .bind(start)
    .bind(end)
    .bind(bucket_ms)
    .column_types([Type::I64, Type::I64, Type::I64, Type::I64, Type::F64])
    .exec(&mut conn)
    .await?;
    let buckets = rows
        .iter()
        .map(decode_bucket)
        .collect::<toasty::Result<_>>()?;
    Ok((latest, buckets))
}

fn decode_bucket(row: &Value) -> toasty::Result<Bucket> {
    if let Value::Record(fields) = row
        && let [
            Value::I64(start),
            Value::I64(replies),
            Value::I64(missed),
            Value::I64(errors),
            mean,
        ] = &fields[..]
    {
        let mean_ms = match mean {
            Value::Null => None,
            Value::F64(ms) if ms.is_finite() => Some(*ms),
            Value::F64(_) => None,
            _ => return Err(toasty::Error::invalid_result("invalid mean RTT")),
        };
        return Ok(Bucket {
            start: *start,
            replies: *replies as usize,
            missed: *missed as usize,
            errors: *errors as usize,
            mean_ms,
        });
    }
    Err(toasty::Error::invalid_result("invalid overview bucket"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::probe::Status;
    use jiff::Timestamp;

    #[tokio::test]
    async fn reports_recent_checks_and_keeps_history_across_reopens() -> anyhow::Result<()> {
        let temp = tempfile::tempdir()?;
        let path = temp.path().join("monitor.sqlite3");
        let db = open(&path).await?;
        let now = 100_000_000;
        let start = now - 86_400_000;
        assert!(
            history(&db, "router", start, now, now)
                .await?
                .latest
                .is_none()
        );
        for (target, ms, status, latency_ms) in [
            ("router", now - 86_400_001, Status::Up, Some(99.0)),
            ("router", now - 86_400_000, Status::Up, Some(1.0)),
            ("router", now - 4, Status::Up, Some(3.0)),
            ("router", now - 3, Status::Up, Some(5.0)),
            ("router", now - 2, Status::Up, None),
            ("router", now - 1, Status::NoReply, None),
            ("router", now, Status::Error, None),
            ("router", now + 1, Status::Up, Some(500.0)),
            ("other", now, Status::Up, Some(100.0)),
        ] {
            record(
                &db,
                target,
                Probe {
                    checked_at: Timestamp::from_millisecond(ms)?,
                    status,
                    latency_ms,
                },
            )
            .await?;
        }
        drop(db);
        let db = open(&path).await?;
        let result = history(&db, "router", start, now, now).await?;
        assert_eq!(result.checks.len(), 6);
        assert_eq!(result.latest.as_ref(), result.checks.last());
        assert_eq!(result.checks[0].checked_at, start);
        assert_eq!(result.checks[1].latency_ms, Some(3.0));
        assert_eq!(result.checks[2].latency_ms, Some(5.0));
        assert_eq!(result.checks[4].status, "no reply");
        assert_eq!(result.checks[5].status, "error");
        let older = history(&db, "router", start, now - 1, now).await?;
        assert_eq!(older.checks.len(), 5);
        assert_eq!(older.latest, result.latest);

        let (latest, buckets) = overview(&db, "router", start, now, 300_000).await?;
        assert_eq!(latest, result.latest);
        assert_eq!(
            buckets,
            [
                Bucket {
                    start,
                    replies: 1,
                    missed: 0,
                    errors: 0,
                    mean_ms: Some(1.0)
                },
                Bucket {
                    start: now - 300_000,
                    replies: 3,
                    missed: 1,
                    errors: 1,
                    mean_ms: Some(4.0)
                },
            ]
        );
        let (_, without_latency) = overview(&db, "router", now - 1, now, 1).await?;
        assert_eq!(without_latency[0].mean_ms, None);
        Ok(())
    }
}
