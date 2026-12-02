FROM rust:1.100-bookworm AS build
WORKDIR /app
COPY Cargo.toml Cargo.lock build.rs styles.css ./
COPY src ./src
COPY toasty ./toasty
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/app/target \
    cargo build --locked --release \
    && cp target/release/connection-status /usr/local/bin/connection-status

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends iputils-ping \
    && if [ -n "$(getcap /usr/bin/ping)" ]; then setcap -r /usr/bin/ping; fi \
    && chmod ug-s /usr/bin/ping \
    && rm -rf /var/lib/apt/lists/* \
    && install -d -o 10001 -g 10001 /data
COPY --from=build /usr/local/bin/connection-status /usr/local/bin/connection-status
USER 10001:10001
ENV HOST=0.0.0.0 PORT=3000 DATABASE_PATH=/data/status.sqlite3
EXPOSE 3000
ENTRYPOINT ["/usr/local/bin/connection-status"]
