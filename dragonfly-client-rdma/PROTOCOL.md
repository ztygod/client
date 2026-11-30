# RDMA piece protocol v1

This document records the implementation for OSPP 2672e0087 and the decisions
open in [client#2193](https://github.com/dragonflyoss/client/issues/2193).
The [tagged messaging RFC](https://github.com/dragonflyoss/design/pull/21)
proposes a different control and data path. The wire format below is a
candidate for design review.

## Discovery and selection

An enabled server publishes `dragonfly-rdma-v1-address` as initial gRPC
metadata on `SyncPieces`, `SyncPersistentPieces` and
`SyncPersistentCachePieces` after the verbs listener binds. The value is a
numeric socket address, including the port and IPv6 brackets when needed. The
version in the header identifies the wire format and the verbs provider.
Scheduler and `dragonfly-api` messages keep their existing fields.

The downloader checks the local libfabric configuration and uses this endpoint
only for a parent that advertised the v1 header. Older peers continue to use
the existing piece-sync response fields. A peer using `prefer` uses the
selected parent's advertised TCP storage address when RDMA is unavailable or
when an RDMA transfer or digest check fails. The TCP retry starts from byte
zero of the piece and happens once per parent. The scheduler may try another
parent afterwards. A peer using `require` reports the RDMA failure for that
parent.

## Message sequence

Each connection uses `FI_EP_MSG` and has one active piece transaction. Send
and receive operations carry one control frame each. Integers in the RDMA
fields use network byte order.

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
checks the digest and publishes completion after the file write. Ready and
Error reuse Vortex packet types inside RDMA-specific framing. Those RDMA
frames are incompatible with a TCP or QUIC Vortex connection.

## Lifetimes, failure and cancellation

The uploader reserves its memory budget before filling a buffer and registering
its contents. The trusted downloader sends Release only after its Read
completes and stops using the old address and key. A timeout or disconnect
without Release retains the export until the native endpoint closes. The
libfabric worker retains local buffers for pending operations until completion
or endpoint teardown. A failed native transaction is discarded from the pool.

Missing or invalid responses, Read failures and release acknowledgement
failures reach the caller before any RDMA payload is written. If a completed
piece fails the digest check, Storage has drained its writes and the piece
claim is held while TCP overwrites that range. A stream failure drains its
queued file write before the caller can retry. Local storage errors are
returned through the normal piece failure path.

Run the listener on the trusted peer network. The v1 design relies on the
requesting peer obeying the release contract and on validation of the provider
under the chosen deployment conditions. Transport choice, the byte layout,
the capability discovery location and the release contract are review items
tracked in [client#2193](https://github.com/dragonflyoss/client/issues/2193).
