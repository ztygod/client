# Experimental RDMA deployment and reproduction

Use a private lab or trusted peer network. Review the [MR lifetime
contract](PROTOCOL.md#lifetimes-failure-and-cancellation) before binding a
listener. Physical equipment, provider behavior and fabric policy need
validation before enabling this transport in production.

## Build and configure

1. Use the same source revision on both test nodes. Install a C toolchain,
   libfabric development files and verbs provider, then build the experimental
   GNU/Linux daemon. Keep it separate from the standard packaged daemon.

   ```sh
   git rev-parse 'rdma-final-2026-12-25^{commit}'
   rustc -Vv
   cargo rustc --locked --release -p dragonfly-client --features rdma --bin dfdaemon -- -C lto=thin
   readelf -d target/release/dfdaemon | grep -F libfabric.so.1
   ```

2. Run `rdma link show`, `fi_info -p verbs -t FI_EP_MSG`, and the
   [capability example](README.md#build-and-probe) on both nodes. Record the
   guest kernel, provider version, domain, link, MTU and effective service
   memlock limit. Set memlock high enough for concurrent upload and download
   registrations and provider overhead.
3. Use the normal daemon config and reachable Scheduler. Add a concrete
   `storage.rdma.listenAddr` and local `domain` on the uploader. Use
   `prefer` on the uploader and `require` on the downloader when measuring
   pure RDMA. Use `off` with `download.protocol: tcp` on both nodes for TCP.
   Use a download-only RDMA config without a listener if the downloader
   never serves RDMA in that test. Start experimental instances with separate
   directories, addresses and service configuration.
4. Apply the [configuration limits and lab profiles](README.md#rdma-configuration)
   explicitly. For a clean TCP-only rollback, set both peers to `off` and
   restart them with the standard binary or the experimental binary in off
   mode. Confirm TCP peer metrics and that the RDMA listener is gone.

## Reproduce the measurements

Recover the revision and verify the [evidence checksums](../docs/rdma-evidence.sha256)
from the repository root with `shasum -a 256 -c docs/rdma-evidence.sha256`.
Inspect the archived scripts before use. Their SSH destinations, directories,
fixture services and fault-injection rules refer to a dedicated private lab.

| Run | Instructions and checks |
|---|---|
| Native diagnostic | Follow [two-host diagnostic](README.md#two-host-diagnostic) and retain both exit statuses, byte/checksum output and resource snapshots. |
| Acceptance matrix | Use the [Storage matrix commands](VALIDATION.md#storage-piece-benchmark). Preserve raw CSV, stderr, complete settings, and the original failed/retried runs. Baseline tags and timeout settings are listed in the [final report](../docs/rdma-final-report.md). |
| Optimization A/B | Use the README and run commands in the Phase 1 and Phase 2 archives. Vary only the limits under test. Keep the 5-second test setting and retain every attempt, including failures. |
| Full daemon and crossover | Follow [daemon reference commands](VALIDATION.md#full-daemon-reference-and-fault-cases) or the Phase 3 archive's `daemon-pair.sh` and `pair/` case drivers. Hold source payload, disk policy, logging, caps, Scheduler and binary constant within each intended comparison. Reverse the first run in each successive pair. Use `--disable-back-to-source`, verify SHA-256, parent upload bytes and the downloader's remote-peer and fallback counts. A source stat probe is recorded separately from payload downloads. |
| Mixed Storage and fault injection | Use Phase 3 archive `soak.sh`, `fault-soak.sh`, and the resource sampling scripts. Keep management access out of the injected path. Limit blocking to the two lab peers and verify rule removal after the trial. Record all attempted pieces and use monotonic timing if guest clocks jump. |
| Platform regression | Use Phase 3 archive `regression/linux.sh`, `regression/riscv64-core.sh` and `regression/riscv64-daemon.sh` with their logged toolchain and network setup. The macOS check is `cargo test --locked -p dragonfly-client-rdma --all-targets --all-features`. |

Use `set -o pipefail` for logs collected with `tee`. Save revision,
build commands, generated YAML, binary SHA-256 or Build ID, stdout/stderr,
metrics, CPU/RSS, QP/MR, network counters and all failure samples. Retain raw
trials and state how invalid runs were classified. Keep failure rates separate
from eligibility and TCP fallback counts.

For tail latency, correlate fixed Prometheus phase/outcome metrics with
`dragonfly_rdma_perf=debug`, per-QP events and network counters sampled for
the same interval. When recovering from endpoint failures, verify that
session and registration gauges settle and inspect `rdma_cleanup_failures`.
For a repeat crash, preserve the PID, signal, Build ID and symbolized stack
and inspect the system's existing core handler and process core limit.
