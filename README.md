# Connection Status

A small Rust service that periodically pings a list of hosts, records each result in SQLite with Toasty, and serves an auto-refreshing Topcoat report.

## Run with Docker Compose

```sh
cp .env.example .env
# Edit .env to set your targets, then start the service:
docker compose up --build -d
```

Open <http://127.0.0.1:3000/> (or the `PORT` you configured). The monitor starts checking immediately and defaults to a 30-second interval. Set `MONITOR_INTERVAL_SECONDS` to change it. `MONITOR_TARGETS` accepts comma-separated hostnames or IPv4/IPv6 addresses, provided the container can reach them. `127.0.0.1` checks the container itself, not the Docker host. Compose reads these settings from `.env`; exported environment variables take precedence.

The report shows two graphs per target: check outcomes (replies, missed replies, and probe errors) and mean round-trip time (RTT). Choose the last hour, 24 hours (default), or 7 days. Hover over a bar or latency point for the bucket's UTC start time and values. Gaps indicate no checks or no latency measurements, not zero latency. The page also shows the latest check and refreshes every 30 seconds.

A missing ICMP reply can indicate packet filtering rather than a service outage. Probe errors such as DNS or permission failures are counted separately and excluded from the reply rate.

Docker Compose publishes the report on host loopback (`127.0.0.1`) by default. To access it from another device, set `HOST=0.0.0.0` (all IPv4 interfaces) or `HOST` to a specific LAN IP in `.env`, then run `docker compose up -d` and open `http://<docker-host-ip>:<PORT>/`. The report has no authentication, so expose it only on a trusted network.

The container runs as a non-root user and uses Linux ICMP datagram sockets through the Compose `ping_group_range` setting. If the report shows probe errors, check `docker compose logs monitor` for details.

SQLite data lives in the `status-data` named volume. It survives container replacement and `docker compose down`; `docker compose down -v` deletes it. The schema is applied automatically at startup. Checks are not automatically deleted, so the file grows over time.

## Run locally

Requires Rust 1.99+ and Linux `iputils-ping`.

```sh
cargo run --locked
```

When run locally, the app loads `.env` from the working directory using `dotenvy`. Copy `.env.example` first if you haven't already. Existing environment variables are not overwritten. The local bind defaults to `127.0.0.1:3000`; override it with `HOST` and `PORT`. `DATABASE_PATH` defaults to `status.sqlite3` locally and `/data/status.sqlite3` in the container.
