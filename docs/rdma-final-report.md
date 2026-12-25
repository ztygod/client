# Dragonfly RDMA 最终验收对照与测试报告

项目 2672e0087 · 2026-12-25

两台 Ubuntu RXE 虚拟机已完成基线功能验收、三阶段性能实验、最终代码回归及 30 分钟混合负载验证。最终受测源码为 `20831885c6c286fb47c78181ab92b58811c39229`。交付标签 `rdma-final-2026-12-25` 在该版本上补充交付文档。实验功能继续默认关闭。

## 验收对照

口径依据为项目 2672e0087 的本地申请书（第 3 页核心需求、第 10–11 页验证计划与预期效果）、《Dragonfly P2P RDMA 正式结项实操手册》（第 1 页验收条件）和原验收报告。原验收报告记载导师确认使用 Soft-RoCE；本次资料中缺少确认原件，因此该调整按报告记载列示，正式结项前仍需核对签核记录。实操手册保留了原物理设备、产物及上游合并要求。

| 要求 | 状态 | 证据或差距 |
|---|---|---|
| libfabric verbs FFI、发现、连接复用、CQ、超时、预算与清理 | 已完成，Linux RXE 功能验收 | 双机底层诊断、Storage、最终 daemon 和故障注入；硬件 provider 需要独立验证。 |
| 普通、持久化、持久化缓存、完整性 | 已完成 | 最终 daemon 测试含 CRC32 路径及完整 SHA-256；持久化与缓存分别 2、8 个 RDMA 分片。 |
| `off/prefer/require`、旧 Peer 能力缺失、一次 TCP 回退、断连恢复 | 已完成现有双机用例 | 旧能力缺失测试走 Peer TCP，故障注入 `prefer` 记录 128 次 TCP 回退，`require` 拒绝不兼容上游。缺少独立的异版本 QUIC daemon 数据面记录。 |
| 配置、指标、协议及可复现报告 | 已完成 | 见文末交付清单；metrics 与分阶段日志分别供在线观测和实验定位。 |
| 4 档片长 × 3 档并发 × 2 种传输 × 3 轮；4 MiB/32 完整 daemon | 已完成，Soft-RoCE 口径 | 基线 72 轮及完整 daemon 各 3 轮；延长预算的历史矩阵和 5 秒失败是各自独立证据。 |
| 真机 RoCEv2 或 InfiniBand，真实分片路径 | 原要求未完成 | RXE 覆盖替代环境的功能与边界。物理 NIC 性能、卸载与 MR key 撤销安全性未验证。 |
| Vortex 适配与社区确认 | 实现和材料已完成，评审未完成 | 复用 Vortex 包类型，RDMA v1 采用独立线格式。metadata、Release 安全约定及与 tagged messaging 路线的关系等待维护者确认。 |
| GNU/Linux 发布包、镜像与 RISC-V64 产物 | 部分完成 | Linux aarch64 release daemon 和 RISC-V64 GNU ELF 构建/运行证据已归档。缺少最终 DEB/RPM/TAR/镜像的打包与启动证据；标准包的构建设置仍关闭 RDMA。 |
| 源码交付、PR/MR 合并、活动系统结项 | 本地交付完成；对外待确认 | 已保留各快照及草稿。上游合并、官方提交、审核与公示尚无完成证据。 |
| 物理 RISC-V64 数据面、生产多 Peer、自适应并发、历史崩溃根因 | 本轮范围外，保留跟踪 | RISC-V64 已覆盖交叉构建和 QEMU 启动；单 Peer 故障恢复已有证据，生产并发与历史崩溃需要额外条件。 |

原申请书周计划涉及注册缓冲区池。实现覆盖有界 RDMA 内存分配与会话内复用。daemon 的上传路径不启用跨连接导出缓存，减少未验证的跨 Peer 资源复用；provider 内存访问安全仍由协议约定和硬件验证共同约束。

## 版本、环境和构建

| 快照 | 受测代码 | 报告与原始证据 |
|---|---|---|
| 原验收 | `rdma-validated-2026-12-24` · `5ef5ddc372b1ef5e75218b71cad773dd276f3fb4`，对应原报告的 `7c25494` 加归档补丁 | [报告](rdma-validation-2026-12-24.md) · [证据](rdma-validation-2026-12-24-evidence.zip) |
| 第一阶段 | `rdma-phase1-optimized-2026-12-24` · `794cf3c94643436cf94738d70279f0cd9a15c623` | [报告](rdma-performance-2026-12-24.md) · [证据](rdma-performance-2026-12-24-evidence.zip) |
| 第二阶段 | `rdma-phase2-optimized-2026-12-24` · `5bebd783fcf49cad254fd3b122506324099fc980` | [报告](rdma-performance-phase2-2026-12-24.md) · [证据](rdma-performance-phase2-2026-12-24-evidence.zip) |
| 第三阶段 | `20831885c6c286fb47c78181ab92b58811c39229`；源码补丁与归档 `phase3-source.patch` 一致 | [报告](rdma-performance-phase3-2026-12-24.md) · [证据](rdma-performance-phase3-2026-12-24-evidence.zip) |

同一 RXE 实验台为 Apple M5 arm64、macOS 27.2.1、UTM 5.0.8；两端 Ubuntu 24.04.5 LTS aarch64、Linux 6.8.0-149-generic、ext4、libfabric 1.17.0（verbs/RXE、FI_EP_MSG）、virtio_net 单队列、MTU 1500，使用 UTM Shared Network。上传端 4 vCPU，下载端 3 vCPU。完整 daemon 采用 Scheduler v2.5.2、512 MiB 确定性 fixture。Storage 和 daemon 分别独立计时。Linux release 构建使用 Rust 1.88.0、Cargo `--locked --release --features rdma`；最终 daemon 链接使用 thin LTO，RISC-V64 完整 daemon 为 debug profile。阶段归档保留构建脚本、各实验二进制标识或 SHA、配置及回归日志。

## 汇总数据

| 实验及版本 | 条件与统计口径 | 吞吐 MiB/s | 延迟、错误与回退 |
|---|---|---:|---|
| 原验收 Storage，基线 | 60 秒预算，4 MiB/32，每协议 3×128；逐轮分位数取平均 | TCP 354.46，RDMA 38.73 | RDMA p50/p95 30.93/12470.64 ms；独立 5 秒尝试超时。 |
| 原验收 daemon，基线 | 45 秒预算，4 MiB/32，每协议 3 轮 | TCP 231.60，RDMA 59.44 | RDMA 384 片成功，回退 0；上传/下载平均 CPU 5.36/5.87 秒，TCP 0.12/3.25 秒。 |
| 第一阶段 Storage A/B | 5 秒，4 MiB/32，同一二进制；关闭 → 2 片、8 MiB，每组 384 次 | 33.31 → 213.44 | 失败 183 → 0；Read CQ p95 4987 → 27 ms。 |
| 第二阶段 Storage A/B | 5 秒，16 MiB/32，同一二进制，2 片、32 MiB；单 Read → 4 MiB Read，每组 384 次 | 31.71 → 328.68 | 失败 265 → 0；逐片 p95 5.00 → 1.64 秒。 |
| 第二阶段 daemon | 5 秒，4 MiB/32，TCP/RDMA 各 5 轮，同一第二阶段 release | TCP 260.14，RDMA 232.64 | 单轮慢样本触发扩大比较。 |
| 第三阶段 daemon 跨版本 | 5 秒，4 MiB/32，统一 DEBUG 过滤，第一/第二阶段 10 组交叉配对，反转起始顺序 | 255.23 / 253.09 | 两版本各 1280 片成功，无回退；配对差 −2.14（描述性 95% t 区间 −8.45 至 +4.16 MiB/s），持续回归未复现。 |
| 第三阶段 16 MiB daemon | 5 秒，第二阶段 release，TCP/RDMA 各 5 轮交替；RDMA 2 片、32 MiB、4 MiB Read | TCP 287.64，RDMA 258.60 | RDMA 160/160、回退 0；上传/下载平均 CPU TCP 0.064/1.754 秒，RDMA 0.496/0.788 秒。 |
| 第三阶段最终 daemon smoke | 第三阶段 release，通过普通 4 MiB 与 16 MiB RDMA 下载，单轮 | 271.65 / 267.30 | 每次 128 次原生 Read，对应 128 / 32 个逻辑分片；SHA-256 匹配，无回退。 |
| 第三阶段最终 Storage 长稳 | 1800.202 秒，64 KiB/4 MiB/16 MiB 混合，应用并发 8，RDMA 2 片、32 MiB、Read 4 MiB，5 秒预算 | 265.06 | 71,376 次，465.98 GiB 验证；20 次失败均关联 3 次注入，窗外 0；空闲后客户端 session、MR 与配额归零。 |

吞吐使用已校验字节数除以计时区间，多轮表格取算术均值。阶段 A/B 分位数包含失败返回时间；长稳使用单调时钟和逐片样本。完整 daemon 预热与最终 SHA-256 在计时区间之外。纯 RDMA 使用直接 Storage RDMA 或下载端 `require`，由指标、对端流量与源站记录交叉验证。进程 CPU 为用户态与内核态时间，上传端部分记录来自采样，无法代表 RXE 的系统级 CPU 开销。各阶段配置、日志级别及统计口径不同，跨行吞吐仅用于交代历史。

## 结论与遗留

- 4 MiB 并发限制主要缓解已测场景的 CQ 长尾。16 MiB 分段显著降低跨 VM 长尾；同机原生测试没有同样收益。推荐配置保持显式选择。
- 捕获将 RXE 重试与上传端 virtio 捕获点之前的 PSN 空洞关联。具体丢包位置尚未得到确认。QP EINVAL 已独立定位为 RXE inline 能力边界探测，历史进程退出仍缺少可用 core 与调用栈。
- 最终代码回归包含 Linux aarch64 的 Client 52、配置 30、RDMA 50、Storage 114 项；macOS 可移植路径 19 项；RISC-V64 QEMU 三轮各 50 项及完整 daemon `off/prefer/require` 启动策略。记录保留修正前的测试时序失败及错误 Scheduler 地址的 smoke。
- 结项复核在 macOS 重跑 19 项 RDMA 库测试和 2 项示例测试，16 项指标单测通过。RDMA crate Clippy、工作区格式、文档相对链接及四份归档的完整性和 SHA-256 检查均通过。Linux、RISC-V64 和双机结果来自已归档的第三阶段运行。
- 本次差异审查覆盖分段边界、CQ 匹配与 context 复用、超时和取消排空、MR 生命周期及回退。测试钩子由 `cfg(test)` 隔离；分阶段调试日志由日志过滤器或 benchmark 开关启用。未发现需要变更最终源代码的验收阻塞。生产硬件上的 key 撤销和 native close 失败仍需按[协议](../dragonfly-client-rdma/PROTOCOL.md)验收。

## 交付清单

- [README](../dragonfly-client-rdma/README.md) · [架构](../dragonfly-client-rdma/ARCHITECTURE.md) · [传输协议](../dragonfly-client-rdma/PROTOCOL.md) · [部署与复现](../dragonfly-client-rdma/DEPLOYMENT.md) · [历史验证命令](../dragonfly-client-rdma/VALIDATION.md)
- [原始证据 SHA-256](rdma-evidence.sha256)。原始归档保留有效失败、排除样本的原因、配置、脚本和计数器。正则筛查未命中常见密钥、令牌格式，原始归档仍含实验地址、路径及 Phase 2 抓包；对外提交前须确认公开版本与 Git 历史分支。
- 待发布审阅的 [Issue 更新](rdma-delivery/issue-update.md)、[PR 描述](rdma-delivery/pr-description.md)、[Vortex 评审](rdma-community-review.md)、[开源之夏结项草稿](rdma-delivery/ospp-closeout-draft.md)。
