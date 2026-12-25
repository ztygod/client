# Draft update for dragonflyoss/client#2193

The experimental libfabric verbs transport is ready for implementation and
protocol review. It supports regular, persistent and persistent-cache pieces,
checks each logical piece through Storage, and implements `off`, `prefer`
and `require` without changing the default transport. An eligible failed
RDMA transfer in `prefer` can retry the entire piece once over peer TCP.

In two UTM Ubuntu aarch64 guests with libfabric 1.17 and RXE, a 4 MiB Storage
workload at 32 offered requests improved from 33.31 to 213.44 MiB/s after
limiting active RDMA work to two pieces. In the 16 MiB workload at two active
pieces, capping native Reads at 4 MiB improved throughput from 31.71 to
328.68 MiB/s. Both optimized cells completed 384/384 attempts with a
five-second budget. These are direct Storage tests. The 16 MiB full daemon
trial averaged 287.64 MiB/s for TCP and 258.60 MiB/s for RDMA across five
alternating runs each, with 160/160 RDMA pieces and zero fallback.

A 30-minute mixed Storage run verified 465.98 GiB. All 20 failures were
associated with three injected peer-RXE outages, and traffic recovered after
each outage. The final tests also covered daemon fallback, recovery and
RISC-V64 GNU cross-build and startup under QEMU. Physical NIC and multi-peer
testing, and a stack trace for the historical crash, remain open.

Could maintainers review the following before enabling a production build?

- Discovery via initial gRPC metadata and the proposed RDMA v1 framing,
  including how this should relate to dragonflyoss/design#21.
- The Release/ACK lifetime contract and requirements for key revocation
  analysis and validation on verbs hardware.
- The preferred PR split, acceptance environment and evidence needed to
  graduate the feature beyond experimental use.

References: [integration tracker](https://github.com/dragonflyoss/client/issues/2193)
and [tagged messaging proposal](https://github.com/dragonflyoss/design/pull/21).
