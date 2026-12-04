# Resource budget and observations

## Baseline (measured at start)

- MemAvailable: ~5.7 GiB.
- Swap: 510/512 MiB used; treat as warning, not capacity.
- Load average: 0.35 / 0.65 / 0.74.
- Disk: 37 GiB free on `/`.
- 6 vCPUs; 63 pre-existing containers.
- Existing task target: `.task-target` (~1.4 GiB before this pass).

## Task policy

- `CARGO_BUILD_JOBS=1`; Rust tests `--test-threads=1`.
- Node tests `--test-concurrency=1`, `NODE_OPTIONS=--max-old-space-size=1024`.
- No tmpfs/RAM datasets; no container created.
- One heavy operation at a time.

## Observed

- SOS test suite runtime ~1.1 s after compile.
- DX full capabilities suite ~68 s, 279 tests, no OOM.
- No production restart, migration, notification, or database write.
