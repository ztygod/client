# Draft PR description

## Add an experimental libfabric verbs data path for peer pieces

Integrate a Linux-only, opt-in RDMA downloader and listener with the Storage
peer path. Retain existing scheduler behavior and use initial gRPC metadata
for RDMA endpoint discovery. Use versioned control frames for Request,
Ready/Error and Release/ACK, and one-sided Reads for the payload. The
existing Storage path verifies and publishes the full logical piece.

The patch includes resource budgets, session reuse, cancellation and failure
cleanup, `off/prefer/require`, and one eligible peer TCP retry in `prefer`.
Outgoing piece/byte limits and a native Read size cap are configured
independently. All three tuning knobs default to zero and the transport
defaults to off. Standard builds retain their portable paths.

### Validation

- Two Ubuntu aarch64 RXE guests and libfabric 1.17. The baseline Storage
  matrix contains 72 completed trials, with original failures retained
  separately and configuration differences documented.
- 4 MiB regression comparison across 10 crossover pairs averaged 255.23 and
  253.09 MiB/s for the Phase 1 and Phase 2 daemon builds. Both completed
  1280 RDMA pieces, with no fallback. Final Phase 3 builds passed
  separate 4 MiB and 16 MiB smoke tests.
- Linux aarch64 Client/config/RDMA/Storage tests and macOS portable tests
  passed. RISC-V64 GNU daemon cross-built and exercised startup policy under
  QEMU. Dual-peer functional tests covered all piece kinds, integrity,
  fallback, peer loss and resource cleanup.
- The 30-minute three-size Storage workload completed 71,356 of 71,376
  attempts. The 20 failures occurred during the injected peer-RXE outages.

### Review focus

Review control framing and the Release safety contract, then session/MR
ownership and strict fallback policy. Hardware key revocation, physical
RISC-V64 data transfer, multi-Peer contention and adaptive admission remain
open. Keep the experimental feature off by default.

Public evidence attachments and the base branch will be selected after review.
Tracks [client#2193](https://github.com/dragonflyoss/client/issues/2193).
