# RDMA architecture

Scheduler selects a parent through the existing control plane. The parent's
piece-sync RPC can advertise an experimental RDMA endpoint through gRPC
metadata. Storage chooses the data path according to its transport policy.
The [wire protocol](PROTOCOL.md) defines the discovery and control exchange.

```mermaid
sequenceDiagram
    participant D as Downloader Storage
    participant S as Scheduler
    participant P as Uploader Storage
    D->>S: Request a parent
    S-->>D: Parent candidate
    D->>P: Sync pieces over gRPC
    P-->>D: Piece metadata and optional RDMA address
    D->>P: Request piece on verbs session
    P-->>D: Ready with export information
    D->>P: One or more native Reads
    D->>P: Release after final matching completion
    P-->>D: Acknowledge after deregistration
    Note over D: Verify full piece, write and publish completion
    D->>S: Enqueue completion report
```

- **Storage** handles mode policy, optional outgoing admission, session
  checkout, checksums and file writes. Idle compatible sessions can be reused.
  The attempt's piece claim protects the destination range through verification
  and an eligible fallback. Pool return depends on a successful native
  transaction and cleanup.
- **Session worker** owns the native session on its worker thread. Once active,
  it retains outgoing admission permits even if the waiting async caller drops.
  Each connection handles one piece transaction at a time.
- **RDMA crate and C shim** wrap libfabric discovery, endpoint, EQ/CQ and MR
  operations. Native ownership follows CQ completion and successful close.
  Upload/download budgets independently bound sessions and bytes. Detached
  leases remain charged until Storage drops its final owner.
- **Platform boundary** builds native verbs code only on Linux with the
  `rdma` feature. Other builds retain portable discovery and error paths.
  The stable transport defaults continue to use the configured socket path.

A segmented Read uses one destination allocation and registration for the full
logical piece. The next segment reuses its context after the matching CQ
completion. Address and buffer offsets advance together. The one transaction
deadline applies across segments and Release/ACK. Outgoing admission and native
registration budgets account for different lifetimes.

See [deployment and troubleshooting](DEPLOYMENT.md) for policy, observability
and operating constraints.
