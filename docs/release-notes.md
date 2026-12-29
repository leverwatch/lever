The `lever` program with its demo, ready to run. No Rust, no Docker, no keys.

```sh
curl -fsSL https://github.com/leverwatch/lever/releases/latest/download/lever-x86_64-linux.tar.gz | tar xz
cd lever && ./demo.sh
./lever scan CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4
```

On an ARM Linux computer use `lever-aarch64-linux`, on a Mac `lever-aarch64-macos` (Apple chips) or `lever-x86_64-macos` (Intel).

GitHub built each file from this tag. Its SHA-256 is beside it. The [try-release](https://github.com/leverwatch/lever/actions/workflows/try-release.yml) check downloads each one and runs the whole demo with it.

New in v0.2.0: when a contract must wait before new code goes live, `lever scan` tries to skip that wait in a simulation and says who would have to sign.
