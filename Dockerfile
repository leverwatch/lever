FROM rust:1.96.0-slim-bookworm AS build
WORKDIR /src
COPY . .
RUN cargo build --release --locked -p lever-cli

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
RUN useradd --create-home --uid 10001 lever
WORKDIR /lever
COPY --from=build /src/target/release/lever /usr/local/bin/lever
COPY --chown=lever:lever fixtures ./fixtures
COPY --chown=lever:lever manifests ./manifests
COPY --chown=lever:lever protocols.json demo.sh ./
RUN chown lever:lever /lever
USER lever
ENTRYPOINT ["./demo.sh"]
