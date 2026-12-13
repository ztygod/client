# Dragonfly Client RDMA

On Linux, dfdaemon can transfer regular, persistent, and persistent-cache pieces
using libfabric verbs.

See the [protocol draft](PROTOCOL.md) for wire and lifetime rules and the
[validation record](VALIDATION.md) for reported results and acceptance steps.

## Build and probe

Default builds need no libfabric installation. Linux without the `rdma` feature
reports `FeatureDisabled`; non-Linux platforms report `UnsupportedPlatform`, even
with all features enabled. Native C is compiled only for Linux with `rdma`.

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

## Enable RDMA in dfdaemon

For a GNU/Linux RDMA build, install the libfabric and verbs runtime on the host
(`libfabric1` and `ibverbs-providers` on Debian). The static musl variants provide
TCP and QUIC. See the [validation record](VALIDATION.md#verified-on-2026-11-30)
for the scope of RISC-V64 testing and the remaining dfdaemon build blocker.

Build on Linux with libfabric >= 1.17 and its verbs provider.

```sh
cargo build --locked --release -p dragonfly-client --bin dfdaemon --features rdma
```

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
  endpoint. Peers without RDMA use their advertised TCP storage address. A
  transfer or digest failure retries once over TCP on the same parent. Local
  storage errors propagate through the usual failure path.
- `require` reports RDMA unavailability or a transfer failure for that parent.
  The task scheduler still controls parent reselection and source downloads.

Omit `listenAddr` on a download-only peer. Keep the listener on a trusted peer
network and validate the provider against the
[protocol lifetime rules](PROTOCOL.md#lifetimes-failure-and-cancellation).

The session and registered-byte limits apply separately to uploads and downloads.
The registered-byte budget includes control buffers and completed Read leases.
Set a budget with room for payloads and control buffers before raising concurrency.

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
