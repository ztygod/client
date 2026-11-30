# RDMA validation record

The [OSPP project page](https://summer.ospp.ac.cn/org/prodetail/2672e0087?lang=zh&list=pro)
lists RISC-V64 and calls for a real RoCE or InfiniBand configuration and a
same-condition TCP/RDMA comparison.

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

## Historical prototype report

Recorded on **2026-11-17**. This date records the developer's progress report;
individual test execution dates were not supplied. The results below are
developer-reported, not a newly executed test run or a complete raw-log archive.

## Standalone prototype reported on 2026-11-17

The source reviewed for this record is `5cbdaf26c4cbbf138fbe0c404114e3b32429ce78`
(`feat: finish rdma`). This is a source reference, not confirmation that every
reported test ran against that exact revision.

- Rust transport crate with a C shim calling libfabric.
- Public transport: `verbs` provider, connection-oriented `FI_EP_MSG` endpoints.
- Application control messages: `fi_send` / `fi_recv`.
- Payload transfer: one-sided RDMA Read using `fi_read` and exported memory-region
  metadata. Read completion is checked before exposing completed data.
- Native session handles stay on their owner thread; an async worker provides a
  bounded submission boundary. Resource budgets limit sessions and registered/
  reserved allocations.
- Default exports remain retained until successful endpoint close. Early release
  is an explicit unsafe API requiring a valid trusted-peer quiescence protocol;
  its hardware/provider safety is not established by these reported tests.

See [README](README.md) for API, ownership, build and diagnostic instructions.
This prototype used its own diagnostic wire format. Commit `90c53ac` added the
application integration described in the [protocol draft](PROTOCOL.md).

## Reported environment and completed functional tests

| Layer | Reported configuration |
| --- | --- |
| Host | Mac, ARM64 |
| Virtualization | UTM |
| Guest | Ubuntu 24.04, ARM64 |
| RDMA device | Soft-RoCE (RXE), used through libfabric verbs |
| Physical RoCE / InfiniBand NICs | Not used |

| Scenario | Reported result | Scope |
| --- | --- | --- |
| Two processes inside one Ubuntu VM | RDMA Read passed: 16 consecutive 4 MiB reads, 64 MiB total, with data verification | Single-VM functional validation; 64 MiB is cumulative traffic, not one 64 MiB Read |
| Single-VM lifecycle testing | Connection rotation and resource cleanup completed | No raw resource-counter series or exact release-mode flags supplied |
| Two Ubuntu VMs | Bidirectional IP connectivity verified; cross-VM RDMA data transfer completed | Separate from the single-VM 4 MiB x 16 result; cross-VM sizes/counts were not supplied |

These results establish reported functional progress on virtualized RXE. They do
not establish physical NIC offload, real-fabric throughput/CPU benefits, complete
fault coverage, RISC-V64 execution, or Dragonfly end-to-end piece correctness.
No throughput, latency, CPU, speedup or complete-test-suite pass count is claimed
by this record.

The same progress and open design questions were posted in
[client#1926](https://github.com/dragonflyoss/client/issues/1926#issuecomment-6948343423).
That comment is a progress/discussion record, not raw test evidence or maintainer
approval of the protocol.

## Evidence to archive

For each completed or future run, retain:

- Exact tested Git commit and local changes, build profile/features, commands on
  both endpoints, execution date, and process exit codes.
- Guest kernel, Rust and libfabric versions, selected provider/domain, and RXE
  configuration. For hardware runs, also record NIC, driver, firmware and link.
- Whether endpoints are processes in one VM, separate VMs on one Mac, or separate
  physical hosts; record the applicable VM networking topology.
- Payload size, request count, seed/data-verification method, timeout, resource
  limits, and whether the diagnostic's `--release-exports` flag was enabled.
- Both endpoints' output, including verification, connection rotation, cleanup
  and resource counters where available. Record failures as well as successes.

Exact tested revisions, command lines, libfabric/kernel versions and raw logs
have not yet been attached to this document. Populate them from saved outputs or
an explicitly recorded rerun; example commands in README are not historical logs.

## Remaining validation and acceptance

1. **Design review.** Review the Vortex adaptation, capability discovery and
   release rules in [client#2193](https://github.com/dragonflyoss/client/issues/2193).
   Run the regular, persistent and persistent-cache paths through dfdaemon on
   the selected verbs deployment.
2. **Business fault and compatibility tests.** Cover feature/device absence,
   incompatible capabilities, connection failure, transfer interruption, peer exit,
   cancellation, storage errors, late writes, terminal errors after the final data
   block, and bounded retries. Assert final bytes, metadata and notifications;
   preserve TCP/QUIC behavior.
3. **Physical hardware.** Validate at least one supported verbs configuration on
   real RoCEv2 or InfiniBand NICs, including concurrent transfer, timeout, teardown
   and cleanup. Keep those results separate from RXE results.
4. **Target architecture.** Confirm the project's RISC-V64 build/link/runtime
   acceptance scope and test it on the required environment. ARM64 VM results do
   not establish RISC-V64 support.
5. **TCP/RDMA comparison.** Use the same servers, data source, network conditions
   and integrity policy. Cover 64 KiB, 1 MiB, 4 MiB and 16 MiB pieces at 1, 8 and
   32 concurrent business requests, with at least three independent runs per
   combination (72 runs for both transports). Agree on a reference workload,
   such as 4 MiB at concurrency 32, before acceptance measurements. Record useful
   throughput, latency, both endpoints' CPU/resource use and run-to-run variation.
   Distinguish transport microbenchmarks from full verified Dragonfly downloads.
6. **Resource stability.** Exercise repeated downloads, connection reuse/rotation,
   slow consumers, resource pressure and shutdown. Check bounded resource usage
   and distinguish expected caches/held leases from cleanup failures.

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

The matrix has 72 trials by default. Each download checks the fixture digest
and uses Storage to verify and persist every piece into a fresh directory.
Protocol order alternates across repeats. The CSV includes the trial start,
elapsed time, throughput, per-piece p50 and p95 latency, and downloader CPU
time. The summary reports mean throughput and population standard deviation.
Join the uploader CPU and RSS samples against the trial time ranges. Record
revision, toolchain, provider and domain, system architecture, NIC and
firmware, link speed and run settings alongside the CSV. The runner fails on a
transport, checksum or write error, keeping fallback out of the RDMA samples.

The Storage benchmark covers 64 KiB, 1 MiB, 4 MiB and 16 MiB. The current
`dfget` minimum piece length is 4 MiB. The 64 KiB and 1 MiB results therefore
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

Run the physical hardware and RISC-V64 runtime cases in the corresponding
environments. The prototype's RXE results and software provider tests are
recorded separately from those acceptance runs.
