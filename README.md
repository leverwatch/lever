# Lever

Who can change, pause or drain a Stellar DeFi protocol, read from the chain instead of taken on faith.

Work in progress. So far: the CLI skeleton and the RPC and Horizon read layer (`crates/rpc`), tested offline against mainnet responses recorded on 20 Dec 2026 (`fixtures/rpc`).

## Build

Requires Rust 1.96.0 (pinned in `rust-toolchain.toml`).

```sh
cargo build --release
./target/release/lever --help
```

## License

MIT
