use std::time::Duration;

use jiff::Timestamp;
use tokio::{process::Command, time::timeout};

#[derive(Debug, PartialEq)]
pub enum Status {
    Up,
    NoReply,
    Error,
}

impl Status {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Up => "up",
            Self::NoReply => "no reply",
            Self::Error => "error",
        }
    }
}

pub struct Probe {
    pub checked_at: Timestamp,
    pub status: Status,
    pub latency_ms: Option<f64>,
}

pub async fn ping(target: &str) -> Probe {
    // iputils exits 1 when no reply arrives, and 2 on other errors.
    let output = timeout(
        Duration::from_secs(6),
        Command::new("ping")
            .args(["-n", "-c", "1", "-W", "2", "--", target])
            .env("LC_ALL", "C")
            .kill_on_drop(true)
            .output(),
    )
    .await;
    let (status, latency_ms) = match output {
        Ok(Ok(output)) if output.status.success() => (
            Status::Up,
            parse_latency(&String::from_utf8_lossy(&output.stdout)),
        ),
        Ok(Ok(output)) if output.status.code() == Some(1) => (Status::NoReply, None),
        Ok(Ok(output)) => {
            tracing::warn!(target, status = %output.status, stderr = %String::from_utf8_lossy(&output.stderr).trim(), "ping failed");
            (Status::Error, None)
        }
        Ok(Err(error)) => {
            tracing::warn!(target, %error, "could not run ping");
            (Status::Error, None)
        }
        Err(_) => {
            tracing::warn!(target, "ping process timed out");
            (Status::Error, None)
        }
    };
    Probe {
        checked_at: Timestamp::now(),
        status,
        latency_ms,
    }
}

fn parse_latency(output: &str) -> Option<f64> {
    // With one packet, the average in the iputils RTT summary is its RTT.
    let (_, stats) = output
        .lines()
        .find(|line| line.starts_with("rtt "))?
        .split_once(" = ")?;
    stats.split('/').nth(1)?.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_iputils_rtt_summary() {
        assert_eq!(
            parse_latency(
                "64 bytes from localhost: time=0.024 ms\nrtt min/avg/max/mdev = 0.024/0.024/0.024/0.000 ms\n"
            ),
            Some(0.024)
        );
        assert_eq!(parse_latency("1 packets transmitted, 0 received"), None);
    }
}
