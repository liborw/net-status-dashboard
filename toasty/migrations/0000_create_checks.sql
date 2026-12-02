CREATE TABLE checks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    target TEXT NOT NULL,
    checked_at INTEGER NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('up', 'no reply', 'error')),
    latency_ms REAL
);
-- #[toasty::breakpoint]
CREATE INDEX checks_target_checked_at ON checks (target, checked_at);
