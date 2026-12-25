# Dragonfly RDMA review notes

## Scope

Dragonfly Client can use libfabric verbs to fetch pieces from a peer on a
trusted RDMA network. The versioned wire exchange carries the request, the
export metadata, and the Release/ACK. Regular, persistent, and persistent
cache pieces use the same transport. The receiver verifies the full piece
through the existing Storage path. Deployment keeps the existing
`off`, `prefer`, and `require` policies.

The acceptance snapshot is `rdma-validated-2026-12-24`. Phase 1
(`rdma-phase1-optimized-2026-12-24`) adds opt-in client-wide admission by
piece count and payload bytes. Phase 2 (`rdma-phase2-optimized-2026-12-24`)
adds an opt-in native Read size limit. Phase 3 verifies the performance
comparison and hardens the segmented path's cancellation and tests.

## Invariants to review

- One logical piece retains a single destination MR and remote export. Each
  sequential segment uses the matching local and remote offset. The owner
  may reuse the context once the corresponding completion has retired.
- The native transaction carries one deadline through every segment.
  Publication requires the final matching CQ completion. Only then can the
  receiver send Release. Pending provider-owned resources stay allocated
  through errors until endpoint teardown permits cleanup.
- Cancellation from the Read consumer drains accepted operations before
  the wrapper returns `Cancelled`. A failed remote transaction or
  a timeout uses the existing failure and cleanup path. The admission
  owner keeps its permits while native work can still be executing.
- Admission and native registration limits remain separate. Registered
  bytes can include completed data held by the Storage writer. Defaults
  keep all three tuning knobs disabled.

Reviewers can inspect the ownership rules in
[PROTOCOL.md](../dragonfly-client-rdma/PROTOCOL.md), the code in
[reads.rs](../dragonfly-client-rdma/src/session/reads.rs), and the
[configuration](../dragonfly-client-rdma/README.md).

## Evidence

| Check | Measured result |
|---|---|
| Phase 1, 4 MiB Storage with 32 offered | 33.31 to 213.44 MiB/s using two active pieces, 183/384 to 0/384 failures |
| Phase 2, 16 MiB Storage with 32 offered | 31.71 to 328.68 MiB/s with a 4 MiB Read limit at two active pieces, 265/384 to 0/384 failures |
| Phase 3, 4 MiB daemon crossover | 10/10 per version, 255.23 and 253.09 MiB/s, 2,560 successful RDMA pieces across both versions |
| Phase 3, 16 MiB full daemon | 5/5 TCP and 5/5 RDMA, 287.64 and 258.60 MiB/s respectively |
| Phase 3, 30-minute mixed Storage workload | 71,376 attempts, 465.98 GiB verified, all 20 failures associated with the three injected peer-RXE outages, resources released after idle |
| Phase 3, RISC-V64 | Three parallel passes of 50 RDMA crate tests on QEMU, plus full daemon cross-build and off/prefer/require startup checks |

The experiments used two UTM Ubuntu aarch64 guests with RXE and libfabric
1.17. The RDMA cells used direct RDMA or daemon `require`. Every successful
daemon output matched the fixture SHA-256. The capture tied RXE retry PSNs
to gaps before the uploader's virtio capture point. The precise source
inside the uploader remains open. The observed QP EINVAL came from
provider capability probing over RXE's measured inline limit. The
historical process crash has no confirmed stack or cause.

Use the [third-stage report](rdma-performance-phase3-2026-12-24.md) and
its evidence bundle for stage timings, failure logs, resource traces, and
commands. Hardware verbs testing, multi-Peer contention, and adaptive
admission remain separate validation items. The crossover compares code
versions under one environment and does not establish hardware
performance or universal RXE settings.
