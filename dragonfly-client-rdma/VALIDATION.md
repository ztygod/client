# RDMA validation record

Historical results and acceptance procedures for
[OSPP 2672e0087](https://summer.ospp.ac.cn/org/prodetail/2672e0087?lang=zh&list=pro).

## Verified on 2026-11-30

This run used the working tree based on `90c53ac`, including the validation
and resource-limit changes documented here.

| Environment | Result |
| --- | --- |
| RISC-V64 Linux GNU, Rust 1.88, Zig 0.15.1 and Debian libfabric 2.1.0 | The RDMA diagnostics and library test binary cross-compiled and linked. The capability example is a RISC-V64 ELF executable linked to `libfabric.so.1`. |
| QEMU RISC-V64 7.2.22 user mode in an ARM64 Linux container | The capability example reported unavailable verbs hardware as expected. All 48 native RDMA crate tests passed, including the libfabric TCP software-provider runs. |
| Linux ARM64, libfabric 1.17.0 | The five C shim sources passed GCC syntax checking with warnings treated as errors. |
| macOS ARM64 loopback | The Storage benchmark completed 24 TCP smoke trials using the four piece sizes, concurrency 1 and 2, and three repeats. All requested pieces passed Storage verification and all 24 CSV rows were present. |

The emulator validates the RISC-V64 userspace ABI, shared-library loading and
software-provider behavior. The physical verbs cases and real performance
matrix require the deployment environment described below.

The full `dfdaemon` RISC-V64 build remains blocked by `ring 0.16.20`, which the
branch base `2d8d1a9` already pulls in through `rcgen 0.12.1` and
`x509-parser 0.15.1`.

For a native RISC-V64 Linux rerun, install the target distribution's
`libfabric-dev` and `pkg-config`, then run:

```sh
cargo build --locked -p dragonfly-client-rdma --features rdma --examples
cargo test --locked -p dragonfly-client-rdma --features rdma --lib
```

## Reported RXE prototype results

The [2026-11-17 progress report](https://github.com/dragonflyoss/client/issues/1926#issuecomment-6948343423)
describes the standalone diagnostic with a Mac ARM64 host, UTM and Ubuntu 24.04
ARM64 guests using libfabric verbs over Soft-RoCE (RXE).

| Scenario | Reported result |
| --- | --- |
| Two processes in one VM | Verified 16 consecutive 4 MiB Reads (64 MiB total), connection rotation and cleanup. |
| Two VMs | Verified IP connectivity and RDMA data transfer. Payload sizes and counts were unspecified. |

`5cbdaf26` is the prototype source reference. The exact tested revision,
commands, release-mode flags and raw logs were unspecified. These were
functional diagnostic runs. Commit `90c53ac` subsequently added the application
protocol. Physical offload, provider revocation, full-daemon fault behavior
and performance require separate measurements.

For each rerun, record the exact revision and local diff, commands and exit
codes on both endpoints, guest and network topology, kernel, Rust and
libfabric versions, provider/domain and resource limits. Archive both
endpoints' output, counters and applicable NIC, driver, firmware and link
details. Record whether `--release-exports` was enabled for diagnostic runs.

## Remaining validation and acceptance

- Confirm Vortex adaptation, discovery and release rules in
  [client#2193](https://github.com/dragonflyoss/client/issues/2193).
- Validate the regular, persistent and persistent-cache paths, including
  feature/device absence, incompatible peers, storage errors, late writes,
  terminal errors after the final block and bounded retries. Use the
  [full-daemon fault cases](#full-daemon-reference-and-fault-cases) and assert
  final bytes, metadata and waiter notifications.
- Run concurrent transfer, timeout, teardown and cleanup on one supported
  physical RoCEv2 or InfiniBand setup. Check resource usage under repeated
  transfers, slow consumers and shutdown. Record physical and RXE results
  separately.
- Validate full-daemon build, link and runtime on RISC-V64.
- Run the [Storage matrix](#storage-piece-benchmark) and
  [full-daemon reference](#full-daemon-reference-and-fault-cases). Keep transport
  measurements separate from full verified downloads.

The default dfdaemon budget is 256 MiB in each direction. At 32 concurrent
requests, 4 MiB pieces take 128 MiB and 16 MiB pieces take 512 MiB before control
buffers and additional held buffers. For the larger cases, set and record a
budget with headroom on both hosts.

## Storage piece benchmark

Run the fixture on a Linux uploader and the download matrix on a Linux
downloader. Use the same uploader, destination filesystem, link, fixture and
checksum policy for both protocols. The uploader address below is an example
and must be replaced with the address of its RDMA interface.

```sh
cargo build --locked --release -p dragonfly-client-storage --features rdma \
  --example benchmark_peer_pieces
```

On the uploader, seed the fixture and start both listeners. Use the printed PID
to sample the uploader with `pidstat -H -u -r -p <PID> 1` into a timestamped log.

```sh
target/release/examples/benchmark_peer_pieces serve \
  --tcp-addr 192.0.2.10:65008 --rdma-addr 192.0.2.10:65009 \
  --work-dir /mnt/benchmark
```

On the downloader, run the matrix. Both commands use the same sizes and piece
count by default. If you change either, pass the same value to both commands.

```sh
target/release/examples/benchmark_peer_pieces run \
  --tcp-addr 192.0.2.10:65008 --rdma-addr 192.0.2.10:65009 \
  --work-dir /mnt/benchmark > piece-runs.csv 2> piece-summary.log
```

The default matrix has 72 trials across both protocols, with four piece sizes
(64 KiB, 1 MiB, 4 MiB and 16 MiB), concurrency 1, 8 and 32, and three repeats.
Each trial verifies the fixture and persists every piece into a fresh
directory. Protocol order alternates across repeats. The CSV includes the trial start,
elapsed time, throughput, per-piece p50 and p95 latency, and downloader CPU
time. The summary reports mean throughput and population standard deviation.
Join the uploader CPU and RSS samples against the trial time ranges. Record
revision, toolchain, provider and domain, system architecture, NIC and
firmware, link speed and run settings alongside the CSV. The runner fails on a
transport, checksum or write error, keeping fallback out of the RDMA samples.

The current `dfget` minimum piece length is 4 MiB. The 64 KiB and 1 MiB results
describe Storage transport behavior.

## Full-daemon reference and fault cases

Use a source fixture of at least 128 pieces, one scheduler and the same
uploader and downloader for both modes. Seed each trial's task on the
uploader, use a fresh task ID on the downloader, and set
`download.concurrentPieceCount: 32`. For each protocol run the 4 MiB case at
least three times with `dfget --piece-length 4MiB --disable-back-to-source`.
Use `storage.rdma.mode: off` plus `download.protocol: tcp` for TCP and
`storage.rdma.mode: require` for RDMA. Compare the output SHA-256 with the
fixture, verify that the downloader used the intended peer and archive daemon
metrics before and after each trial. Record wall time and both peers' CPU
usage under the same filesystem and cache policy.

| Case | Expected evidence |
| --- | --- |
| `prefer` with an older parent | The parent still offers its TCP storage endpoint. The file matches the fixture and the RDMA unavailable outcome increases. |
| `prefer` with an unreachable RDMA listener | The file matches the fixture, peer TCP serves the retry, and the transfer fallback outcome increases. |
| Parent exits during an active Read | The incomplete piece is not published as finished. A subsequent successful parent attempt writes from the start of the piece. |
| `require` with an incompatible endpoint | The selected parent reports an RDMA failure. No TCP fallback is attempted for that piece. |
| Simultaneous pieces and shutdown | Resource gauges stay within their directional budgets and cleanup failures remain at zero after the traffic stops. |
