use std::path::Path;

use toasty::{
    Db, Model,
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

pub const BUCKETS: i64 = 120;

#[derive(Debug, PartialEq)]
pub struct Bucket {
    pub index: i64,
    pub replies: i64,
    pub missed: i64,
    pub errors: i64,
    pub mean_ms: Option<f64>,
}

pub struct History {
    pub latest: Option<(String, i64, Option<f64>)>,
    pub buckets: Vec<Bucket>,
}

pub async fn history(db: &Db, target: &str, start: i64, end: i64) -> toasty::Result<History> {
    let mut conn = db.connection().await?;
    let fields = Check::fields();
    let latest = Query::<List<Check>>::all()
        .filter(fields.target().eq(target))
        .filter(fields.checked_at().le(end))
        .order_by((fields.checked_at().desc(), fields.id().desc()))
        .select((fields.status(), fields.checked_at(), fields.latency_ms()))
        .first()
        .exec(&mut conn)
        .await?;

    // Aggregate in SQLite even for long windows; empty buckets are left out.
    let rows = toasty::sql::query(
        "SELECT min((checked_at - ?2) / ?4, ?5 - 1) AS bucket,
                COUNT(CASE WHEN status = 'up' THEN 1 END),
                COUNT(CASE WHEN status = 'no reply' THEN 1 END),
                COUNT(CASE WHEN status = 'error' THEN 1 END),
                AVG(CASE WHEN status = 'up' THEN latency_ms END)
         FROM checks
         WHERE target = ?1 AND checked_at BETWEEN ?2 AND ?3
         GROUP BY bucket ORDER BY bucket",
    )
    .bind(target)
    .bind(start)
    .bind(end)
    .bind((end - start) / BUCKETS)
    .bind(BUCKETS)
    .column_types([Type::I64, Type::I64, Type::I64, Type::I64, Type::F64])
    .exec(&mut conn)
    .await?;
    let buckets = rows
        .iter()
        .map(decode_bucket)
        .collect::<toasty::Result<_>>()?;
    Ok(History { latest, buckets })
}

fn decode_bucket(row: &Value) -> toasty::Result<Bucket> {
    if let Value::Record(fields) = row
        && let [
            Value::I64(index),
            Value::I64(replies),
            Value::I64(missed),
            Value::I64(errors),
            mean,
        ] = &fields[..]
    {
        let mean_ms = match mean {
            Value::Null => None,
            Value::F64(ms) => Some(*ms),
            _ => return Err(toasty::Error::invalid_result("invalid mean RTT")),
        };
        return Ok(Bucket {
            index: *index,
            replies: *replies,
            missed: *missed,
            errors: *errors,
            mean_ms,
        });
    }
    Err(toasty::Error::invalid_result("invalid history bucket"))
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
        assert!(history(&db, "router", start, now).await?.latest.is_none());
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
        let result = history(&db, "router", start, now).await?;
        assert_eq!(result.latest, Some(("error".to_owned(), now, None)));
        assert_eq!(
            result.buckets,
            [
                Bucket {
                    index: 0,
                    replies: 1,
                    missed: 0,
                    errors: 0,
                    mean_ms: Some(1.0)
                },
                Bucket {
                    index: BUCKETS - 1,
                    replies: 3,
                    missed: 1,
                    errors: 1,
                    mean_ms: Some(4.0)
                },
            ]
        );
        let older = history(&db, "router", now + 2, now + 2 + 86_400_000).await?;
        assert!(older.buckets.is_empty());
        assert!(older.latest.is_some());
        Ok(())
    }
}
