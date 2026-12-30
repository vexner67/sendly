FROM rust:1.100-bookworm AS web
WORKDIR /src
RUN rustup target add wasm32-unknown-unknown \
    && cargo install wasm-bindgen-cli --version 0.2.131 --locked
COPY frontend ./frontend
COPY scripts/build_web.sh ./scripts/build_web.sh
RUN scripts/build_web.sh --out /web

FROM rust:1.100-bookworm AS build
WORKDIR /src
COPY backend ./backend
RUN mkdir -p /src/backend/assets
COPY --from=web /web/ /src/backend/assets/
RUN cargo build --manifest-path backend/Cargo.toml --release --locked

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates wget \
    && rm -rf /var/lib/apt/lists/* \
    && mkdir -p /data && chown 65532:65532 /data && chmod 0700 /data
COPY --from=build /src/backend/target/release/sendly /usr/local/bin/sendly
USER 65532:65532
ENV SENDLY_ADDR=0.0.0.0:8080 SENDLY_DATA_DIR=/data
EXPOSE 8080
ENTRYPOINT ["/usr/local/bin/sendly"]
