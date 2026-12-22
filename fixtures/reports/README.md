Expected reports for the golden test, produced by
`cargo run -p lever-graph --example report_offline -- <contract-id>` from the recorded
responses in `../rpc` (recorded from 20 to 22 Dec 2026) and the Wasm cache.

Before pinning, the key facts in each (whether the code can be replaced, every role
address, and the signers and thresholds behind it) were checked by hand against
`stellar contract read`, Horizon and an independent parse of the Wasm imports.
The candidate admin function lists were not checked line by line.
