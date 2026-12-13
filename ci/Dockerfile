FROM debian:trixie-slim AS builder

WORKDIR /app/client

RUN apt-get update && apt-get install -y --no-install-recommends \
    build-essential ca-certificates cmake git libclang-dev libfabric-dev \
    libprotobuf-dev pkg-config protobuf-compiler rustup \
    && rm -rf /var/lib/apt/lists/*

COPY .git ./.git
COPY Cargo.toml Cargo.lock rust-toolchain.toml ./
COPY .cargo ./.cargo
RUN rustup toolchain install 1.88.0 --profile minimal

COPY dragonfly-client/Cargo.toml ./dragonfly-client/Cargo.toml
COPY dragonfly-client/src ./dragonfly-client/src

COPY dragonfly-client-core/Cargo.toml ./dragonfly-client-core/Cargo.toml
COPY dragonfly-client-core/src ./dragonfly-client-core/src

COPY dragonfly-client-config/Cargo.toml ./dragonfly-client-config/Cargo.toml
COPY dragonfly-client-config/src ./dragonfly-client-config/src
COPY dragonfly-client-config/build.rs ./dragonfly-client-config/build.rs

COPY dragonfly-client-storage/Cargo.toml ./dragonfly-client-storage/Cargo.toml
COPY dragonfly-client-storage/src ./dragonfly-client-storage/src
COPY dragonfly-client-storage/benches ./dragonfly-client-storage/benches

COPY dragonfly-client-backend/Cargo.toml ./dragonfly-client-backend/Cargo.toml
COPY dragonfly-client-backend/src ./dragonfly-client-backend/src

COPY dragonfly-client-backend/examples/plugin/Cargo.toml ./dragonfly-client-backend/examples/plugin/Cargo.toml
COPY dragonfly-client-backend/examples/plugin/src ./dragonfly-client-backend/examples/plugin/src

COPY dragonfly-client-metric/Cargo.toml ./dragonfly-client-metric/Cargo.toml
COPY dragonfly-client-metric/src ./dragonfly-client-metric/src

COPY dragonfly-client-rdma ./dragonfly-client-rdma


COPY dragonfly-client-util/Cargo.toml ./dragonfly-client-util/Cargo.toml
COPY dragonfly-client-util/src ./dragonfly-client-util/src

COPY dragonfly-client-init/Cargo.toml ./dragonfly-client-init/Cargo.toml
COPY dragonfly-client-init/src ./dragonfly-client-init/src

ARG TARGETPLATFORM
RUN case "${TARGETPLATFORM}" in \
  "linux/arm64") export JEMALLOC_SYS_WITH_LG_PAGE=16;; \
  esac && \
  cargo build --locked --release --features dragonfly-client/rdma \
    --bin dfget --bin dfdaemon --bin dfcache --bin dfstore --bin dfctl --bin dfinit

FROM scratch AS release-binaries

COPY --from=builder /app/client/target/release/dfget /dfget
COPY --from=builder /app/client/target/release/dfdaemon /dfdaemon
COPY --from=builder /app/client/target/release/dfcache /dfcache
COPY --from=builder /app/client/target/release/dfstore /dfstore
COPY --from=builder /app/client/target/release/dfctl /dfctl
COPY --from=builder /app/client/target/release/dfinit /dfinit

FROM --platform=$BUILDPLATFORM alpine:3.23.4@sha256:5b10f432ef3da1b8d4c7eb6c487f2f5a8f096bc91145e68878dd4a5019afde11 AS health

ARG TARGETARCH
ENV GRPC_HEALTH_PROBE_VERSION=v0.4.53

RUN wget -qO/bin/grpc_health_probe \
    "https://github.com/grpc-ecosystem/grpc-health-probe/releases/download/${GRPC_HEALTH_PROBE_VERSION}/grpc_health_probe-linux-${TARGETARCH}" && \
    chmod +x /bin/grpc_health_probe

FROM debian:trixie-slim

RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl bash-completion \
    pcp iperf fio dnsutils iputils-ping lsof strace net-tools procps apache2-utils sysstat \
    libfabric1 ibverbs-providers \
    && rm -rf /var/lib/apt/lists/*

COPY --from=builder /app/client/target/release/dfget /usr/local/bin/dfget
COPY --from=builder /app/client/target/release/dfdaemon /usr/local/bin/dfdaemon
COPY --from=builder /app/client/target/release/dfcache /usr/local/bin/dfcache
COPY --from=builder /app/client/target/release/dfstore /usr/local/bin/dfstore
COPY --from=builder /app/client/target/release/dfctl /usr/local/bin/dfctl
COPY --from=health /bin/grpc_health_probe /bin/grpc_health_probe

RUN /usr/local/bin/dfdaemon --help >/dev/null

ENTRYPOINT ["/usr/local/bin/dfdaemon"]
