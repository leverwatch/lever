FROM rust:1.96.0-slim-bookworm AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p lever-cli

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /lever
COPY --from=build /src/target/release/lever /usr/local/bin/lever
COPY fixtures ./fixtures
COPY manifests ./manifests
COPY protocols.json demo.sh ./
ENTRYPOINT ["./demo.sh"]
