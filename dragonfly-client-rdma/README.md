# Dragonfly Client RDMA

On Linux, dfdaemon can transfer regular, persistent, and persistent-cache pieces
using libfabric verbs.

See the [architecture](ARCHITECTURE.md), [protocol draft](PROTOCOL.md),
[deployment and reproduction guide](DEPLOYMENT.md), and
[final validation report](../docs/rdma-final-report.md).

## Build and probe

Default builds need no libfabric installation. Linux without the `rdma` feature
reports `FeatureDisabled`; non-Linux platforms report `UnsupportedPlatform`, even
with all features enabled. Native C is compiled only for Linux with `rdma`.
The standard DEB, RPM, TAR and Docker releases leave the feature disabled.

```bash
cargo run -p dragonfly-client-rdma --example check_rdma_capabilities
```

On the target Linux host, install libfabric >= 1.17 and a C compiler:

```bash
sudo apt-get install build-essential pkg-config libfabric-dev libfabric-bin
cargo run -p dragonfly-client-rdma --features rdma --example check_rdma_capabilities -- --domain mlx5_0
cargo run -p dragonfly-client-rdma --features rdma --example check_rdma_capabilities -- --open-resources
```

Use the libfabric domain name, which may differ from the interface name. A
probe result identifies a local candidate. Session setup checks compatibility
again. Set `PKG_CONFIG_PATH` for a custom libfabric installation.

## Build an experimental RDMA dfdaemon

For a GNU/Linux RDMA build, install the libfabric and verbs runtime on the host
(`libfabric1` and `ibverbs-providers` on Debian). The static musl variants provide
TCP and QUIC. See the [validation record](VALIDATION.md#full-client-risc-v64-validation)
for the scope of RISC-V64 cross-build and emulation testing.

Build on Linux with libfabric >= 1.17 and its verbs provider.

```sh
cargo build --locked --release -p dragonfly-client --bin dfdaemon --features rdma \
  --target-dir target/rdma
readelf -d target/rdma/release/dfdaemon | grep -F '[libfabric.so.1]'
```

Keep this binary separate from standard release and packaging inputs.
Do not enable the experimental transport in production until the community
confirms the safety contract and the target verbs provider's behavior is
analyzed and validated on physical hardware.

## RDMA configuration

Configure the RDMA interface on each serving peer. Use a concrete address on
the trusted peer network. The optional domain is the local libfabric domain.

```yaml
storage:
  rdma:
    mode: prefer
    listenAddr: "192.168.50.10:65007"
    domain: mlx5_0
    timeout: 5s
    maxSessions: 32
    maxRegisteredBytes: 256MiB
```

- `off` is the default and uses `download.protocol`.
- `prefer` attempts RDMA when the selected parent advertises a compatible
  endpoint, local RDMA is available, and the piece is between one byte and
  64 MiB inclusive. Otherwise it uses the configured TCP/QUIC path,
  including its existing host-address fallback. An RDMA transport or
  integrity failure can retry once at the same parent's advertised TCP
  storage endpoint. Cancellation, local storage failures, and explicit peer
  application errors do not trigger that retry.
- `require` reports RDMA unavailability or a transfer failure for that parent.
  Out-of-range lengths are rejected before opening an RDMA session.
  The task scheduler still controls parent reselection and source downloads.

Omit `listenAddr` on a download-only peer. Keep the listener on a trusted peer
network and validate the provider against the
[protocol lifetime rules](PROTOCOL.md#lifetimes-failure-and-cancellation).

The session and registered-byte limits apply separately to uploads and downloads.
The registered-byte budget includes control buffers and completed Read leases.
Storage drops completed Read registrations before pooling a connection. The
payload remains charged until Storage drops the last lease. Storage does not
cache deregistered export allocations across connections.
Set a budget with room for payloads and control buffers before raising concurrency.

Outgoing RDMA can be limited independently with `maxInFlightPieces` and
`maxInFlightBytes`. Both default to zero, which leaves existing admission
behavior in place. The piece cap cannot exceed `maxSessions`. The byte cap is
an exact payload limit (maximum 4 GiB minus one byte). If either cap is set,
the RDMA timeout covers admission, session checkout, I/O and release. A piece
larger than the byte cap fails immediately under the normal RDMA mode policy.
The native registration budget still accounts for control buffers and data
held by Storage after the transfer has left admission.

For the measured 4 MiB Soft-RoCE workload, `maxInFlightPieces: 2` and
`maxInFlightBytes: 8MiB` provide a starting point. See the
[performance analysis](../docs/rdma-performance-2026-12-24.md) for throughput,
tail latency and failure rates at higher offered concurrency.

`maxReadBytes` limits one native RDMA Read without changing the logical piece.
It defaults to zero (one Read per piece). With a nonzero limit, the client
issues sequential Reads against the same remote export and local registration,
releases the export after the last completion, and gives Storage one complete
lease to verify. All Reads share the original transaction deadline. On the
measured cross-VM 16 MiB Soft-RoCE workload, `maxReadBytes: 4MiB` improved
stability. The [phase 2 results](../docs/rdma-performance-phase2-2026-12-24.md)
include same-host behavior and the 8 MiB alternative.

These profiles match the measured two-VM RXE workload.

| Logical piece | `maxInFlightPieces` | `maxInFlightBytes` | `maxReadBytes` |
|---|---:|---:|---:|
| 4 MiB | 2 | 8MiB | 0B |
| 16 MiB | 2 | 32MiB | 4MiB |
| Mixed up to 16 MiB | 2 | 32MiB | 4MiB |

The outgoing byte cap must accommodate the largest eligible piece. Keep
`maxRegisteredBytes` high enough for active payloads, control MRs and leases
still held by disk writes. A smaller `maxReadBytes` still uses one allocation
and one MR for the full piece. The cap does not reduce its admission charge.
`maxInFlightPieces` must be at most `maxSessions`, `maxInFlightBytes` is at most
4 GiB minus one byte on the supported 64-bit targets, and `maxReadBytes` is at
most 64 MiB. Zero retains the default for each of the three knobs.

The `rdma_download_phase_seconds` histogram groups admission, checkout,
native connect and worker transfer time by a fixed outcome. Checkout includes
connect time. The `rdma_read_operations` histogram counts native operations in
a completed logical Read before release and disk validation. The existing
download outcome counter remains the source for successful pieces and TCP
fallbacks. The resource gauges cover native sessions and registered or
reserved memory. The mixed-piece Storage soak also reports active admission
permits, including piece slots held by byte waiters.

Set the tracing filter `dragonfly_rdma_perf=debug` to record per-piece
stages. For the Storage benchmark, set `D7Y_RDMA_PERF=1` and collect stderr
with the CSV output. The example accepts `--protocol rdma` for an RDMA-only
run and emits all attempted piece outcomes, including errors.

The `rdma_download_piece_total` metric has an `outcome` label for success,
unavailability, transfer fallback, digest fallback, and failure. The
`rdma_sessions`, `rdma_registered_bytes`, `rdma_registered_regions`,
`rdma_cached_export_bytes` and `rdma_cleanup_failures` gauges report resource
usage by `direction` during metrics scrapes.

The [acceptance and benchmarking procedure](VALIDATION.md#storage-piece-benchmark)
contains the reproducible TCP/RDMA matrix and full-daemon reference case.

A native close failure can leave resources retained. Monitor
`rdma_cleanup_failures` and restart the service if the resources cannot be
recovered.

## Two-host diagnostic

Use two Linux hosts with working verbs interfaces, or Linux guests with RXE
for functional testing. Replace the example address and domains with the
uploader's RDMA address and each host's local libfabric domain.

On the uploader, run the server:

```bash
cargo run -p dragonfly-client-rdma --features rdma --example verify_read_export_lifecycle -- \
  server --address 192.0.2.10 --port 7471 --domain mlx5_0 --timeout-secs 60
```

On the downloader, run the client:

```bash
cargo run -p dragonfly-client-rdma --features rdma --example verify_read_export_lifecycle -- \
  client --address 192.0.2.10 --port 7471 --domain mlx5_1 \
  --size 4194304 --seed 42 --timeout-secs 60
```

Both processes should print `VERIFIED` with matching byte counts and checksums
and exit zero. The client compares every byte against deterministic data.
Try 1, 4096 and 4194304 bytes with different seeds.

To exercise rotation, add `--registered-bytes 10485760` to the server command
and `--requests 128` to the 4194304-byte client run. The default retains exports
until connection close. For a separate trusted-peer early-release run, add
`--release-exports` to the server command and record the registered bytes,
regions and cached bytes printed after each request. Missing or mismatched
releases retain exports until endpoint close.

## Tests

```bash
cargo test --locked -p dragonfly-client-rdma --all-targets
cargo test --locked -p dragonfly-client-rdma --all-features --all-targets
cargo clippy --locked -p dragonfly-client-rdma --all-targets --all-features -- -D warnings
```

On macOS, all-feature tests exercise the portable paths. Linux feature tests
also exercise native resource ownership and sessions against libfabric's
software TCP provider. Use the target verbs deployment for hardware and
performance validation.

Native lifetime, completion and error contracts follow the libfabric 1.17 manuals
for [Endpoints](https://ofiwg.github.io/libfabric/v1.17.0/man/fi_endpoint.3.html),
[MR](https://ofiwg.github.io/libfabric/v1.17.0/man/fi_mr.3.html),
[CQ](https://ofiwg.github.io/libfabric/v1.17.0/man/fi_cq.3.html) and
[EQ](https://ofiwg.github.io/libfabric/v1.17.0/man/fi_eq.3.html).
