The `lever` program with its demo, ready to run. No Rust, no Docker, no keys.

```sh
curl -fsSL https://github.com/leverwatch/lever/releases/latest/download/lever-x86_64-linux.tar.gz | tar xz
cd lever && ./demo.sh
./lever scan CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4
```

On an ARM Linux computer use `lever-aarch64-linux`, on a Mac `lever-aarch64-macos` (Apple chips) or `lever-x86_64-macos` (Intel).

On Windows, in PowerShell:

```powershell
curl.exe -fsSLO https://github.com/leverwatch/lever/releases/latest/download/lever-x86_64-windows.zip
Expand-Archive lever-x86_64-windows.zip .
cd lever; .\demo.cmd
```

GitHub built each file from this tag. Its SHA-256 is beside it. The [try-release](https://github.com/leverwatch/lever/actions/workflows/try-release.yml) check downloads each one and runs the whole demo with it.

New in v0.2.1: a Windows build. The directory scan now also says who can schedule the next upgrade while another one is waiting.
