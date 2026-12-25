# RDMA piece protocol v1

This wire format is under review in
[client#2193](https://github.com/dragonflyoss/client/issues/2193). The
[tagged messaging RFC](https://github.com/dragonflyoss/design/pull/21)
proposes a separate transport.

## Discovery and selection

An enabled server publishes `dragonfly-rdma-v1-address` as initial gRPC
metadata on `SyncPieces`, `SyncPersistentPieces` and
`SyncPersistentCachePieces` after the verbs listener binds. The value is a
numeric socket address, including the port and IPv6 brackets when needed. The
version in the header identifies the wire format and the verbs provider.
Scheduler and `dragonfly-api` messages keep their existing fields.

The downloader probes for a local verbs candidate at startup. It uses the
RDMA path only for a parent that advertised the v1 header. Session setup
validates the address-specific libfabric result. Older peers continue to use
the existing piece-sync response fields. If RDMA cannot be selected locally
or for the parent, or the piece exceeds 64 MiB, `prefer` uses the configured
TCP/QUIC path including the existing host-address fallback. After an RDMA
transport or integrity failure it can retry once from byte zero of the
piece at the same parent's advertised TCP storage endpoint. Explicit peer
application errors, local storage errors, and cancellation do not retry. A peer using
`require` reports the RDMA failure for that attempt without TCP fallback.

## Message sequence

Each `FI_EP_MSG` connection has one active piece transaction. Each `fi_send`
and `fi_recv` carries one control frame. Integers in the RDMA fields use network
byte order. The downloader fetches the payload with one-sided `fi_read`.

| Direction | Frame | Contents |
| --- | --- | --- |
| Downloader → uploader | Request | One complete Vortex download request packet for a regular, persistent or persistent-cache piece. |
| Uploader → downloader | Error | Byte `0` followed by one complete Vortex Error packet. |
| Uploader → downloader | Ready | Byte `1`, then four unsigned 64-bit fields for export session ID, generation, remote address and remote key, followed by the matching Vortex piece-content metadata packet. The length in that packet is the advertised memory-region length. |
| Downloader → uploader | Release | Two unsigned 64-bit fields for the export session ID and generation. |
| Uploader → downloader | Acknowledgement | The same release frame, sent after deregistration. |

The downloader checks the response type, piece number, offset, exact length
and presence of a digest before posting a Read. Data is kept in the registered
Read buffer until a matching completion is observed. After release is
acknowledged, the downloader gives Storage the completed bytes, and Storage
checks the digest and publishes completion after the file write. A configured
native Read cap can split the logical piece into sequential Reads on the same
local MR and remote export. Both offsets advance after each matching CQ
completion. Release follows the final completion, with one deadline covering
the transaction. There are no additional control messages per segment. Ready and
Error reuse Vortex packet types inside RDMA-specific framing. Those RDMA
frames are incompatible with a TCP or QUIC Vortex connection.

## Lifetimes, failure and cancellation

The uploader reserves its memory budget before filling a buffer and registering
its contents. The trusted downloader sends Release only after its Read
completes and stops using the old address and key. A timeout or disconnect
without Release retains the export until the endpoint closes successfully.
Pending local buffers and contexts are retained until matching completion or
successful endpoint close. A failed native transaction bypasses the idle pool.
TCP fallback can begin while the failed worker is still closing its session.

Missing or invalid responses, Read failures and release acknowledgement
failures reach the caller before any RDMA payload is written. If a completed
piece fails the digest check, Storage has drained its writes and the piece
claim is held while TCP overwrites that range. A stream failure drains its
queued file write before the caller can retry. Local storage errors are
returned through the normal piece failure path.

Restrict the listener to a trusted peer network. The release ID correlates
control messages; it does not revoke access. Early deregistration is
experimental: the trusted peer must complete all in-flight operations against
the export and stop using its address and key before Release. The uploader must
retain the allocation until successful deregistration; without valid Release
it must first close the endpoint successfully. A failed close does not make
memory reusable.

Before production use, confirm this contract with the community and analyze
and verify on physical verbs hardware that revoked keys cannot access later
exports, including when an allocator reuses the same address. Disabling the
cross-session allocation cache does not prevent address or key reuse. Hardware
tests supplement, but do not replace, provider and protocol analysis.
