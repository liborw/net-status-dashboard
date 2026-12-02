# Connection Status

A small Rust service that periodically pings a list of hosts, records each result in SQLite with Toasty, and serves an auto-refreshing Topcoat report.

## Run with Docker Compose

```sh
cp -n .env.example .env
cp -n compose.yml.example compose.yml
# Edit .env to set your targets, then start the service:
docker compose up --build -d
```

`compose.yml` is ignored by Git so you can customize it locally. Keep shared defaults in `compose.yml.example`.

Open <http://127.0.0.1:3000/> (or the `PORT` you configured). The monitor starts checking immediately and defaults to a 30-second interval. Set `MONITOR_INTERVAL_SECONDS` to change it. `MONITOR_TARGETS` accepts comma-separated hostnames or IPv4/IPv6 addresses, provided the container can reach them. `127.0.0.1` checks the container itself, not the Docker host. Compose reads these settings from `.env`; exported environment variables take precedence.

The report shows one timeline per target. The **1-hour view** shows individual checks: green for a reply, red for no reply, and violet for a probe error. Each band lasts until the next check or two configured check intervals, whichever comes first. The blue line connects consecutive round-trip time (RTT) measurements. If an hour contains more than 600 checks per target, use **Earlier checks** to see more.

The **24-hour view** (default) groups checks into 5-minute intervals, and the **7-day view** uses 30-minute intervals. Both show the entire range without pagination. An interval is red if any check got no reply, violet if there were probe errors but no missed replies, and green if all checks replied. Empty intervals stay blank, and the blue line shows the mean RTT of successful replies in each interval. Hover over a band for check details or interval totals. The page also shows the latest check and refreshes every 30 seconds.

A missing ICMP reply can indicate packet filtering rather than a service outage. Probe errors such as DNS or permission failures are counted separately and excluded from the reply rate.

Docker Compose publishes the report on host loopback (`127.0.0.1`) by default. To access it from another device, set `HOST=0.0.0.0` (all IPv4 interfaces) or `HOST` to a specific LAN IP in `.env`, then run `docker compose up -d` and open `http://<docker-host-ip>:<PORT>/`. The report has no authentication, so expose it only on a trusted network.

The container runs as a non-root user and uses Linux ICMP datagram sockets through the Compose `ping_group_range` setting. If the report shows probe errors, check `docker compose logs monitor` for details.

SQLite data lives in the `status-data` named volume. It survives container replacement and `docker compose down`; `docker compose down -v` deletes it. The schema is applied automatically at startup. Checks are not automatically deleted, so the file grows over time.

## Run locally

Requires Rust 1.99+ and Linux `iputils-ping`. The first build downloads Topcoat’s pinned Tailwind CLI, unless `TAILWIND_CLI` points to a compatible preinstalled executable. The compiled stylesheet is embedded in the binary; no Node.js or asset bundling is needed at runtime.

```sh
cargo run --locked
```

When run locally, the app loads `.env` from the working directory using `dotenvy`. Copy `.env.example` first if you haven't already. Existing environment variables are not overwritten. The local bind defaults to `127.0.0.1:3000`; override it with `HOST` and `PORT`. `DATABASE_PATH` defaults to `status.sqlite3` locally and `/data/status.sqlite3` in the container.

## Dashboard components

The card, badge, and button styles are installed from the Topcoat UI registry. Run `topcoat ui list --installed` to see them, or `topcoat ui add <component>` to install another. `components.toml` tracks the installed components, and `styles.css` contains the theme and chart styles.
