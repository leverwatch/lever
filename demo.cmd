@echo off
rem Lever demo for Windows: the same steps as demo.sh, which explains them.
setlocal
cd /d "%~dp0"
if not defined LEVER if exist lever.exe (set "LEVER=lever.exe") else (set "LEVER=target\release\lever.exe")

echo.
echo ==== 0. Contract code: fetched from mainnet by hash, each checked by SHA-256 ====
"%LEVER%" fetch-wasm || exit /b 1

echo.
echo ==== 1. Soroswap aggregator v3 (recorded 20 to 22 Dec 2026) ====
"%LEVER%" scan CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4 --offline || exit /b 1

echo.
echo ==== 2. Blend lending pool "Fixed" (recorded 20 to 22 Dec 2026) ====
"%LEVER%" scan CAJJZSGMMM3PD7N33TAPHGBUGTB43OC73HVIK2L2G6BNGGGYOSSYBXBD --offline || exit /b 1

echo.
echo ==== 3. What protocols say vs what the chain shows (manifests drafted from public docs) ====
"%LEVER%" check manifests/examples/blend.json --offline || exit /b 1
"%LEVER%" check manifests/examples/soroswap.json --offline || exit /b 1
"%LEVER%" check manifests/examples/aquarius.json --offline || exit /b 1

echo.
echo ==== 4. A manifest signed on chain by the contract's own admin (Lever's testnet demo protocol) ====
"%LEVER%" check manifests/demo-protocol.json --network testnet --offline --wasm-dir fixtures/wasm/own || exit /b 1

echo.
echo ==== 5. Live: the aggregator right now ====
"%LEVER%" scan CARVQXFP4JF5ELLXUMQ6DALR346YVGBMQOHB4ENA7SSVXAYABXLBDDC4 --no-simulate || echo Live read failed (network or RPC limits); the recorded results above still stand.

echo.
echo ==== 6. Live: what the aggregator's admin key has done (Horizon history) ====
"%LEVER%" activity GAYID3HFPR7XC7CIOYOEVEHZ6A2MDEYIUEA4BAWAB2OBSSYHQHRIPPER || echo Live read failed (network or Horizon limits); the recorded results above still stand.

echo.
echo ==== 7. Live: what Blend's "Fixed v2.1" pool holds, priced by the oracle the pool itself uses ====
"%LEVER%" holdings CBAKAZUEJBAFA2DCGBRS2WKJT3FNIMJBHTFL76AY7XMAVEINQNNIQWAO || echo Live read failed (network or RPC limits); the recorded results above still stand.
