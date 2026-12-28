The `lever` program with its demo, ready to run. No Rust, no Docker, no keys.

```sh
curl -fsSL https://github.com/leverwatch/lever/releases/latest/download/lever-x86_64-linux.tar.gz | tar xz
cd lever && ./demo.sh
./lever scan CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4
```

On an ARM Linux computer use `lever-aarch64-linux`, on a Mac `lever-aarch64-macos` (Apple chips) or `lever-x86_64-macos` (Intel).

Each file was built on GitHub from this tag, and ran the whole demo on that system before it was published. Its SHA-256 is beside it.
