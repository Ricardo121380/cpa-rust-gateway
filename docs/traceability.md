# Requirements traceability index

本文件连接“需求来源 → Task/Issue → ADR/Contract → 实现/测试 → 验证报告”。
当前实现、接线、资格和下一项见[当前状态入口](engineering-roadmap.md)；以下阶段行与追加记录按原日期解释。
新工作应能回溯到适用 Issue/决定/契约；旧矩阵的待定和历史计划状态不覆盖后来已接受的决定。

2026-11-05 用户选定的渠道/功能扩展见 [EXP-01–13 和后置媒体](support/provider-expansion-plan.md)。
首批目录、接入和配额接线采用 [ADR-0138](adr/ADR-0138-channel-presets-and-atomic-onboarding.md)，
实现与验证见[交付记录](reports/channel-presets-onboarding-20261105.md)。

2026-11-03 用户要求的 CommandCode 普通 Responses 接入与实际客户端测试采用
[ADR-0137](adr/ADR-0137-ordinary-responses-client-compatibility.md)：复用本地 C4/M4 记录，
保留有界原生历史并兼容文本 SSE 索引别名。
[实际客户端与Full记录](reports/commandcode-clients-20261103.md)固定三项可用配置；
Build 固定服务资格与历史工单验收保持独立。

## 权威来源

1. [历史开发计划](06-development-plan.md)：原 Task、依赖、Gate 和变更控制。
2. [历史功能筛选矩阵](01-feature-selection-matrix.md)：原功能 ID 和范围决定。
3. [关键行为契约](02-behavior-contracts.md)：跨协议和运行时不变量。
4. [目标架构](03-target-architecture-draft.md)：模块与依赖方向。
5. [上游聚合设计](05-upstream-aggregation-design.md)：Upstream、Endpoint、Route、Key 和 Snapshot。

## P0 追踪

| Task | 需求来源 | ADR/Contract | 实现或检查 | 验证证据 | 状态 |
|---|---|---|---|---|---|
| P0-01 | Plan 4.2、4.3、22；Matrix G22/J19/L34-L36 | SEC 目录约定 | `.gitignore`、Secret Scanner、Pre-commit | [P0-01 报告](reports/p0-01-repository-baseline.md) | DONE |
| P0-02 | Plan 1.2、4.3、23、24 | ADR/Contract/Report 目录约定 | 本索引与链接检查 | [P0-02 报告](reports/p0-02-document-traceability.md) | DONE |
| P0-03 | BL-01；Plan 4.1、G0 | 首批 ADR 在 P1 按需建立 | Workspace、Crate 边界、工具链 | [P0-03 报告](reports/p0-03-rust-workspace.md) | DONE |
| P0-04 | Plan 4.3、20、22；Matrix K12 | SEC 契约在相关实现阶段建立 | fmt、Clippy、test、deny、audit | [P0-04 报告](reports/p0-04-quality-gates.md) | DONE |
| P0-05 | Plan 20.2、20.3；Matrix K12 | 无 | 本地命令与 CI | [P0-05 报告](reports/p0-05-ci-baseline.md) | DONE |
| P0-06 | Plan P0-06、21；Matrix K12 | 无 | Mac/VPS 环境基线 | [P0-06 环境基线](reports/environment-baseline.md) | DONE |
| G0 | Plan G0、4.3、20-22 | 无 unsafe 例外 ADR | 干净 full gate、双构建 SHA、阶段审计 | [G0 报告](reports/g0-gate-report.md) | DONE |

## P1 追踪

| Task | 需求来源 | ADR/Contract | 实现或检查 | 验证证据 | 状态 |
|---|---|---|---|---|---|
| P1-01 | Plan 7；Matrix B25/G05；Behavior 1、9、15；Channel analysis 5.4 | [BC-CORE-001](contracts/BC-CORE-001-request-context-and-errors.md) | `gateway-core` IDs、RequestContext、GatewayError 与 scope | [P1-01 报告](reports/p1-01-request-context-errors.md) | DONE |
| P1-02 | Plan 7；Matrix B01/B11/B13/B17/B27/K07/F02/F10/F11；Behavior 3、8、12、13 | [BC-CORE-002](contracts/BC-CORE-002-canonical-request.md) | `gateway-core` CanonicalRequest、消息、内容、Tool、Thinking 与 Raw Extension | [P1-02 报告](reports/p1-02-canonical-request.md) | DONE |
| P1-03 | Plan 7；Matrix B02/B12/B23/B27；Behavior 4、5、9 | [BC-CORE-003](contracts/BC-CORE-003-canonical-event-state-machine.md) | `gateway-core` CanonicalEvent、Response/Text/Reasoning/Tool/Usage 状态机 | [P1-03 报告](reports/p1-03-canonical-event-state-machine.md) | DONE |
| P1-04 | Plan 7；BL-05；Matrix B29/B30/G27；Behavior 1、6 | [BC-STREAM-001](contracts/BC-STREAM-001-bounded-canonical-stream.md) | `gateway-stream` bounded Canonical Event transport、backpressure、cancellation、FirstSemanticEvent | [P1-04 报告](reports/p1-04-bounded-stream.md) | DONE |
| P1-05 | Plan 7；Matrix A01/A03/A07/B01-B17/B23/B27；Behavior 4、5、9 | [BC-PROTOCOL-001](contracts/BC-PROTOCOL-001-openai-responses-adapter.md) | `protocol-openai-responses` Responses 入站、非流式和 SSE 编解码 | [P1-05 报告](reports/p1-05-openai-responses-adapter.md) | DONE |
| P1-06 | Plan 7；Matrix B01-B17/B23/B27；Behavior 4、5、9 | [BC-PROVIDER-001](contracts/BC-PROVIDER-001-deterministic-mock-provider.md) | `gateway-provider` 小能力 Trait 与 Deterministic Mock | [P1-06 报告](reports/p1-06-deterministic-mock-provider.md) | DONE |
| P1-07 | Plan 7；BL-01/BL-05；Matrix A01/A03/A07/B29/B30；Behavior 1、4、5、9 | [BC-HTTP-001](contracts/BC-HTTP-001-actix-responses-handler.md) | `gateway-http-actix` `/healthz` 与 `/v1/responses` Mock 垂直链路 | [P1-07 报告](reports/p1-07-actix-responses-handler.md) | DONE |
| P1-08 | Plan 7；BL-11/BL-22；Behavior 20 | [BC-AUTH-001](contracts/BC-AUTH-001-client-key-auth-port.md) | `gateway-auth` 内存 Client Key Port 与 `gateway-http-actix` Bearer 入口鉴权 | [P1-08 报告](reports/p1-08-in-memory-client-key-auth.md) | DONE |
| P1-09 | Plan 7；BL-04；Behavior 4、5 | [BC-CORE-003](contracts/BC-CORE-003-canonical-event-state-machine.md)、[BC-PROTOCOL-001](contracts/BC-PROTOCOL-001-openai-responses-adapter.md) | `protocol-openai-responses` Canonical Tool 片段随机切分、交错与显式空参数属性测试 | [P1-09 报告](reports/p1-09-tool-stream-property-tests.md) | DONE |
| G1 | Plan G1；BL-04/BL-05；CR-P1-G1-001 | [BC-CORE-003](contracts/BC-CORE-003-canonical-event-state-machine.md)、[BC-STREAM-001](contracts/BC-STREAM-001-bounded-canonical-stream.md) | P1-03 至 P1-09 完成审计与 G1 条件核验 | [G1 报告](reports/g1-gate-report.md) | DONE |

## P2 追踪

| Task | 需求来源 | ADR/Contract | 实现或检查 | 验证证据 | 状态 |
|---|---|---|---|---|---|
| P2-01 | Plan 8；Matrix `L01-L05`、`E04/E08/E20/E23/E29`、`J03/J18-J20`；Behavior 20 | [ADR-0001](adr/ADR-0001-version-scoped-control-plane-schema.md)、[BC-STORE-001](contracts/BC-STORE-001-versioned-control-plane-schema.md) | `gateway-store` versioned SQLite migration runner and `0001` control-plane schema | [P2-01 报告](reports/p2-01-control-plane-schema.md) | DONE |
| P2-02 | Plan 8；Matrix `D01/D04/D10/D11/D20/D21/D25/D31`、`H05/H06`、`J18-J20`、`L17-L36`；Behavior 3/17/19/20 | [ADR-0002](adr/ADR-0002-version-scoped-route-access-schema.md)、[BC-ROUTE-001](contracts/BC-ROUTE-001-versioned-route-access-schema.md) | Version 2 routing/access migration and uniqueness/FK tests | [P2-02 报告](reports/p2-02-route-access-schema.md) | DONE |
| P2-03 | Plan 8；Matrix `L34`、`J19`；Behavior 14/20 | [ADR-0003](adr/ADR-0003-xchacha20poly1305-secret-store.md)、[BC-SEC-001](contracts/BC-SEC-001-aead-secret-store.md) | `gateway-store` AEAD envelope, key ring, external master-key loader, and rotation helper | [P2-03 report](reports/p2-03-aead-secret-store.md) | DONE |
| P2-04 | Plan 8；Matrix `L35`、`J19`；Behavior 20 | [ADR-0004](adr/ADR-0004-client-key-hmac-credential.md)、[BC-AUTH-002](contracts/BC-AUTH-002-client-key-hmac-credential.md) | `gateway-auth` Client Key issue/parse/HMAC/constant-time verification primitives | [P2-04 report](reports/p2-04-client-key-hmac.md) | DONE |
| P2-05 | Plan 8；Matrix `J18-J20`、`L01-L05`、`L17-L35`；Behavior 14/20 | [ADR-0005](adr/ADR-0005-versioned-control-plane-repository-service.md)、[BC-CONTROL-001](contracts/BC-CONTROL-001-versioned-control-plane-repository-service.md) | Transactional `gateway-store` configuration graph Repository and `gateway-control` provisioning Service | [P2-05 report](reports/p2-05-control-plane-service.md) | DONE |
| P2-06 | Plan 8；Matrix `D01/D04/D10/D11/D20/D21/D31`、`H05/H06`、`J20`、`L17-L30`；Behavior 3/17/19/20 | [ADR-0006](adr/ADR-0006-validated-route-compiler.md)、[BC-ROUTER-001](contracts/BC-ROUTER-001-validated-route-compiler.md) | `gateway-control` validated Route Compiler with injected Catalog/Endpoint-capability views | [P2-06 report](reports/p2-06-validated-route-compiler.md) | DONE |
| P2-07 | Plan 8；Matrix `D01/D04/D10/D11/D20/D21/D31`、`H05/H06`、`J20`、`L17-L31`；Behavior 20 | [ADR-0007](adr/ADR-0007-route-snapshot-publication.md)、[BC-ROUTER-002](contracts/BC-ROUTER-002-route-snapshot-publication.md) | `gateway-router` immutable Snapshot registry plus `gateway-control` publish/rollback orchestration | [P2-07 report](reports/p2-07-route-snapshot-publication.md) | DONE |
| P2-08 | Plan 8；Matrix `E01/E02/E17/E20`、`H05/H06`、`J19`、`L35` | [ADR-0008](adr/ADR-0008-snapshot-client-key-authentication.md)、[BC-AUTH-003](contracts/BC-AUTH-003-snapshot-client-key-authentication.md) | Prefix-indexed Snapshot ClientKeyView and HMAC authenticator without request-path persistence | [P2-08 report](reports/p2-08-snapshot-client-key-authentication.md) | DONE |
| P2-09 | Plan 8；Matrix `L36`、`E10`、`J19`；Behavior 20 | [ADR-0009](adr/ADR-0009-egress-policy-ssrf-admission.md)、[BC-SEC-002](contracts/BC-SEC-002-egress-policy-ssrf-admission.md) | Version-scoped EgressPolicy persistence, publication-time static admission, and DNS-pinned SSRF admission | [P2-09 report](reports/p2-09-egress-policy-ssrf-admission.md) | DONE |
| P2-10 | Plan 8；Matrix `H05`、`J03/J18-J20`；Behavior 20 | [ADR-0010](adr/ADR-0010-local-management-lifecycle.md)、[BC-CONTROL-002](contracts/BC-CONTROL-002-local-management-lifecycle.md) | Transport-neutral local management lifecycle, durable audit events, restart rollback reconstruction, and `gateway admin` CLI | [P2-10 report](reports/p2-10-management-lifecycle.md) | DONE |
| G2 | Plan G2；P2 Matrix `D/E/H/J/L` | P2 ADR/Contract 集合 | P2-01 至 P2-10 完成审计、Secret/SSRF/热路径与 Snapshot 并发条件核验 | [G2 报告](reports/g2-gate-report.md) | DONE |

## P3 追踪

| Task | 需求来源 | ADR/Contract | 实现或检查 | 验证证据 | 状态 |
|---|---|---|---|---|---|
| P3-01 | Plan 9；Matrix `C16`、`D10/D11`、`L06`；Behavior 3/17/20 | [ADR-0011](adr/ADR-0011-openai-compatible-responses-request-assembly.md)、[BC-PROVIDER-002](contracts/BC-PROVIDER-002-openai-compatible-responses-request.md) | `gateway-upstream` safe endpoint URL composition and `provider-openai-compatible` Canonical-to-Responses request builder | [P3-01 report](reports/p3-01-openai-compatible-responses-request.md) | DONE |
| P3-02 | Plan 9；Matrix `C16`、`K03-K06`、`L06`；Behavior 20 | [ADR-0012](adr/ADR-0012-dns-pinned-upstream-client-pool.md)、[BC-UPSTREAM-001](contracts/BC-UPSTREAM-001-dns-pinned-upstream-client-pool.md) | `gateway-upstream` bounded DNS-pinned Client Pool, timeouts, Direct/SOCKS5 isolation, and P3-01 exact-target handoff | [P3-02 report](reports/p3-02-dns-pinned-upstream-client-pool.md) | DONE |
| P3-03 | Plan 9；Matrix `L24`、`L25`；Behavior 3/20 | [ADR-0013](adr/ADR-0013-priority-tier-smooth-weighted-scheduler.md)、[BC-SCHEDULER-001](contracts/BC-SCHEDULER-001-priority-tier-smooth-weighted-scheduler.md) | `gateway-router` immutable priority-tier plans and atomic-cursor Candidate selection | [P3-03 report](reports/p3-03-priority-tier-scheduler.md) | DONE |
| P3-04 | Plan 9；Matrix `D12`、`D14`、`D17`、`E16`、`K06`、`L26`；Behavior 3/14/17/20 | [ADR-0014](adr/ADR-0014-endpoint-credential-pool-leases.md)、[BC-CRED-001](contracts/BC-CRED-001-endpoint-credential-pool-leases.md) | `gateway-control` AEAD/AAD pool compiler, `gateway-upstream` bounded atomic Credential leases, and `gateway-router` two-stage selection | [P3-04 report](reports/p3-04-endpoint-credential-pool.md) | DONE |
| P3-05 | Plan 9；Matrix `E08`、`E11`、`E12`、`K06`、`L30`；Behavior 2/3/17/20 | [ADR-0015](adr/ADR-0015-sharded-runtime-health.md)、[BC-HEALTH-001](contracts/BC-HEALTH-001-sharded-runtime-health.md) | `gateway-router` bounded Endpoint/Credential runtime health shards and health-aware P3-04 scheduling | [P3-05 report](reports/p3-05-runtime-health.md) | DONE |
| P3-06 | Plan 9；BL-05；Matrix `A22`、`E11`、`E12`、`E15`、`E16`、`G21`、`K03-K06`、`L20-L26`、`L30`；Behavior 1/6/17/20 | [ADR-0016](adr/ADR-0016-request-scoped-attempt-orchestration.md)、[BC-ROUTER-003](contracts/BC-ROUTER-003-request-scoped-attempt-orchestration.md) | `gateway-router` request-scoped Attempt selection, exclusion, bounded retry, health mutation, and FSE retry gate | [P3-06 report](reports/p3-06-attempt-orchestrator.md) | DONE |
| P3-07 | Plan 9；Matrix `A02`、`B26`、`L27-L31`；Behavior 3/17/19/20 | [ADR-0017](adr/ADR-0017-routesnapshot-public-model-view.md)、[BC-ROUTE-002](contracts/BC-ROUTE-002-routesnapshot-public-model-view.md) | `gateway-router` pinned public-model projection and `gateway-http-actix` Models/Responses public-name boundary | [P3-07 report](reports/p3-07-routesnapshot-public-model-view.md) | DONE |
| P3-08 | Plan 9；Matrix `G19`、`G21`；Behavior 1/5/9；`BL-09`、`BL-10` | [ADR-0018](adr/ADR-0018-bounded-request-attempt-usage-events.md)、[BC-OBS-001](contracts/BC-OBS-001-bounded-request-attempt-usage-events.md) | `gateway-core` event port, `gateway-observability` bounded priority queues, and HTTP/router Request/Attempt/Usage hooks | [P3-08 report](reports/p3-08-bounded-request-attempt-usage-events.md) | DONE |
| P3-09 | Plan 9；Matrix `C16`、`G05`、`G12-G15`、`G21`、`K03-K06`、`L20-L31`；Behavior 1/4/5/9/17/20 | [ADR-0019](adr/ADR-0019-controlled-mock-http-aggregation-e2e.md)、[BC-E2E-001](contracts/BC-E2E-001-controlled-mock-http-aggregation-e2e.md) | Router execution context plus two controlled loopback OpenAI-compatible HTTP Upstreams that compose request build, admitted transport, scheduling, Attempt failover, bounded HTTP output, and events | [P3-09 report](reports/p3-09-controlled-mock-http-aggregation-e2e.md) | DONE |
| P3-10 | Plan 9；Matrix `C16`、`G05`、`G12-G15`、`G21`、`K03-K06`、`L20-L31`；Behavior 1/4/5/9/17/20 | [ADR-0020](adr/ADR-0020-authorized-real-test-endpoint-validation.md)、[BC-E2E-002](contracts/BC-E2E-002-authorized-real-test-endpoint-validation.md) | Shared P3-09/P3-10 test-only aggregation harness plus ignored, explicitly authorized two-target real Endpoint validation; fixed four-call cap, one Attempt per request, bounded reads, and redaction assertions | [P3-10 report](reports/p3-10-real-test-endpoint-validation.md) | DONE |
| G3 | Plan G3；P3 Matrix `C/D/E/G/K/L` | P3 ADR/Contract 集合 | P3-01 至 P3-10 的独立上游聚合、调度、凭据、健康、Attempt、事件与受控真实验证条件核验 | [G3 报告](reports/g3-gate-report.md) | DONE |

## P4 追踪

| Task | 需求来源 | ADR/Contract | 实现或检查 | 验证证据 | 状态 |
|---|---|---|---|---|---|
| P4-00 | Plan 10；`CR-EXEC-001` | [ADR-0021](adr/ADR-0021-delivery-gate-classification-and-single-probe-diagnostic.md)、[BC-DELIVERY-001](contracts/BC-DELIVERY-001-delivery-gates-and-single-probe-diagnostic.md) | Fail-closed docs/code/tag CI classification, version-verified quality-tool cache, task-state guard, and isolated ignored one-probe diagnostic | [P4-00 报告](reports/p4-00-execution-acceleration.md) | DONE |
| P4-01 | Plan 10；Matrix `E20`、`G28`、`L09`、`L10`、`L33` | [ADR-0022](adr/ADR-0022-endpoint-credential-catalog-singleflight.md)、[BC-CATALOG-001](contracts/BC-CATALOG-001-endpoint-credential-catalog-singleflight.md) | `gateway-catalog` exact Endpoint/Credential Model discovery source boundary, in-flight singleflight, deterministic normalization, cancellation-safe publisher, and no result cache | [P4-01 报告](reports/p4-01-catalog-singleflight.md) | DONE |
| P4-02 | Plan 10；`CR-EXEC-002`；Matrix `E20`、`G28`、`L09`、`L10`、`L33`；Behavior 18 | [ADR-0023](adr/ADR-0023-cache-visible-delivery-and-supply-chain-split.md)、[BC-DELIVERY-002](contracts/BC-DELIVERY-002-cache-visible-delivery-and-supply-chain-split.md)、[ADR-0024](adr/ADR-0024-catalog-snapshot-freshness-and-last-success-fallback.md)、[BC-CATALOG-002](contracts/BC-CATALOG-002-catalog-snapshot-freshness-and-last-success-fallback.md) | `gateway-catalog` exact-target immutable last-success snapshots, explicit Fresh/Stale/Expired and refresh-due time, failure retention, plus Fast/Full delivery split | [P4-02 报告](reports/p4-02-catalog-snapshot-freshness.md) | DONE |
| P4-03 | Plan 10；Matrix `E20`、`G28`、`L09`、`L10`、`L33`；Behavior 18 | [ADR-0025](adr/ADR-0025-catalog-diff-preview-apply-removal-isolation.md)、[BC-CATALOG-003](contracts/BC-CATALOG-003-catalog-diff-preview-apply-removal-isolation.md) | `gateway-catalog` target-local successful-snapshot diff registry, generation-guarded Preview/Apply, three-successful-miss plus 24-hour removal isolation, and no static/manual deletion | [P4-03 报告](reports/p4-03-catalog-diff-preview-apply.md) | DONE |
| P4-04 | Plan 10；Matrix `E08`、`E09`、`E11`、`E12`、`D20`、`D24`、`G20`、`H19`、`L30` | [ADR-0026](adr/ADR-0026-target-local-probe-ewma-and-circuit-recovery.md)、[BC-HEALTH-002](contracts/BC-HEALTH-002-target-local-probe-ewma-and-circuit-recovery.md) | `gateway-router` exact probe-target EWMA, model binding Circuit isolation, controlled half-open recovery ticket, and pre-lease model availability | [P4-04 报告](reports/p4-04-probe-ewma-circuit-recovery.md) | DONE |
| P4-05 | Plan 10；Matrix `E19`、`G20`、`G26`；`BL-17` | [ADR-0028](adr/ADR-0028-exact-target-runtime-quota-and-controlled-reset-recovery.md)、[BC-CRED-002](contracts/BC-CRED-002-exact-target-runtime-quota-and-controlled-reset-recovery.md) | `gateway-router` bounded exact-target quota snapshots, source/confidence/reset evidence, 429 ownership, pre-lease quota filtering, and controlled recovery ticket | [P4-05 报告](reports/p4-05-runtime-quota-recovery.md) | DONE |
| P4-06 | Plan 10；Matrix `E15`、`E16`、`E23`、`G20`、`G21`、`L20-L26` | [ADR-0029](adr/ADR-0029-fixed-input-route-explain.md)、[BC-ROUTE-003](contracts/BC-ROUTE-003-fixed-input-route-explain.md) | `gateway-router` fixed-time/slot Route Explain, target-local Candidate/Binding reasons, request exclusions, and side-effect-free projected selection; `gateway-upstream` secret-free pool diagnostics | [P4-06 报告](reports/p4-06-route-explain.md) | DONE |
| P4-07 | Plan 10；Matrix `G19`、`G20`、`G21`；`BL-09`、`BL-10` | [ADR-0027](adr/ADR-0027-append-only-bounded-sqlite-event-writer.md)、[BC-OBS-002](contracts/BC-OBS-002-append-only-sqlite-event-writer.md) | `gateway-core` Health event contract plus `gateway-store` append-only schema, atomic/idempotent queryable event Store, and bounded asynchronous EventQueue receiver writer | [P4-07 报告](reports/p4-07-append-only-sqlite-event-writer.md) | DONE |
| P4-08 | Plan 10；Matrix `G19`、`G20`、`G21` | [ADR-0030](adr/ADR-0030-single-consumer-telemetry-fanout.md)、[BC-OBS-003](contracts/BC-OBS-003-single-consumer-telemetry-fanout.md) | `gateway-observability` fixed safe JSON/Prometheus/OpenTelemetry projections; `gateway-store` optional single-consumer fan-out so one admitted event remains observable and durable | [P4-08 报告](reports/p4-08-single-consumer-telemetry-fanout.md) | DONE |
| P4-09 | Plan 10；Matrix `G01`、`G03`、`G15`、`G22`、`K08` | [ADR-0031](adr/ADR-0031-default-deny-log-redaction-and-body-sampling.md)、[BC-OBS-004](contracts/BC-OBS-004-default-deny-log-redaction-and-body-sampling.md) | `gateway-observability` default-deny Header/Body log records, finite deterministic JSON sampling, recursive redaction, and Secret-leak regressions | [P4-09 报告](reports/p4-09-log-redaction-body-sampling.md) | DONE |
| P4-10 | Plan 10；`CR-P4-G4-001`; Matrix `G20`、`G21`、`G26`、`H19`、`H20` | [ADR-0032](adr/ADR-0032-read-only-runtime-management-status.md)、[BC-MGMT-001](contracts/BC-MGMT-001-read-only-runtime-management-status.md) | `gateway-router` read-only in-process exact account/Health/Quota projection, exact 403 binding state, controlled recovery ticket, and Route Explain account exclusion | [P4-10 报告](reports/p4-10-read-only-runtime-management-status.md) | DONE |
| G4 | Plan G4；P4 Matrix `C/D/E/G/H/L`；`CR-P4-G4-001` | P4 ADR/Contract 集合，特别是 [ADR-0032](adr/ADR-0032-read-only-runtime-management-status.md) / [BC-MGMT-001](contracts/BC-MGMT-001-read-only-runtime-management-status.md) | P4-00 至 P4-10 的 Catalog、Health/Quota、Explain、Event/SQLite、观测和只读管理状态条件核验 | [G4 报告](reports/g4-gate-report.md) | DONE |
| P5-00 | Plan 11；`CR-EXEC-007` | [ADR-0033](adr/ADR-0033-phase-level-delivery-and-default-ref-cache.md)、[BC-DELIVERY-003](contracts/BC-DELIVERY-003-phase-level-delivery-and-default-ref-cache.md) | Main/Phase-tag CI trigger, default-ref cache seed, Phase-local task-state guard, and fail-closed Fast + Full delivery | [P5-00 报告](reports/p5-00-phase-level-delivery.md) | DONE |
| P5-01 | Plan 11；Matrix `A07`/`B04`/`B09`/`B11`/`B13`/`B25`/`B27` | [ADR-0034](adr/ADR-0034-anthropic-messages-pure-codec.md)、[BC-PROTOCOL-002](contracts/BC-PROTOCOL-002-anthropic-messages-adapter.md) | `protocol-anthropic` pure Messages request/response/SSE codec, duplicate-name rejection, raw extension retention, and text/Usage fixtures | [P5-01 报告](reports/p5-01-anthropic-messages-adapter.md) | DONE |
| P5-02 | Plan 11；Matrix `A08`、`B22`、`B25` | [ADR-0035](adr/ADR-0035-exact-token-count-capability.md)、[BC-PROTOCOL-003](contracts/BC-PROTOCOL-003-exact-token-count-capability.md) | Canonical exact input-token count, explicit Provider capability/refusal, Snapshot Route identity handoff, and safe Anthropic `count_tokens` HTTP boundary | [P5-02 报告](reports/p5-02-exact-token-count-capability.md) | DONE |
| P5-03 | Plan 11；Matrix `B12`、`B14-B16`；Behavior 4、5 | [ADR-0036](adr/ADR-0036-anthropic-tool-stream-state.md)、[BC-PROTOCOL-004](contracts/BC-PROTOCOL-004-anthropic-tool-stream-state.md) | `protocol-anthropic` per-call Anthropic Tool start/delta/end state, stable IDs/indexes, `{}` normalization, frozen fixture, and 1-byte/interleaving property coverage | [P5-03 报告](reports/p5-03-anthropic-tool-stream-state.md) | DONE |
| P5-04 | Plan 11；Matrix `A07`、`B24-B28`、`F01-F04`、`L08`、`L21-L22`、`L40` | [ADR-0037](adr/ADR-0037-protocol-transform-admission.md)、[BC-ROUTER-004](contracts/BC-ROUTER-004-protocol-transform-admission.md) | `gateway-router` pure same-protocol Canonical / cross-protocol Lossless Bridge admission matrix, exact native pass-through proof, capability checks, and value-only rejection codes | [P5-04 报告](reports/p5-04-protocol-transform-admission.md) | DONE |
| P5-05 | Plan 11；Matrix `L08`、`L21-L22`、`L40` | [ADR-0038](adr/ADR-0038-endpoint-format-isolated-protocol-routing.md)、[BC-ROUTER-005](contracts/BC-ROUTER-005-endpoint-format-isolated-protocol-routing.md) | Exact Endpoint `api_format` propagation into `RouteSnapshot`, native protocol Candidate filtering before leases, and same-Upstream Endpoint Health/Circuit isolation | [P5-05 报告](reports/p5-05-endpoint-protocol-isolation.md) | DONE |
| P5-06 | Plan 11；Matrix `A07`、`B09`、`B23-B26`、`F01-F04`、`F09-F11` | [ADR-0039](adr/ADR-0039-anthropic-semantic-http-boundary.md)、[BC-PROTOCOL-005](contracts/BC-PROTOCOL-005-anthropic-semantic-http-boundary.md) | Explicit Canonical stop semantics, Thinking/cache Usage preservation, authenticated Messages JSON/SSE boundary, public-model rewrite, and Anthropic request attribution | [P5-06 报告](reports/p5-06-anthropic-semantic-http-boundary.md) | DONE |
| P5-07 | Plan 11；Matrix `A07`、`B09-B16`、`B25-B28` | [ADR-0040](adr/ADR-0040-claude-code-loopback-client-boundary.md)、[BC-E2E-003](contracts/BC-E2E-003-claude-code-loopback-bare-compatibility.md) | Body-free Claude Code base-URL probe, strict single-scheme Bearer/`x-api-key` admission, and ignored loopback `--bare` normal/Tool/parallel/Plan E2E | [P5-07 报告](reports/p5-07-claude-code-bare-e2e.md) | DONE |
| P5-08 | Plan 11；Matrix `B09`、`B12-B16`、`B25`、`B27-B28` | [ADR-0041](adr/ADR-0041-deterministic-anthropic-adversarial-evidence.md)、[BC-PROTOCOL-006](contracts/BC-PROTOCOL-006-anthropic-adversarial-stream-safety.md) | Fixed synthetic corpus, bounded deterministic unknown-field/malformed-Tool no-panic properties, and before/after-FSE cancellation property | [P5-08 报告](reports/p5-08-adversarial-stream-properties.md) | DONE |
| G5 | Plan G5；P5 Matrix `A07-A08`、`B04`、`B09-B16`、`B22-B28`、`F01-F04`、`F09-F11`、`L08`、`L21-L22`、`L40` | P5 ADR/Contract 集合，特别是 [ADR-0033](adr/ADR-0033-phase-level-delivery-and-default-ref-cache.md) / [BC-DELIVERY-003](contracts/BC-DELIVERY-003-phase-level-delivery-and-default-ref-cache.md) | P5-01 至 P5-08 的协议、路由、HTTP、Claude Code loopback 和对抗流证据复核；[tag Delivery Gate](https://github.com/Ricardo121380/cpa-rust-gateway/actions/runs/29864915127) 的 Fast、Full、Required 均通过 | [G5 报告](reports/g5-gate-report.md) | DONE |
| P6-01 | Plan 12；Matrix `C02`、`C28`、`E06-E10` | [ADR-0042](adr/ADR-0042-grok-build-oauth-credential-boundary.md)、[BC-CRED-003](contracts/BC-CRED-003-grok-build-oauth-device-code.md) | `provider-grok` bounded strict OAuth JSON import, redacted zeroizing credential, injected Device Code state machine, and synthetic no-network evidence | [P6-01 报告](reports/p6-01-grok-build-oauth.md) | DONE |
| P6-02 | Plan 12；Matrix `E25`、`E26`、`E29` | [ADR-0043](adr/ADR-0043-grok-build-refresh-runtime.md)、[BC-CRED-004](contracts/BC-CRED-004-grok-build-refresh-runtime.md) | `provider-grok` per-Config-Version/Credential AEAD sidecar, revision CAS, bounded same-key refresh singleflight, and stale-winner protection | [P6-02 报告](reports/p6-02-grok-build-refresh-runtime.md) | DONE |
| P6-03 | Plan 12；Matrix `C28`; Behavior 4/5/12；`CR-P6-03-005` 至 `CR-P6-03-025` | [ADR-0044](adr/ADR-0044-grok-build-responses-boundary.md)、[BC-PROVIDER-003](contracts/BC-PROVIDER-003-grok-build-responses-boundary.md) | Fixed Build request/strict decode, known OAuth sources, and adapter/Router vertical remediation are locally verified. T26 non-streaming and T33 SSE each passed the real Canonical ResponseStart/text/clean ResponseEnd lifecycle; T31/T32 yielded strictly fixture-covered compatibility. | [P6-03 报告](reports/p6-03-grok-build-responses.md)；[OAuth 来源分析](reports/p6-03-oauth-source-analysis.md) | DONE |
| P6-04 | Plan 12；Matrix `C33`、`G26`、`G28` | [ADR-0045](adr/ADR-0045-grok-build-runtime-continuity.md)、[BC-PROVIDER-004](contracts/BC-PROVIDER-004-grok-build-runtime-continuity.md) | Exact-Credential Billing/catalog and source/confidence/reset-aware quota persistence; reopened catalog/quota and version-7 migration up/down revalidation passed. | [P6-04 报告](reports/p6-04-build-runtime-catalog-quota.md) | DONE |
| P6-05 | Plan 12；Matrix `F10`、`F16-F18`、`G25` | ADR-0045、BC-PROVIDER-004 | Versioned tenant HMAC cache identity, no raw key upstream, exact affinity and break evidence; reopened tenant-isolation/rebind evidence passed. | [P6-05 报告](reports/p6-05-build-cache-affinity.md) | DONE |
| P6-06 | Plan 12；Matrix `D27`、`F07`、`F17` | ADR-0045、BC-PROVIDER-004 | Exact response-owner Credential binding and encrypted tenant/model/session replay; reopened ownership/replay encrypted-clear evidence passed. | [P6-06 报告](reports/p6-06-build-response-ownership-replay.md) | DONE |
| P6-07 | Plan 12；Matrix `E06-E12` | ADR-0045、BC-PROVIDER-004 | Safe Build 401/403/429/quota/transient action matrix; reopened fail-safe failure-action evidence passed. | [P6-07 报告](reports/p6-07-build-failure-classification.md) | DONE |
| P6-08 | Plan 12；P6 matrix | ADR-0045、BC-PROVIDER-004 | Read-only clean-room structural differential with intentional differences; reopened report and no-reference-source-import review passed. | [P6-08 报告](reports/p6-08-grok-build-clean-room-differential.md) | DONE |
| G6 | Plan G6；P6 Matrix `C/E/F/G`；`CR-P6-03-014` 至 `CR-P6-03-025` | P6 ADR/Contract 集合，特别是 [ADR-0045](adr/ADR-0045-grok-build-runtime-continuity.md) / [BC-PROVIDER-004](contracts/BC-PROVIDER-004-grok-build-runtime-continuity.md) | Reopened local Full gate and independent review passed. T26/T33 give direct non-streaming/SSE Canonical lifecycle evidence; [remediated tag Delivery Gate](https://github.com/Ricardo121380/cpa-rust-gateway/actions/runs/29974725810) passed Classify, Fast, Full supply-chain, and Required. | [G6 报告](reports/g6-gate-report.md) | DONE |
| P7-01 | Plan 13；Matrix `C36-C38`、`E25-E26` | [ADR-0046](adr/ADR-0046-kiro-credential-runtime-boundary.md)、[BC-CRED-005](contracts/BC-CRED-005-kiro-credential-runtime.md) | Strict separate Social/Enterprise/API-key model, exact-Credential AEAD, injected refresh, bounded same-ID singleflight and revision CAS | [P7-01 报告](reports/p7-01-kiro-credential-runtime.md) | LOCAL_PASS_PENDING_PHASE_GATE |
| P7-02 | Plan 13；Matrix `C39-C40` | [ADR-0047](adr/ADR-0047-kiro-endpoint-policy.md)、[BC-PROVIDER-005](contracts/BC-PROVIDER-005-kiro-endpoint-policy.md) | Strict API Region and fixed IDE/CLI URL, Header, Origin, API-key marker, and Thinking-placement policy | [P7-02 报告](reports/p7-02-kiro-endpoint-policy.md) | LOCAL_PASS_PENDING_PHASE_GATE |
| P7-03 | Plan 13；Matrix `C43` | [ADR-0048](adr/ADR-0048-kiro-profile-arn-lifecycle.md)、[BC-PROVIDER-006](contracts/BC-PROVIDER-006-kiro-profile-arn-lifecycle.md) | Validated Builder/Enterprise/API-key profile lifecycle, injected lookup/fallback, body injection, and redacted provenance audit | [P7-03 报告](reports/p7-03-kiro-profile-arn.md) | LOCAL_PASS_PENDING_PHASE_GATE |
| P7-04 | Plan 13；Kiro Conversation Request | [ADR-0049](adr/ADR-0049-kiro-canonical-conversation-request.md)、[BC-PROVIDER-007](contracts/BC-PROVIDER-007-kiro-canonical-conversation-request.md) | Pure selected-model Canonical text conversation conversion, explicit environment context, IDE/CLI origin, and declared Tool envelope | [P7-04 报告](reports/p7-04-kiro-conversation-request.md) | LOCAL_PASS_PENDING_PHASE_GATE |
| P7-05 | Plan 13；Kiro AWS EventStream | [ADR-0050](adr/ADR-0050-kiro-eventstream-framing.md)、[BC-PROVIDER-008](contracts/BC-PROVIDER-008-kiro-eventstream-framing.md) | Bounded incremental frame/header parsing, CRC validation, chunk-invariant recovery, and terminal corruption limit | [P7-05 报告](reports/p7-05-kiro-eventstream-framing.md) | LOCAL_PASS_PENDING_PHASE_GATE |
| P7-06 | Plan 13；`C35`、`G28` | [ADR-0051](adr/ADR-0051-kiro-dynamic-capability-snapshots.md)、[BC-PROVIDER-009](contracts/BC-PROVIDER-009-kiro-dynamic-capability-snapshots.md) | Exact-Credential dynamic models/subscription capability snapshots, P4 Fresh/Stale last-success fallback, partial-failure isolation, and no synthetic Thinking models | [P7-06 报告](reports/p7-06-kiro-dynamic-capability-snapshots.md) | LOCAL_PASS_PENDING_PHASE_GATE |
| P7-07 | Plan 13；`C41-C44`、`E25` | [ADR-0052](adr/ADR-0052-kiro-semantic-tool-thinking-mapping.md)、[BC-PROVIDER-010](contracts/BC-PROVIDER-010-kiro-semantic-tool-thinking-mapping.md) | Historical Tool/result pairing, IDE/CLI Thinking placement, strict EventStream Tool completion, AskUserQuestion schema projection, Plan Mode, and chunk-invariant Canonical semantics | [P7-07 报告](reports/p7-07-kiro-tool-thinking-compatibility.md) | LOCAL_PASS_PENDING_PHASE_GATE |
| P7-08 | Plan 13；`C45-C47`、`E26` | [ADR-0053](adr/ADR-0053-kiro-failure-owner-classification.md)、[BC-PROVIDER-011](contracts/BC-PROVIDER-011-kiro-failure-owner-classification.md) | Safe network/account/model/quota/ordinary-429 ownership classification with a single non-mutating remediation action | [P7-08 报告](reports/p7-08-kiro-failure-classification.md) | LOCAL_PASS_PENDING_PHASE_GATE |
| P7-09 | Plan 13；`G24`、`G28`; `CR-P8-DEFER-001` | P7-02 through P7-08 differential corpus | Native IDE/CLI `InferenceAdapter` and DNS-pinned EventStream vertical slice; Kiro-RS read-only catalog projection and bounded Claude Code `--bare` compatibility evidence | [P7-09 report](reports/p7-09-kiro-rs-differential-bare-e2e.md) | DEFERRED (final external-authentication package) |
| P8-01 | Plan 14；`CR-P7-DEFER-002`; Matrix `C01`、`C31`、`C33`、`G24`、`G28` | [ADR-0054](adr/ADR-0054-grok-official-api-key-catalog-boundary.md)、[BC-PROVIDER-012](contracts/BC-PROVIDER-012-grok-official-api-key-catalog.md) | Isolated `grok.official` API-key type, exact fixed `GET /v1/models` request/egress handoff, strict bounded Catalog parser, and exact Endpoint/Credential source | [P8-01 report](reports/p8-01-grok-official-catalog.md) | LOCAL_PASS_PENDING_PHASE_GATE |
| P8-02 | Plan 14；`CR-P7-DEFER-002`; Matrix `C01`、`C03`、`C31`、`G24`、`G27` | [ADR-0055](adr/ADR-0055-grok-official-responses-boundary.md)、[BC-PROVIDER-013](contracts/BC-PROVIDER-013-grok-official-responses-boundary.md) | Isolated Official API-key `POST /v1/responses`, bounded strict text-only JSON/SSE codec, exact egress/adapter vertical slice, chunk invariance, and one terminal stream-error boundary | [P8-02 report](reports/p8-02-grok-official-responses.md) | LOCAL_PASS_PENDING_PHASE_GATE |
| P8-03 | Plan 14；`CR-P7-DEFER-002`; Matrix `C01`、`C31`、`C33`、`E11`、`G16`、`G26` | [ADR-0056](adr/ADR-0056-grok-official-rate-limit-billing-metadata.md)、[BC-PROVIDER-014](contracts/BC-PROVIDER-014-grok-official-rate-limit-billing-metadata.md) | Official fixed-header complete rate-limit/reset metadata, duplicate visibility/rejection, and non-financial provider-reported usage metadata | [P8-03 report](reports/p8-03-grok-official-metadata.md) | LOCAL_PASS_PENDING_PHASE_GATE |
| P8-04 | Plan 14；`CR-P7-DEFER-002`; Matrix `B11`、`B12`、`B16`、`C01`、`C03`、`C18`、`C31`、`F02` | [ADR-0057](adr/ADR-0057-grok-official-tool-reasoning-capability-boundary.md)、[BC-PROVIDER-015](contracts/BC-PROVIDER-015-grok-official-tool-reasoning-capability.md) | Isolated Official Function Tool/history/Reasoning codec, exact semantic capability declaration, strict JSON-object Tool state, and explicit native Search non-capability | [P8-04 report](reports/p8-04-grok-official-capabilities.md) | LOCAL_PASS_PENDING_PHASE_GATE |
| P8-05 | Plan 14；`CR-P7-DEFER-002`; Matrix `C01`、`C03`、`C31`、`C33`、`F07`、`G24-G27` | [ADR-0058](adr/ADR-0058-grok-official-runtime-isolation.md)、[BC-PROVIDER-016](contracts/BC-PROVIDER-016-grok-official-runtime-isolation.md) | Exact Official Header-to-Router quota state, stateless Official continuity, value-free 401/403/429/transient owner classification, and tested Build state/affinity isolation | [P8-05 report](reports/p8-05-grok-official-build-isolation.md) | LOCAL_PASS_PENDING_PHASE_GATE |
| P8-06 | Plan 14；`CR-P7-DEFER-002`; Matrix `C01`、`C03`、`C04`、`C31`、`C33`、`F07`、`G24-G27` | [ADR-0059](adr/ADR-0059-grok-official-local-differential-and-error-matrix.md)、[BC-PROVIDER-017](contracts/BC-PROVIDER-017-grok-official-local-differential-and-error-matrix.md) | Synthetic JSON/SSE semantic differential; 96 independent decoders across 12 barrier-synchronized OS threads; exact target-local status/quota matrix with Build isolation | [P8-06 report](reports/p8-06-grok-official-local-differential.md) | LOCAL_PASS_PENDING_PHASE_GATE |
| P8-07 | Plan 14；§20.1；`CR-P8-DEFER-001`; Matrix `C01`、`C03`、`C31`、`G24-G27` | [ADR-0060](adr/ADR-0060-grok-official-authorized-one-probe.md)、[BC-E2E-004](contracts/BC-E2E-004-grok-official-authorized-one-probe.md) | Ignored zero-network default harness; fixed Official direct DNS-pinned one-send E2E only after P8 API-key/model authorization | [P8-07 report](reports/p8-07-authorized-official-probe.md) | DEFERRED (final external-authentication package) |
| G8 | Plan G8；P8 Matrix `C/F/G`; §20.1；`CR-P8-DEFER-001` | P8 ADR/Contract 集合，特别是 [ADR-0060](adr/ADR-0060-grok-official-authorized-one-probe.md) / [BC-E2E-004](contracts/BC-E2E-004-grok-official-authorized-one-probe.md) | P8 local evidence is ready; G8's Official E2E and P8 Phase Delivery Gate are deferred to the final external-authentication package. P7 Kiro OAuth remains a separate proof. | [P8-07 report](reports/p8-07-authorized-official-probe.md) | DEFERRED (final external-authentication package) |
| P9-01 | Plan 15；`CR-P9-LOCAL-001`; Matrix `C29`、`C31`、`E27-E29` | [ADR-0061](adr/ADR-0061-grok-web-sso-credential-lineage-lifecycle.md)、[BC-CRED-006](contracts/BC-CRED-006-grok-web-sso-credential-lineage-lifecycle.md) | Strict SSO Cookie import, opaque lineage, zeroized/redacted Cookie values, injected AEAD envelope, expiry validation, and isolated revision-CAS lifecycle | [P9-01 report](reports/p9-01-grok-web-sso-credentials.md) | DONE |
| P9-02 | Plan 15；`CR-P9-LOCAL-001`; Matrix `C29`、`C31`、`D28`、`E27-E29` | [ADR-0062](adr/ADR-0062-grok-web-browser-egress-session-fingerprint.md)、[BC-PROVIDER-018](contracts/BC-PROVIDER-018-grok-web-browser-egress-session.md) | Immutable credential/Cookie/User-Agent/TLS-profile/Proxy egress fingerprint, scoped zeroized Cookie headers, and exact credential replacement isolation | [P9-02 report](reports/p9-02-grok-web-browser-egress-session.md) | DONE |
| P9-03 | Plan 15；`CR-P9-LOCAL-001`; Matrix `C29-C31`、`D28`、`E27-E29` | [ADR-0063](adr/ADR-0063-grok-web-fixture-chat-stream-boundary.md)、[BC-PROVIDER-019](contracts/BC-PROVIDER-019-grok-web-fixture-chat-stream.md) | Non-routable fixture-only BrowserEgressSession-bound text request blueprint, strict bounded SSE grammar, Canonical lifecycle validation, chunk invariance, and no live Web send capability | [P9-03 report](reports/p9-03-grok-web-fixture-chat-stream.md) | DONE |
| P9-04 | Plan 15；`CR-P9-LOCAL-001`; Matrix `C29-C31`、`D28`、`E27-E29` | [ADR-0064](adr/ADR-0064-grok-web-conversation-egress-binding.md)、[BC-CONT-003](contracts/BC-CONT-003-grok-web-conversation-egress-binding.md) | Exact account/lineage/revision/expiry/egress-bound opaque Conversation and Parent lifecycle, local account-unavailable projection, and redacted diagnostics | [P9-04 report](reports/p9-04-grok-web-conversation-binding.md) | DONE |
| P9-05 | Plan 15；`CR-P9-LOCAL-001`; Matrix `C29`、`D28`、`E27-E29` | [ADR-0065](adr/ADR-0065-grok-web-statsig-cache-ssrf-boundary.md)、[BC-SEC-003](contracts/BC-SEC-003-grok-web-statsig-cache-ssrf-boundary.md) | Exact method/path/environment zeroizing signature cache, single-key 403 invalidation, and injected P2 HTTPS/allowlist/DNS/CIDR/redirect admission with no send capability | [P9-05 report](reports/p9-05-grok-web-statsig-cache-ssrf.md) | DONE |
| P9-06 | Plan 15；`CR-P9-LOCAL-001`; Matrix `C31`、`C33`、`C34`、`D28`、`E27-E29` | [ADR-0066](adr/ADR-0066-grok-web-source-labelled-quota-observations.md)、[BC-PROVIDER-020](contracts/BC-PROVIDER-020-grok-web-source-labelled-quota.md) | Strict bounded synthetic REST/gRPC-Web quota decode, source/window isolation, `Observed` confidence, and exact browser-egress lifecycle binding | [P9-06 report](reports/p9-06-grok-web-source-labelled-quota.md) | DONE |
| P9-07 | Plan 15；`CR-P9-LOCAL-001`; Matrix `C29-C31`、`D28`、`E10`、`E22`、`E27-E29` | [ADR-0067](adr/ADR-0067-grok-web-403-egress-account-attribution.md)、[BC-SEC-004](contracts/BC-SEC-004-grok-web-403-egress-account-attribution.md) | Value-free generic-403 exact-egress rejection, separately evidenced exact account-forbidden lifecycle, owner enforcement, and no cross-provider state mutation | [P9-07 report](reports/p9-07-grok-web-403-egress-account-attribution.md) | DONE |
| P9-08 | Plan 15；`CR-P9-LOCAL-001`; Matrix `C30`、`C31`、`D28`、`F17` | [ADR-0068](adr/ADR-0068-grok-web-explicit-tool-emulation.md)、[BC-PROVIDER-021](contracts/BC-PROVIDER-021-grok-web-explicit-tool-emulation.md) | Default-off zero-addendum Web Tool convention, explicit `Emulated` metadata, no native Tool capability claim, bounded prompt injection only when enabled | [P9-08 report](reports/p9-08-grok-web-explicit-tool-emulation.md) | DONE |
| P9-09 | Plan 15；`CR-P9-CANARY-001/002`; Matrix `C29-C34`、`D28-D30`、`E27-E29`、`F17`、`G24-G28` | P9 ADR/Contract set | Fixed three-request Canary: a local direct 4xx remains egress-only, while same-source server egress plus current signing material passed response admission and the complete Canonical text lifecycle. Live decoder rejects text rewind, identity change, duplicate final, malformed and incomplete frames. | [P9-09 report](reports/p9-09-authorized-web-canary.md) | DONE |
| G9 | Plan G9；`CR-P9-CANARY-001/002`; Matrix `C29-C34`、`D28-D30`、`E27-E29`、`F17`、`G24-G28` | P9 ADR/Contract set | P9 local evidence, constrained Canary, independent review, and Full gate passed. [P9 Delivery Gate](https://github.com/Ricardo121380/cpa-rust-gateway/actions/runs/30009735294) passed Classify, Fast, Full supply-chain, and Required; P10 is now eligible but not started. | [G9 report](reports/g9-gate-report.md) | DONE |
| P10-01 | Plan 16；Matrix `H01-H21`、`J02`、`J08-J09`、`J11-J15`、`J18-J20` | [ADR-0069](adr/ADR-0069-versioned-management-openapi-contract.md)、[BC-MGMT-002](contracts/BC-MGMT-002-versioned-management-openapi.md) | Versioned contract-only `/admin/` resource surface, independent Management Key, version plus `If-Match` graph mutations, non-retrievable Secret and Client-Key schemas, deferred-operation ownership, no generic proxy/listener. | [P10-01 report](reports/p10-01-management-openapi.md) | LOCAL_PASS_PENDING_PHASE_GATE |
| P10-02 | Plan 16；Matrix `H01-H02`、`H21`、`J02`、`J08-J09` | [ADR-0070](adr/ADR-0070-management-http-admission-boundary.md)、[BC-MGMT-003](contracts/BC-MGMT-003-management-http-admission.md) | Separate `mgmt_` key, actual-peer loopback/private admission, fixed audit identity, default-deny browser Origin and same-origin CSRF boundary; no CRUD/UI route, listener or data-plane mutation. | [P10-02 report](reports/p10-02-management-http-admission.md) | LOCAL_PASS_PENDING_PHASE_GATE |
| P10-03 | Plan 16；Matrix `H01-H02`、`H21`、`J02`、`J08-J09` | [ADR-0071](adr/ADR-0071-management-spa-generated-client-build.md)、[BC-MGMT-004](contracts/BC-MGMT-004-management-spa-generated-client.md) | Independent static TypeScript shell and lockfile-pinned compiler; 65-operation OpenAPI-generated client with relative same-origin, key/CSRF callback and JSON/binary body boundaries; repeatable build and fake-fetch safety checks. | [P10-03 report](reports/p10-03-management-spa-generated-client.md) | LOCAL_PASS_PENDING_PHASE_GATE |
| P10-04 | Plan 16；Matrix `H01-H02`、`H21`、`J02`、`J08-J09` | [ADR-0072](adr/ADR-0072-protected-management-resource-workflows.md)、[BC-MGMT-005](contracts/BC-MGMT-005-protected-management-resource-workflows.md) | P10-02-guarded Version/ETag/audit resource CRUD, immediate AEAD Credential sealing and metadata-only responses; path-owned binding identity; zero-send default Endpoint/Catalog/OAuth seam; generated-client SPA and local browser fixture evidence. | [P10-04 report](reports/p10-04-management-resource-workflows.md) | LOCAL_PASS_PENDING_PHASE_GATE |
| P10-05 | Plan 16；Matrix `H03`、`H05-H06`、`H18`、`H21`、`L17-L20`、`L27-L29`、`L35` | [ADR-0073](adr/ADR-0073-protected-routing-client-key-workflows.md)、[BC-MGMT-006](contracts/BC-MGMT-006-protected-routing-client-key-workflows.md) | P10-02-guarded Version/ETag/audit draft Public Model/Alias/Route/Candidate/Access Group/grant/Client Key workflows; immediate HMAC-only Key issue with one-time SPA pane; local topology validation and fail-closed legacy Route response. | [P10-05 report](reports/p10-05-protected-routing-client-key-workflows.md) | LOCAL_PASS_PENDING_PHASE_GATE |
| P10-08 | Plan 16；Matrix `H01-H22`、`J11-J15`、`J18-J20` | [ADR-0074](adr/ADR-0074-encrypted-backup-empty-target-restore.md)、[BC-MGMT-007](contracts/BC-MGMT-007-encrypted-control-plane-backup.md) | Independent XChaCha20-Poly1305 Backup Key, authenticated bounded SQLite artifact, safe preflight, same-directory validation/migration and empty-target-only recovery; protected binary API and one-time browser file handling. | [P10-08 report](reports/p10-08-encrypted-backup-restore.md) | LOCAL_PASS_PENDING_PHASE_GATE |
| P10-09 | Plan 16；Matrix `H01-H22`、`J02`、`J08-J09`、`J11-J15`、`J18-J20` | [ADR-0075](adr/ADR-0075-embedded-management-ui-inference-isolation.md)、[BC-MGMT-008](contracts/BC-MGMT-008-embedded-management-ui-inference-isolation.md) | Build-time embedded closed management asset map with HTTP-delivered browser hardening and a dedicated UI configuration that public inference routing never registers. | [P10-09 report](reports/p10-09-embedded-management-ui.md) | LOCAL_PASS_PENDING_PHASE_GATE |

## P11 追踪

| Task | 需求来源 | ADR/Contract | 实现或检查 | 验证证据 | 状态 |
|---|---|---|---|---|---|
| P11-03 | Plan 17、21；Matrix `K01-K12`、`G05`、`G12-G15`；Behavior 1/4/5/9/17/20 | P1/P3 existing performance boundaries; no new runtime contract | Offline deterministic Mock Provider and in-process Actix Responses Criterion baselines, explicit P99/throughput/RSS thresholds and fail-closed comparison | [P11-03 benchmark report](reports/p11-03-benchmark-baseline.md) | LOCAL_PASS_PENDING_PHASE_GATE |

## P12 追踪

### CPAR / Autoreg 项目边界（CR-P12-AUTOREG-SEPARATION-001/002 + CR-P13-RUNTIME-OAUTH-REFRESH-001）

- Autoreg 独立负责注册、首次 SSO/OAuth、refresh grant 撤销后的交互 reauth、账号权益修复、账号源
  生命周期健康、replenishment 与 scheduler；这些结果不计为 CPAR/P12 的账号修复工作。
- CPAR/P12 独立负责外部凭证进入 CPAR 后的严格导入、Provider/Channel/Route binding、credential pool
  Health/Quota/Circuit、lease、cooldown、failure feedback、运行时可用性和 CPAR 公共 Base URL + client key
  反代；对已保存且支持 exact-channel refresh 的 OAuth，CPAR 还负责日常自动续期、加密 CAS 与运行时
  原子替换。CPAR 可参考 grok2api 行为，但不依赖 Autoreg 或 grok2api 的数据库/HTTP/worker。
- `CredentialUnauthorized`、expiry、Quota、cooldown、Circuit 和 `EgressRejected` 由 CPAR 记录、隔离和
  fail closed；`refresh_due` 由 CPAR worker 处理，只有 grant 撤销后的登录/权益根因修复回到 Autoreg；
  Provider-specific egress 属 CPAR。
- P12-10D 中的 `refresh_due` 是 CPAR 的可执行状态；`reauth_required` 表示自动 refresh 已不能恢复，
  此时新的授权凭证由 Autoreg/operator 外部交付后再经 CPAR import/CAS 替换。
- 历史 P12-10I receipt 保持不可变；报告中应区分 `AUTOREG_ACCOUNT_SOURCE_RESULT`、
  `CPAR_RUNTIME_POOL_STATE`、`CPAR_IMPORT_RESULT` 和 `CPAR_PUBLIC_PROXY_RESULT`。
- P12-10H 全池 Console 外部 sweep 与 P12-10I-22/I-24 单账号 Console 反代成功属于不同覆盖范围，不能互相覆盖。

| Task | 需求来源 | ADR/Contract | 实现或检查 | 验证证据 | 状态 |
|---|---|---|---|---|---|
| P12-01 | Plan 18；§22 供应链纪律 | `CR-P12-01-001`（OIDC keyless 签名边界）、`CR-P12-01-002`（双目标原生发布矩阵） | `release-artifact.yml` 双目标 matrix（x86_64/aarch64，各自同架构 runner、无 qemu）；`p12-release-artifact.rb` 封闭目标表推导二进制名/ELF `e_machine`/OCI architecture/基础镜像 digest；`generate-p12-01-sbom.rb` 封闭目标白名单；`Dockerfile` 逐架构传入基础镜像并由 `base.name` 复核 | [P12-01 发布产物验收与双目标修订](reports/p12-01-release-artifact.md)：[run 30533211028](https://github.com/Ricardo121380/cpa-rust-gateway/actions/runs/30533211028) 两 job SUCCESS，两份产物本地签名+回执复验通过 | DONE |
| P12-05 | Plan 2.1；docs/05 §M0-D、§15 | [BC-PROTOCOL-007](contracts/BC-PROTOCOL-007-api-format-adapter-registry.md)、[BC-ROUTER-001](contracts/BC-ROUTER-001-validated-route-compiler.md) | `gateway-protocol` `ApiFormat` + `ApiFormatAdapterRegistry`、Route Compiler `unsupported_endpoint_api_format`、P12 per-Endpoint adapter composition | — | LOCAL_PASS_PENDING_PHASE_GATE |
| P12-08A | Plan 18；`CR-P12-COMPAT-001`；Matrix `A09`、`B05`、`B08`、`L07` | [BC-PROTOCOL-008](contracts/BC-PROTOCOL-008-openai-chat-completions-codec.md) | `protocol-openai-chat` strict request/response/SSE codec；duplicate-name、Tool lifecycle、参数分片不变性、Usage 溢出、finish→usage→`[DONE]` 回归 | [P12-08A report](reports/p12-08a-openai-chat-codec.md) | LOCAL_PASS_PENDING_PHASE_GATE |
| P12-08B | Plan 18；`CR-P12-COMPAT-001`；Matrix `A09`、`B05`、`G01-G04` | [BC-HTTP-002](contracts/BC-HTTP-002-actix-chat-completions-boundary.md) | 认证优先、4 MiB 有界正文、snapshot 路由、Canonical transport、JSON/SSE、keepalive/cancel/FSE 共享边界与独立 `openai_chat_completions` Request event | [P12-08B report](reports/p12-08b-actix-chat-http.md) | LOCAL_PASS_PENDING_PHASE_GATE |
| P12-07 | Plan 18；功能矩阵 A17 | `CR-P12-ROLLOUT-001`（分流层定在服务器本地 Caddy）、`CR-P12-07-001`（模板、回滚 preimage、RTO 测量） | [`deploy/caddy/canary.Caddyfile`](../deploy/caddy/canary.Caddyfile) 按非机密 `rgw_` 前缀在两个头上分流到 18180、缺省留在 incumbent，刻意不含 18181 路由、`encode` 与全局 `servers` 超时块（后者按监听地址生效会波及同一 :443 上的其余站点）；[`deploy/caddy/rollback.Caddyfile`](../deploy/caddy/rollback.Caddyfile) 为回滚 preimage；[`deploy/caddy/staging-domain.Caddyfile`](../deploy/caddy/staging-domain.Caddyfile) 为暴露前验证域名，`scripts/p12-07-verify-exposure.sh` 以八项 fail-closed 断言验证 DNS/TLS/认证/管理面边界，含合法 key 正向路径以免“拒绝一切”的坏路由蒙混过关；`scripts/check-p12-caddy-split.rb` 拒绝全局 `servers` 块，并在真有超时被引入时与 Rust 常量逐项比对；`scripts/p12-09-measure-caddy-rto.sh` 按观测到的路由变化计时 | [暴露前验证回执](reports/p12-07-exposure-receipt.md)：七项 fail-closed 断言全通过；Caddy 变更前备份 preimage 并以 validate/adapt 证明其余五站点未变；未录入真实上游凭据故 `valid_key_accepted` 为 SKIP，该域名无限流已记为缺口；`scripts/test-p12-caddy-split.sh` 15 条回归路径实测拒绝；服务器现行配置未变 | LOCAL_PASS_PENDING_PHASE_GATE |
| P12-06 | Plan 18；docs/04 Kiro 渠道参考 | [BC-PROTOCOL-007](contracts/BC-PROTOCOL-007-api-format-adapter-registry.md)（放宽为一格式多适配器）、`CR-P12-06-003`（取证范围）、`CR-P12-06-004`（Kiro 接线） | `ApiFormat::adapter_ids()` 取代唯一 `adapter_id()`，发布期与装配期同表判定集合成员；`ApiFormatAdapterRegistry` 改按 `adapter_id` 索引并拒绝跨格式绑定；新增 `kiro.messages` 适配器与 `apps/gateway` 的 provider-kiro 边（经其重导出消费 Provider trait，不新增 gateway-provider 边）；Kiro Endpoint 的 host+path 必须等于 policy 由 kind/Region 派生的 URL | `gateway-protocol`/`gateway-control`/`gateway` 定向测试与全量 clippy 通过；覆盖同格式双适配器解析、跨格式借用被拒、未知 adapter_id 被拒、ide/cli 派生与外来 host 被拒 | IN_PROGRESS（接线完成，Kiro 取证与性能基线待执行） |
| P12-08 | Plan 18 Canary 规则与 G12 门禁 | `CR-P12-ROLLOUT-001`（分流机制）、`CR-P12-08-001`（样本量、严重度分级、可观测性口径） | 阶段门槛按 1pp 触发阈值反推为 1250 并给出基线样本量表；50% 阶段 24h；四级严重度分级；判据信号来源表明确 TTFT/P95 服务端不可观测；`scripts/check-p12-08-canary-thresholds.rb` 重算统计并断言分级与口径未被静默改动 | [Runbook §7 Canary 阶段判据](p12-rollout-runbook.md)；`check.sh docs` 通过，四类回归注入均被拒 | PENDING（判据已定，执行待 P12-06/P12-07） |

## P13 追踪

| Task | 需求来源 | ADR/Contract | 实现或检查 | 验证证据 | 状态 |
|---|---|---|---|---|---|
| P13-04A | Plan 19；`CR-P13-001`；P10 management baseline | [ADR-0076](adr/ADR-0076-provider-aware-management-inventory.md)、[BC-MGMT-009](contracts/BC-MGMT-009-provider-aware-operational-inventory.md) | 已实现 `GET /admin/operations/account-pools`：选定 Config Version 的 Provider/Channel/Account/Binding/Route typed read projection、过滤和 revision-bound keyset pagination；不含 Secret/URL/live state，不调用 Provider | [P13-04A report](reports/p13-04a-management-operational-inventory.md)；正式 Delivery Gate run 31858904767 | DONE_WITH_BOUNDARY |
| P13-04B | Plan 19；`CR-P13-001`；P3/P4 event log 与 P10 management baseline | [ADR-0077](adr/ADR-0077-durable-usage-cost-operations-read-model.md)、[BC-MGMT-010](contracts/BC-MGMT-010-durable-usage-cost-operations.md) | 已实现 `GET /admin/operations/usage`：只读、有限事件扫描，按 Provider/Channel/Account/public model/protocol/Client Key/Access Group 聚合 Request/Attempt/Usage lineage；token 带 confidence，费用明确 `unpriced`；复用既有 P10 audit 与 runtime quota，不调用 Provider | [P13-04 closeout report](reports/p13-04-management-operations.md)；正式 Delivery Gate run 31858904767 | DONE_WITH_BOUNDARY |
| P13-05A | Plan 19；`CR-P13-001`；P13-04 durable Usage read model | [ADR-0078](adr/ADR-0078-versioned-billing-catalog-and-ledger.md)、[BC-MGMT-011](contracts/BC-MGMT-011-versioned-billing-catalog-ledger.md) | `gateway-store` migration 0014 与 `SqliteBillingLedger`；`gateway-control::billing_service::quote_usage` 固定整数计价；幂等 source-event replay、conflict、retention/reopen tests | [P13-05A report](reports/p13-05a-billing-ledger-foundation.md)；正式 Delivery Gate run 31858904767 | DONE_WITH_BOUNDARY |
| P13-05B | P13-05A ledger/catalog；P4 durable event log；P10 management admission | [ADR-0079](adr/ADR-0079-billing-materialization-and-read-model.md)、[BC-MGMT-012](contracts/BC-MGMT-012-billing-materialization-read-model.md) | migration 0015 checkpoint；bounded ordinal event read；restart-safe Usage lineage materializer；protected billing filters/snapshot cursor/status summary；OpenAPI/client/HTTP secret regression | [P13-05B report](reports/p13-05b-billing-materialization-read-model.md)；正式 Delivery Gate run 31858904767 | DONE_WITH_BOUNDARY |
| P13-05C | P13-05A immutable catalog；P10 Management Key/CSRF/revision/audit | [ADR-0080](adr/ADR-0080-protected-billing-catalog-management.md)、[BC-MGMT-013](contracts/BC-MGMT-013-protected-billing-catalog-management.md) | protected catalog list/import/forward-rollback；catalog + draft revision + audit same-transaction commit；OpenAPI/client；CSRF/conflict/stale-revision/no-secret HTTP regression | [P13-05C report](reports/p13-05c-billing-catalog-management.md)；正式 Delivery Gate run 31858904767 | DONE_WITH_BOUNDARY |
| P13-06A | P13-04 management/OpenAPI baseline；existing EndpointCredentialPools and runtime Health/Quota/Circuit registries | [ADR-0081](adr/ADR-0081-provider-owned-account-pool-facade.md)、[BC-MGMT-014](contracts/BC-MGMT-014-provider-owned-account-pool-inventory.md) | Provider-owned secret-free snapshot/query/cursor/facade；protected `GET /admin/operations/provider-account-pools`；auth/runtime status separation；snapshot/filter-bound keyset pagination；no Provider send path or cross-Provider fallback | [P13-06A report](reports/p13-06a-provider-account-pool-facade.md)；正式 Delivery Gate run 31858904767 | DONE_WITH_BOUNDARY |
| P13-06B | P13-06A facade；existing compiled account pools and exact runtime Health/Quota registries；native Grok metadata | [ADR-0082](adr/ADR-0082-provider-runtime-pool-adapter.md)、[BC-MGMT-015](contracts/BC-MGMT-015-provider-runtime-pool-adapter.md) | application composition injects a read-only adapter over the same `EndpointCredentialPools`/Health/Quota objects used by routing；ordinary Config bindings plus same-runtime-row native Grok metadata/pool；query-clock cooldown、exact diagnostic/drift、model-scoped Health/Quota、five-second freshness + eight-snapshot/two-minute cursor retention、instance nonce 与 bounded filter/ID 回归；management build failure 为 rejecting facade/503 且 serving data plane 不变；no Provider I/O, refresh, scheduler or production mutation | [P13-06B report](reports/p13-06b-provider-runtime-pool-adapter.md)；正式 Delivery Gate run 31858904767；既有 P12 Grok suites 仅作回归证据 | DONE_WITH_BOUNDARY |
| P13-06C | P13-06A/B provider account-pool facade/adapter；P10 protected management admission/audit；durable Attempt event log | [ADR-0083](adr/ADR-0083-provider-account-operator-actions.md)、[BC-MGMT-016](contracts/BC-MGMT-016-provider-account-operator-actions-and-failure-feedback.md) | protected exact-account `cool_down`/`request_recovery` actions over the same serving Health/Quota registries；bounded, newest-first, secret-free Attempt failure feedback；selected Config Version admission and resource audit; no Config revision, Provider I/O, refresh/reauth or cross-Provider fallback | [P13-06C report](reports/p13-06c-provider-account-operator-actions.md)；正式 Delivery Gate run 31858904767 | DONE_WITH_BOUNDARY |
| P13-07A | Plan 19；P13-05 versioned cost；P13-06 shared account-pool state；existing RouteCredentialScheduler | [ADR-0084](adr/ADR-0084-provider-scoped-deterministic-routing-selector.md)、[BC-ROUTE-006](contracts/BC-ROUTE-006-provider-scoped-deterministic-selector.md) | side-effect-free Provider-scoped selector；explicit Health/Quota/capability/expiry/concurrency rejections；known-vs-unknown cost/quota；overflow-safe least-loaded ordering；duplicate/identity/candidate-count bounds；不跨 Provider fallback，不获取 lease | [P13-07A report](reports/p13-07a-provider-scoped-selector.md)；local Full `43/43`；`phase-p13-routing-complete` @ `0c338ee8eef76e470c55515a24728324684365c5`；[Gate 31875826495](https://github.com/Ricardo121380/cpa-rust-gateway/actions/runs/31875826495) Authorize/Fast/Full/Required 全部成功（`3s`/`5m57s`/`1m16s`/`2s`） | DONE_WITH_BOUNDARY |
| P13-07B | P13-07A selector；same serving RouteCredentialScheduler/pools；shared Health/Quota；P10 Route Explain | [ADR-0085](adr/ADR-0085-provider-scoped-route-explain-composition.md)、[BC-ROUTE-007](contracts/BC-ROUTE-007-provider-scoped-route-explain.md) | read-only Provider-scoped Route Explain composition；expiry-aware base evidence；known-vs-unknown quota；optional exact provider scope；multi-Provider omission fails closed；no second lease owner/Provider I/O/cross-Provider fallback | [P13-07B report](reports/p13-07b-provider-scoped-route-explain.md)；OpenAPI/Prism sync and cross-boundary log；local Full `43/43`；`phase-p13-routing-complete` @ `0c338ee8eef76e470c55515a24728324684365c5`；[Gate 31875826495](https://github.com/Ricardo121380/cpa-rust-gateway/actions/runs/31875826495) Authorize/Fast/Full/Required 全部成功（`3s`/`5m57s`/`1m16s`/`2s`） | DONE_WITH_BOUNDARY |
| P13-07C | P13-07A selector；P13-07B shared scheduler composition；existing AttemptOrchestrator/RouteSnapshot/credential pools/Health/Quota | [ADR-0086](adr/ADR-0086-provider-scoped-serving-lease-revalidation.md)、[BC-ROUTE-008](contracts/BC-ROUTE-008-provider-scoped-serving-lease-revalidation.md) | selector-driven serving candidate order followed by same-scheduler exact lease revalidation；fresh expiry/Health/Quota/binding/capacity checks；unique Provider only；multi-Provider no-scope fail closed；preserve max_attempts/first-semantic-event/Config Version/cancellation and no cross-Provider fallback | [P13-07C report](reports/p13-07c-serving-lease-revalidation.md)；router 121、gateway 100、HTTP 116 passed / 4 ignored；无公开协议/OpenAPI/Prism 变化；local Full `43/43`；`phase-p13-routing-complete` @ `0c338ee8eef76e470c55515a24728324684365c5`；[Gate 31875826495](https://github.com/Ricardo121380/cpa-rust-gateway/actions/runs/31875826495) Authorize/Fast/Full/Required 全部成功（`3s`/`5m57s`/`1m16s`/`2s`） | DONE_WITH_BOUNDARY |
| P13-07D | P13-05 immutable catalog；P13-07A/B/C selector/shared scheduler/exact lease；P10 Config lifecycle and protected management | [ADR-0087](adr/ADR-0087-config-bound-routing-price-evidence.md)、[BC-ROUTE-009](contracts/BC-ROUTE-009-config-bound-routing-price-evidence.md) | draft Config Version exact catalog binding；six-dimensional `rate_dominance_v1` evidence；canonical public-model exact match；shared serving/Explain immutable price map；hot-path no Store/Provider；OpenAPI/Prism sync and Claude Code handoff | [P13-07D report](reports/p13-07d-config-bound-routing-price-evidence.md)；local Full `43/43`；`phase-p13-routing-complete` @ `0c338ee8eef76e470c55515a24728324684365c5`；[Gate 31875826495](https://github.com/Ricardo121380/cpa-rust-gateway/actions/runs/31875826495) Authorize/Fast/Full/Required 全部成功（`3s`/`5m57s`/`1m16s`/`2s`） | DONE_WITH_BOUNDARY |

| P13-08 | P13-04/P13-06 management and Provider-aware runtime baseline；P13-07 exact Provider-scoped routing/lease revalidation | [ADR-0088](adr/ADR-0088-channel-pin-diagnostic-execution.md)、[BC-MGMT-017](contracts/BC-MGMT-017-channel-pin-diagnostic.md) | protected management-only single-request Channel Pin；exact Provider/channel/route/credential/model and JSON/SSE mode；same serving composition and cursor-free exact lease owner；at most one admitted generic transport send；first failure、no retry、no quota recovery、no cross-Provider fallback；value-free receipt with upstream sent/not-sent attribution and pre-send audit | [P13-08 report](reports/p13-08-channel-pin-diagnostic.md)；local Full 43/43；`phase-p13-channel-pin-complete` @ `7e14a2733c461d04198a6413efda420a03545eea`；[Gate 31928169486](https://github.com/Ricardo121380/cpa-rust-gateway/actions/runs/31928169486) Authorize/Fast/Full/Required success（5s/6m55s/1m9s/2s）；no Provider/staging/production | DONE_WITH_BOUNDARY |
| P13-09A | P12-08 Responses canonical baseline；P13-04 security/ownership baseline；existing external Master Key/SQLite migration boundary | [ADR-0089](adr/ADR-0089-client-owned-encrypted-stored-responses.md)、[BC-RESP-001](contracts/BC-RESP-001-client-owned-stored-response-foundation.md) | migration 0017；exact Client Key + Response ID ownership；AEAD canonical request/response and Provider lineage；30-day TTL、read-time expiry、bounded GC、idempotent/conflict、restart/key-rotation/corruption/row-swap/no-secret regression；no public API or Provider call | [P13-09A report](reports/p13-09a-stored-response-foundation.md)；gateway-store 56 unit + repository/backup/upgrade integration；aggregate Full `43/43`；`phase-p13-responses-complete` @ `d419c4678bd2ff563046849cef800c1985d48688`；[Gate 31922870604](https://github.com/Ricardo121380/cpa-rust-gateway/actions/runs/31922870604) Authorize/Fast/Full/Required 全部成功（`2s`/`6m10s`/`59s`/`3s`） | DONE_WITH_BOUNDARY |
| P13-09B | P13-09A encrypted foundation；existing Responses JSON/SSE Canonical lifecycle；P13-07 serving selection/lease lineage | [ADR-0090](adr/ADR-0090-gateway-owned-stored-responses-public-lifecycle.md)、[BC-RESP-002](contracts/BC-RESP-002-stored-response-public-lifecycle.md) | gateway-owned boolean `store` + upstream `store:false` normalization；request-local exact successful-attempt lineage；durable-before-terminal JSON/SSE；incremental 4096-event/8-MiB capture bounds；Client-Key-owned GET/DELETE；uniform foreign/missing/expired/deleted not-found；no compact/continuity | [P13-09B report](reports/p13-09b-stored-response-public-lifecycle.md)；HTTP 58、router 135、store 56、protocol 25、gateway 106 unit regressions；aggregate Full `43/43`；same exact tag/commit/[Gate 31922870604](https://github.com/Ricardo121380/cpa-rust-gateway/actions/runs/31922870604) 正式成功 | DONE_WITH_BOUNDARY |
| P13-09C | P13-09A/B encrypted stored Responses；P13-07 exact scheduler/lease；Provider capability matrix | [ADR-0091](adr/ADR-0091-exact-stored-response-continuity-and-compaction.md)、[BC-RESP-003](contracts/BC-RESP-003-exact-continuity-and-compaction.md) | Client-Key-owned `previous_response_id` replay；exact Config/Provider/Channel/Route/Candidate/Credential revision one-shot execution；explicit stored/compact capabilities；separate AEAD compact blob and foreign-owner fail closed；no retry/fallback | [P13-09C report](reports/p13-09c-exact-continuity-and-compaction.md)；protocol 29、router 138、store 58、HTTP 61、gateway 106；aggregate Full `43/43`；same exact tag/commit/[Gate 31922870604](https://github.com/Ricardo121380/cpa-rust-gateway/actions/runs/31922870604) 正式成功 | DONE_WITH_BOUNDARY |
| P13-10A | User-required WebSocket；A04/B10；P13-09 stored continuity；existing Responses Canonical/Client Key/runtime lease | [ADR-0092](adr/ADR-0092-public-responses-websocket.md)、[BC-RESP-004](contracts/BC-RESP-004-public-responses-websocket.md) | authenticated `GET /v1/responses` upgrade；strict text `response.create`；same Canonical lifecycle JSON frames；explicit `responses_websocket` capability；one active + one pending；fragment/message/event/byte/deadline bounds；disconnect cancellation；same-session and durable exact continuity；HTTP/SSE unchanged | [P13-10A report](reports/p13-10a-public-responses-websocket.md)；protocol 30、catalog 15、router 138、gateway 106、HTTP 65；real loopback/continuity/fragment/queue/cancel/collision；aggregate Full `43/43`；`phase-p13-websocket-complete` @ `dc48ec40e4fb38961925f203bf3cd0f7434a34a0`；[Gate 31926927914](https://github.com/Ricardo121380/cpa-rust-gateway/actions/runs/31926927914) Authorize/Fast/Full/Required 全部成功（`4s`/`5m51s`/`1m33s`/`3s`） | DONE_WITH_BOUNDARY |
| P13-11A | User clarification that Krill is one generic `base_url + api_key` endpoint instance; P13-04/P13-06 egress and pool boundaries | [ADR-0093](adr/ADR-0093-generic-compatible-endpoint-egress.md)、[BC-SEC-005](contracts/BC-SEC-005-generic-compatible-endpoint-egress.md) | `gateway-upstream::CompatibleEndpointEgressProfile`；exact upstream/endpoint/credential ownership；direct/fixed-proxy/proxy-pool target；explicit failure scope/stickiness；pre-submit retry bound；reuse `EndpointUrl`/`EgressPolicy`; no URL/secret/Provider/network | [P13-11A report](reports/p13-11a-generic-compatible-endpoint-egress.md)；focused 5 tests、strict Clippy/fmt/diff；`phase-p13-egress-complete` @ `a716eaaa`；[Gate 31959162202](https://github.com/Ricardo121380/cpa-rust-gateway/actions/runs/31959162202) Authorize/Fast/Full/Required success（4s/6m25s/1m15s/3s） | DONE_WITH_BOUNDARY |
| P13-11B | P13-11A profile；active Config Version；existing EndpointCredentialPools；shared runtime Health/Quota；safe UpstreamTransportProfile | [ADR-0094](adr/ADR-0094-generic-compatible-endpoint-runtime-composition.md)、[BC-SEC-006](contracts/BC-SEC-006-compatible-endpoint-runtime-composition.md) | bounded Direct/local-DNS SOCKS5 transport registry bound to one Upstream；egress-node capacity/cooldown/lease；exact Credential+egress RAII lease；Health/Quota/expiry/capacity observations；active-only compiler with exact policy/pool revision/schedule checks；no second scheduler/Provider/network | [P13-11B report](reports/p13-11b-compatible-endpoint-runtime-composition.md)；upstream 37、router 149、control 72；same tag/commit/Gate | DONE_WITH_BOUNDARY |
| P13-11C | P13-11B runtime composition；existing serving RouteCredentialScheduler/AttemptOrchestrator/Endpoint adapters/UpstreamClientPool | [ADR-0095](adr/ADR-0095-compatible-serving-transport-handoff.md)、[BC-SEC-007](contracts/BC-SEC-007-compatible-serving-transport-handoff.md) | exact selected-Credential egress-only lease；mode-specific timeout-preserving proxy overlay；source-lifetime RAII；process-local Credential+Egress stickiness；exact pre-response failure scope；no second scheduler/replay/cross-Provider fallback | [P13-11C report](reports/p13-11c-compatible-serving-transport-handoff.md)；gateway-upstream 37、gateway-router 151、gateway-control 72、gateway 106；same tag/commit/Gate | DONE_WITH_BOUNDARY |
| P13-11D | P13-11A/B/C formally gated foundation；Config Version/SecretStore/management revision/audit baseline | [ADR-0096](adr/ADR-0096-config-version-compatible-proxy-pool-management.md)、[BC-MGMT-018](contracts/BC-MGMT-018-compatible-proxy-pool-management.md) | D1: typed pool/node/exact binding-profile persistence + local-DNS SOCKS5 AEAD；D2: protected management/OpenAPI/Prism handoff；D3: active graph exact-AAD opening and existing fixed/pool registry/runtime composition。No Provider/proxy/DNS/server/production | [P13-11D report](reports/p13-11d-compatible-proxy-pool-management.md)；[phase review](reports/evidence/p13-11d-phase-review-20260817.md)；tag `phase-p13-egress-management-complete` @ `1beb230248fb75ced146b87c547eb020ee9cd010`；Gate [31996324578](https://github.com/Ricardo121380/cpa-rust-gateway/actions/runs/31996324578) Authorize/Fast/Full/Required success（2s/7m03s/1m22s/3s）；gateway 109, control 77, router 151, upstream 37；aggregate Full 43/43 | DONE_WITH_BOUNDARY |
| P13-11E E0/E1/E2/E3 | P13-11A/B/C/D generic egress foundation；CR-P13-11 provider/channel isolation clarification；P12 Autoreg separation | [ADR-0097](adr/ADR-0097-provider-specific-egress-health-recovery.md)、[BC-SEC-008](contracts/BC-SEC-008-provider-specific-egress-health-recovery.md)、[CR-P13-11-PROVIDER-SPECIFIC-EGRESS-001](change-requests/CR-P13-11-PROVIDER-SPECIFIC-EGRESS-001.md) | E0 freezes generic compatible、Grok Build、Grok Console、Grok Web、Official、Kiro/Claude/other Provider 的 egress/session/clearance/credential/quota 状态域、failure ownership、bounded recovery 与 no-fallback；E1 implements exact capability/state and bounded ledger；E2 reuses CPAR exact CredentialLease for Build/Console typed Direct adapter transport；E3 binds Web exact lease + named sticky egress + active session + exact clearance, adds atomic generation-owned refresh singleflight, separates unknown/confirmed/challenge 403 and forbids same-attempt replay；Autoreg remains external；无 HTTP/OpenAPI/Prism/frontend/Provider/network change | [P13-11E planning report](reports/p13-11e-provider-specific-egress-planning.md)；[E1 state report](reports/p13-11e-provider-specific-egress-state.md)；[E2 report](reports/p13-11e-native-adapter-seam.md)；[E3 report](reports/p13-11e-web-egress-seam.md)；[aggregate Full](reports/evidence/p13-11e-aggregate-full-20260817.md) `43/43`；[phase review](reports/evidence/p13-11e-phase-review-20260817.md) PASS；E2 `4/4`、E3 Web `11/11`、atomic clearance `13/13`；`phase-p13-provider-egress-complete` @ `ba2261a5414fe73d147a102a266abd3e9a7fbb5b`；[Gate 32044424886](https://github.com/Ricardo121380/cpa-rust-gateway/actions/runs/32044424886) Authorize/Fast/Full/Required 全部成功（3s/6m41s/1m03s/3s）；Build/Console fixed/pool 和 Web production transport 未包含；E4 `DEFERRED_OPTIONAL`、E5 `DEFERRED_UNAUTHORIZED` | DONE_WITH_BOUNDARY |
| P13-11E4 | User-approved successor to E0-E3；P13-11E typed state；P10/P13-04 management admission；P13-11B/D source ownership | [ADR-0098](adr/ADR-0098-provider-specific-egress-management-projection.md)、[BC-MGMT-019](contracts/BC-MGMT-019-provider-specific-egress-runtime-status.md)、[CR-P13-11E4-PROVIDER-EGRESS-STATUS-001](change-requests/CR-P13-11E4-PROVIDER-EGRESS-STATUS-001.md) | Protected GET-only `provider-egress-status`；one-lock atomic egress/session/clearance source-domain snapshot、monotonic runtime revision、Config lineage、fixed observation、retained stable cursor；`channel_id` 是 exact EndpointId，Console/Web-only session、Web-only clearance/named target、refresh owner hidden；Build/Console-only process source，production Web/clearance 可空，synthetic clearance 仅 serializer evidence，generic compatible 独立 owner；source shape 失败 safe `503`；无 overall health/action/recovery/Provider/network | [P13-11E4 report](reports/p13-11e4-provider-egress-management-projection.md)、[aggregate Full](reports/evidence/p13-11e4-aggregate-full-20260818.md)、[phase review](reports/evidence/p13-11e4-phase-review-20260818.md)；gateway-router `170/170`、gateway-control `87/87`、gateway bin `114/114`、E4 HTTP `4/4`、management OpenAPI `12/12`、management runtime `3/3`、provider-grok full suite passed with authorized/live tests intentionally ignored；aggregate Full `43/43`，strict Clippy/fmt/Prism/source/secret/docs checks passed；independent final review无剩余 P0-P3 finding；`phase-p13-provider-egress-status-complete` @ `ce98faa9306d076f5af53b9eef0c818abb1cb9c8`；[Gate 32110872875](https://github.com/Ricardo121380/cpa-rust-gateway/actions/runs/32110872875) Authorize/Fast/Full/Required 全部成功（4s/7m02s/1m00s/3s）；E0-E3 immutable Gate 不变，E5 `DEFERRED_UNAUTHORIZED` | DONE_WITH_BOUNDARY |
| P13-12 | User-approved account-tier identification；P13-06 account pool；Grok Build/Web/Console separation；Autoreg excluded | [CR-P13-ACCOUNT-TIER-001](change-requests/CR-P13-ACCOUNT-TIER-001.md) | closed domain/tier/source/confidence model；migration 0020 native Grok child state；strict Build subscription/JWT fallback；ChatGPT/Claude exact imported metadata projection；generic relay isolation；protected nullable account-pool/OpenAPI projection；safe source failure `503`；root-only exact-batch Build sync | [P13-12 report](reports/p13-12-provider-account-entitlement.md)；workspace tests、strict workspace Clippy、fmt and focused tests passed；production exact-batch Build backfill is authoritative `supergrok` and protected runtime projection is available；Claude Code sync and formal Gate still pending | IN_PROGRESS |
| P13-15 | User-required upstream model-list pass-through for every reverse-proxied channel；P4 exact target catalog；P13-06 Credential pools；P13-07 immutable routing；P13-11 channel/egress isolation | [CR-P13-UPSTREAM-MODEL-CATALOG-001](change-requests/CR-P13-UPSTREAM-MODEL-CATALOG-001.md) | exact upstream IDs；Provider/channel/Endpoint/Credential-scoped discovery；Client-Key authorized union；same-model candidate/lease enforcement；fresh/stale/expired and isolated removal；ambiguous duplicate ID fail-closed；no frontend whitelist or CPAR-invented advertised alias | [P13-15A report](reports/p13-15a-exact-upstream-model-serving.md)：revision `ac23f387` production live pass；[P13-15B/P13-16A report](reports/p13-15b-build-codex-discovery-and-p13-16a-refresh.md)：Build/Codex exact-Credential sources and runtime refresh；[P13-15C/D report](reports/p13-15c-d-durable-catalog-materialization.md) 与 [Oracle receipt](reports/evidence/p13-15c-d-oracle-production-acceptance-20260903.md)：migration 0021、last-success/freshness/removal、safe protected status、exact Credential materialization、atomic publication、ingress-to-lease snapshot pin 及生产 `grok-4.6` 动态目录/Responses canary 已通过 Grok Build 边界；remaining B channels、target Go/Codex evidence、E isolation、Claude Code integration 与 formal Gate pending | PRODUCTION_PASS_FOR_GROK_BUILD_PENDING_REMAINING_CHANNELS_AND_FORMAL_GATE |
| P13-16A | User correction that refreshable OAuth already stored in CPAR must renew automatically；P6/P12 refresh CAS；P13-06 exact pools；P13-11 channel egress | [CR-P13-RUNTIME-OAUTH-REFRESH-001](change-requests/CR-P13-RUNTIME-OAUTH-REFRESH-001.md) | startup catch-up + one-minute bounded owner；Build-only durable worker claim；exact official Codex binding scope；encrypted CAS/audit；atomic runtime material replacement with in-flight lease pinning；failed Codex refresh `1/2/4/.../60` minute bounded backoff；no API-key/cookie pseudo-refresh；Autoreg registration/interactive reauth remains separate | [P13-15B/P13-16A report](reports/p13-15b-build-codex-discovery-and-p13-16a-refresh.md)：gateway `119/119`、strict Clippy/fmt/diff passed；Oracle Build refresh revision `0 -> 1` and real public Responses passed；two legacy production Codex grants require reauth before valid-grant acceptance can complete | LOCAL_PASS_PENDING_PHASE_GATE |

## CPAR 账号流程 A 批次

| Task | 需求来源 | ADR/Contract | 实现或检查 | 验证证据 | 状态 |
|---|---|---|---|---|---|
| CPAR-A / CPAR-01–17 | [规格 #9](https://github.com/Ricardo121380/cpa-rust-gateway/issues/9)；工单 #10–26；用户授权 Codex 完成本次 A 前后端 | [ADR-0099](adr/ADR-0099-account-workflow-evidence-and-retirement.md)；权威 management-v1 OpenAPI | 账号导入/授权/批次 receipt、draft review/CAS、原生 schema 0032 与 identity 原子写入、目录证据与映射恢复、Key default-closed、refresh/disable/stream retirement、删除与恢复 review、精确显式 Pin | [A 本地报告](reports/cpar-batch-a-20260930.md)，controlled gateway HTTP、EgoLite fixture、定向回归与独立只读审查；真实 Provider/生产 NOT_RUN | LOCAL_PASS |

## CPAR 渠道差异 C 批次补充

| Task | 需求来源 | ADR/Contract | 实现或检查 | 验证证据 | 状态 |
|---|---|---|---|---|---|
| CPAR-C / CPAR-30, 35, 38, 39 | [规格 #9](https://github.com/Ricardo121380/cpa-rust-gateway/issues/9)；#39、#44、#47、#48；收口 #57 | [ADR-0100](adr/ADR-0100-exact-protocol-semantics-and-usage-evidence.md)、[ADR-0101](adr/ADR-0101-grok-native-item-metadata-fidelity.md)、[BC-PROVIDER-015](contracts/BC-PROVIDER-015-grok-official-tool-reasoning-capability.md) | Kiro 错误后丢弃待发事件并封闭事件源；Grok 原生身份、reasoning 分层、phase、citations、严格 SSE 关联及显式 Responses 历史回放；六类实际反例修复；公开 runtime factory 回归 | [2026-10-01 C 收敛报告](reports/cpar-batch-c-convergence-20261001.md)；源码 `2e43ea4b`：专项 12/12、公开工厂 7/7、Full 44/44；[两轴评审](reports/assets/cpar-batch-c-convergence-20261001/review.md)；[新构建条件](reports/assets/cpar-batch-c-convergence-20261001/real-channel-preconditions.md)与[逐组合台账](reports/assets/cpar-batch-c-convergence-20261001/combination-ledger.json)归集 #57 | LOCAL_PASS_FOR_SLICE；C_BLOCKED；Kiro 输出硬上限、Web 多轮以及其余真实/声明扩展组合保持未完成；本轮真实 Provider 调用 0 |

## Release-readiness 本地修复追踪

| Task | 需求来源 | ADR/Contract | 实现或检查 | 验证证据 | 状态 |
|---|---|---|---|---|---|
| B-04 / P2（不是 CPAR-04） | [发布前审查 B-04](reports/assets/cpar-release-readiness-20261005/review-results.md)；[用量 #32](https://github.com/Ricardo121380/cpa-rust-gateway/issues/32)；父规格 #9、证据归集 #57 | [ADR-0100](adr/ADR-0100-exact-protocol-semantics-and-usage-evidence.md)、[ADR-0103](adr/ADR-0103-failed-bootstrap-usage-attribution.md)；BC-OBS-001/002、BC-MGMT-010/012 | Chat/Responses bootstrap 已校验 Usage → exact failed Attempt → async writer → 独立 Usage source/账本；Messages handoff 保护；`bootstrap_failure_preserves_chat_usage`、`bootstrap_failure_preserves_responses_usage`、`failed_attempt_usage_stays_separate_from_a_usable_fallback` | [本轮报告](reports/cpar-b04-bootstrap-usage-20261008.md)与[Task card](reports/assets/cpar-b04-20261008/task-card.md)；固定 base `08812db2`，最终源码 `062f8281`；Standards/Spec PASS，隔离 Full 45/45，Rust 1487/0/12 | RESOLVED_LOCAL；仅本地 B-04；不关闭 #32/Batch B/#57，不授予发布 |

## 后续 Phase 映射

CPAR C 执行证据与 ARM64 候选：#9、#39–#50、#57 对应
[ADR-0102](adr/ADR-0102-attempt-execution-identity-and-capability-evidence.md) 与
[BC-OBS-005](contracts/BC-OBS-005-attempt-execution-identity.md)。实际 lease、snapshot、egress
证据及受保护有效能力声明接入既有正式验收工具；原事件/账本保留、旧数据不倒填。
最终回归/门槛、候选源码、发布与 #57 剩余工作记录在本轮交付报告；本条不关闭 C 或父规格。

| 矩阵模块 | 主要 Phase |
|---|---|
| A 接口与服务器 | P1、P3、P5、P12 |
| B 协议与流 | P1、P5、P6-P9 |
| C Provider | P3、P5-P9 |
| D 模型与路由 | P2-P4 |
| E 凭据与错误 | P2-P9 |
| F Thinking 与缓存 | P5-P9 |
| G 可观测性 | P3、P4、P10、P11 |
| H Management | P2、P4、P10、P13 |
| I 插件 | Release 1 Drop/Deferred |
| J 配置与部署 | P0、P2、P10-P12 |
| K 性能 | P1、P3、P11 |
| L 上游聚合 | P2-P5；Provider-aware 管理扩展进入 P13 |

具体 Task 开始时在本文件新增或更新一行；若无法映射到权威来源，必须先创建 Change Request。

CPAR-38 / #47 的 Chat 输出上限修复对应 [ADR-0104](adr/ADR-0104-chat-output-limit-projection.md)、
[BC-PROTOCOL-008](contracts/BC-PROTOCOL-008-openai-chat-completions-codec.md) 与
[BC-ROUTER-004](contracts/BC-ROUTER-004-protocol-transform-admission.md)。公共入口合成预演、原生装配、
候选及真实 Provider 分层记录；本条不关闭 #47、#57 或父规格 #9。

CPAR-38 / #47 的 Chat JSON 502 诊断与失败观测修复对应
[ADR-0105](adr/ADR-0105-projection-failure-observation.md) 及其中列出的 HTTP、Provider、
Router 和日志契约。真实新 epoch、历史组合、完整矩阵、候选与发布资格独立记录；
本条不关闭 #47、#57 或父规格 #9。

CPAR-38 / #47 的三协议字段映射决策准备对应
[ADR-0106](adr/ADR-0106-native-fidelity-profile.md)（用户已确认方向；实现契约草稿）与
[字段验收矩阵](reports/cpar-field-mapping-acceptance-20261017.md)。完整Usage证据、原生metadata、
summary/body及模型关系未实施；标准与协商消费者资格分列，#47/#57/#9仍未关闭。

CPAR-38 / #47 的标准客户端优先与元数据分离决定对应
[ADR-0107](adr/ADR-0107-standard-response-metadata-separation.md)及
[10 月 18 日工程迭代路线](reports/engineering-roadmap-20261018.md)。用户于 2026-10-18 选择经审查元数据完整加密留存、
标准响应可独立成功；未知语义与冲突仍拒绝。该方向限定修订 ADR-0100/0106，
字段准入、详细 BC、实现与客户端验收尚未完成；未改变原 FAIL、真实预算或 #47/#57/#9 状态。

首版三个客户端均使用 Grok Build；Claude Code 的标准 Messages 摘要交付取舍对应
[ADR-0108](adr/ADR-0108-build-summary-standard-messages.md)。用户于 2026-10-18 单独接受
客户端不展示 summary，要求完整加密留存且工具续轮不受影响；Responses 原生保留与 native-v1
完整交付仍分别验收。本条记录交付边界，不代表实现、客户端或真实渠道已通过。

#59 的 Grok Build 失败完整诊断闭环对应 [ADR-0109](adr/ADR-0109-encrypted-failed-build-usage-evidence.md)、[BC-OBS-006](contracts/BC-OBS-006-native-usage-evidence.md) 与 [本轮报告](reports/cpar-59-encrypted-usage-20261018.md)。公共 Responses JSON/SSE、加密证据与已知用量/账本分别核对；不授予额外字段、客户端或真实渠道成功资格，不推进 #60 或关闭 #58/#9/#47/#57。

#60 的三段模型身份核对对应 [ADR-0110](adr/ADR-0110-build-model-identity.md)、[BC-PROVIDER-024](contracts/BC-PROVIDER-024-build-model-identity.md) 与 [本轮报告](reports/cpar-60-model-identity-20261018.md)。公共 Responses JSON/SSE 经生产装配验证字面/合成冻结别名、范围拒绝、阶段一致性及独立零/一次接收；真实样本别名继续 UNKNOWN，不放开额外 Usage、不改变 reasoning 或推进 #61、#58/#9/#47/#57。

#61 的标准 Responses 准备对应 [ADR-0111](adr/ADR-0111-build-response-rejection-integrity.md)、[字段资格记录](reports/cpar-61-field-qualification-20261018.md) 与 [本轮报告](reports/cpar-61-responses-20261018.md)。仅修复独立公共拒绝/失败 Usage 缺口及验证既有标准工具/summary；实际字段 JSON/SSE 共同资格与成功留存仍 BLOCKED，#61 保持 OPEN，不推进其他工单。

#61 的取消与故障续作对应 [ADR-0112](adr/ADR-0112-cancelled-stream-source-release.md)、[cost 渠道契约草案](reports/cpar-61-cost-contract-draft-20261018.md) 与 [续作报告](reports/cpar-61-continuation-20261018.md)。用户保留 NOT_ADMITTED；仅完成不依赖该资格的 production Build 取消/断连/超时及已拒绝 Usage 的故障证据，不推进 #62/#63 或宣称整票完成。

#62 的 Codex 请求兼容增量对应 [ADR-0113](adr/ADR-0113-responses-summary-without-effort.md)、[BC-PROTOCOL-009](contracts/BC-PROTOCOL-009-codex-responses-controls.md) 与 [本轮报告](reports/cpar-62-codex-responses-compat-20261019.md)。summary-only 保留 effort 缺失；namespace、client_metadata 和 web_search 固定 Build 资格仍 BLOCKED，实际 Codex 成功门槛单列，#61 的正式依赖和 NOT_ADMITTED 保持。

#63 的标准 Messages 受控摘要交付对应 [ADR-0114](adr/ADR-0114-confirmed-build-messages-summary.md)、[BC-OBS-007](contracts/BC-OBS-007-messages-summary-evidence.md) 与[支持范围](support/grok-build-messages.md)。仅限定 Build/CanonicalBridge/Messages；完整 summary 加密确认与标准工具历史分开核对，不改变 #61 依赖或 cost NOT_ADMITTED。实际 Claude Code 留在 #64，真实 Provider、发布和部署分别验收。

## #62 C1-C3 native namespace/function slice

[ADR-0115](adr/ADR-0115-native-namespaced-function-identity.md) links
[BC-PROTOCOL-009](contracts/BC-PROTOCOL-009-codex-responses-controls.md), BC-CORE-002/003,
BC-ROUTER-004 and BC-PROVIDER-003 to the ordered native tool-set view, Build field qualification
barrier and public controlled namespace tests. This local software slice does not complete #62,
activate fixed Build namespaces, admit C4/C5/C6/#61 or change GitHub dependencies.

## #62 C4 local Request metadata diagnostics

[ADR-0116](adr/ADR-0116-local-codex-request-metadata-diagnostics.md) and [BC-PROTOCOL-010](contracts/BC-PROTOCOL-010-local-codex-client-metadata.md) record the new D1-A Codex-only final-receiver decision. RequestMetadataEvidence is independent of Usage/summary, with schema37 confirmation, exact-owner local reader and expiry receipts. This does not grant namespace activation, C5/C6, Claude metadata/D2, #61, original-client compatibility or #62 completion.

## #62 C5 native hosted web search

[ADR-0117](adr/ADR-0117-native-hosted-web-search.md) and [BC-PROTOCOL-011](contracts/BC-PROTOCOL-011-native-hosted-web-search.md) define the local declaration, native JSON/SSE actions/phases, citations and explicit history slice. Fixed Build activation, original Codex, #61 and the three-client milestone remain independently blocked. No payload-v1 rewrite or production capability grant.

## #62 C6 native non-assistant input message IDs

[ADR-0118](adr/ADR-0118-native-input-message-id.md) and [BC-PROTOCOL-012](contracts/BC-PROTOCOL-012-native-input-message-id.md) bind the closed input-ID contract to controlled native forwarding, JSON/SSE tool history, explicit and owned stored continuation, cross-kind uniqueness and independent field qualification. Existing owner/lineage rules remain; fixed Build activation, actual Codex, #61 and whole #62 are separate. No schema or payload-v1 change.

C6 delivery and final runtime evidence: [2026-10-21 report](reports/cpar-62-c6-input-message-id-20261021.md).

## #62 C2 remainder — bounded controlled ParallelTools (2026-10-21)

| Contract / ADR | Implementation and validation |
| --- | --- |
| [BC-PROTOCOL-013](contracts/BC-PROTOCOL-013-controlled-parallel-functions.md), [ADR-0119](adr/ADR-0119-controlled-parallel-function-batches.md) | Independent private Build qualification plus actual RouteCompiler/factory; existing item/call maps and completion queue guard semantic/public done through whole terminal and applicable Usage; Responses forced named exactly-one. Public `parallel` matrix covers same-response flat/cross-namespace calls, interleaved byte-fragmented SSE, explicit/owned stored multi-result continuation, identities, counts, admission/failure/Usage/cancellation and no retry/root. Production Build, actual Codex and #61 remain independent. |

C2 remaining delivery and immutable runtime evidence: [2026-10-21 ParallelTools report](reports/cpar-62-c2-parallel-tools-20261021.md). Code candidate `a786cc72c4b7880ae8ed35de6a9c0ae788f38a82`: Full 45/45, public 12/12; actual Codex strict gate FAIL, Pi serial controlled PASS_BOUNDED. Fixed Build activation and #61 remain blocked.

## #62 original Codex combined acceptance — authorized history addendum (2026-10-22)

[ADR-0120](adr/ADR-0120-bounded-codex-history-and-external-diagnostics.md) and [BC-PROTOCOL-014](contracts/BC-PROTOCOL-014-bounded-codex-history.md) define the independently qualified unidentified summary history and native result item IDs. [BC-PROTOCOL-010](contracts/BC-PROTOCOL-010-local-codex-client-metadata.md) adds only the external/external-sandbox diagnostic pair. Actual tools, disk resume, failure, same-process interrupt, Pi and immutable Full remain explicit acceptance gates; fixed Build and #61 qualification are independent.

## #64 local Messages M3/M4 (2026-10-22)

[ADR-0121](adr/ADR-0121-local-messages-request-controls.md) and [BC-PROTOCOL-015](contracts/BC-PROTOCOL-015-local-messages-request-controls.md) define the complete keep-all identity and independent Claude local metadata recipient duties. Production candidate qualification, pre-send confirmed Request/v2 evidence, standard JSON/SSE, explicit tools/history, authorized readback and schema38 recovery are required. Existing [BC-OBS-007](contracts/BC-OBS-007-messages-summary-evidence.md) summary and [BC-PROTOCOL-010](contracts/BC-PROTOCOL-010-local-codex-client-metadata.md) C4 remain independent. Original Claude, M1/M2/M5, #61, fixed Build/real Provider, #66/#67 and release gates are unchanged.

## 2026-10-22 #64 independent D2 candidate

[ADR-0122](adr/ADR-0122-isolated-claude-restricted-candidate.md) and [BC-PROTOCOL-016](contracts/BC-PROTOCOL-016-claude-restricted-candidate.md) define isolated current-client configuration, exact pre-send effort rejection, client-owned negotiation and strict real tools/failure/live-cancel evidence. Original #58/#64 and fixed-service/Provider/cost gates remain separate.

## 2026-10-23 #64/#66 Claude D2 first-release product selection

[ADR-0123](adr/ADR-0123-first-release-claude-d2-restricted-support.md) adopts only the evidenced
Claude 2.1.302 four-variable D2 configuration. [BC-PROTOCOL-016](contracts/BC-PROTOCOL-016-claude-restricted-candidate.md),
[local usage](support/grok-build-messages.md) and [candidate inventory](support/first-release-candidates.md)
separate product selection from controlled-client, binary/OCI, fixed-service and real Provider
qualification. Original M1/M2/M5 obligations, #61 NOT_ADMITTED and native issue dependencies remain.
The [#58/#64/#66 revision drafts](reports/cpar-64-66-d2-issue-drafts-20261023.md) are local only;
no READY, #66 completion, GitHub write or new runtime acceptance is claimed.

## 2026-10-23 CPA request compatibility

[ADR-0125](adr/ADR-0125-cpa-request-compatibility.md) supersedes universal request exactness for
CanonicalBridge and native vendor options. Current regressions live in
[router compatibility](../crates/gateway-router/tests/cpa_request_compatibility.rs),
[Messages controls](../apps/gateway/src/runtime/batch_c/grok/standard_responses/lifecycle/messages/claude/controls.rs),
[tool rounds](../apps/gateway/src/runtime/batch_c/grok/standard_responses/lifecycle/messages/tool_rounds.rs),
and [native receiver](../apps/gateway/src/runtime/batch_c/http/cpa_compatibility.rs).
M1/M2/M5 request mapping is implemented locally; historical D2 receipts are unchanged and actual
stock-client/fixed-service support is not inferred. The prior frontend retirement is preserved.

## 2026-10-24 CPA v8 Messages effort alignment

[ADR-0126](adr/ADR-0126-cpa-v8-messages-effort.md) and the
[BC-PROTOCOL-015 amendment](contracts/BC-PROTOCOL-015-local-messages-request-controls.md)
bind effort-only and enabled-without-budget extraction to CPA v8.0.40 `d946c4fb`.
The existing compatibility projector implements budget/disabled precedence; router and
public JSON/SSE receiver tests cover both OpenAI targets and unchanged native values.
[Implementation evidence](reports/cpa-v8-messages-effort-20261024.md) distinguishes local
verification from actual-client, fixed-service, real Provider and release qualification.

## 2026-10-24 CPA-compatible counting decision

[ADR-0127](adr/ADR-0127-cpa-compatible-token-counting.md) records the user's explicit choice
to permit documented local estimates alongside applicable upstream counting. It is a limited
successor to ADR-0035, not an implementation receipt. BC-PROTOCOL-003's exact capability stays
exact until the future count implementation amends the surrounding flow. Production still uses
the unsupported executor; no runtime acceptance or actual Usage/ledger result is claimed here.

## Issue 72 — unified Usage query and export

[#72](https://github.com/Ricardo121380/cpa-rust-gateway/issues/72) / #58 T19–T20 → [ADR-0128](adr/ADR-0128-frozen-usage-query-export.md) → [BC-MGMT-020](contracts/BC-MGMT-020-frozen-usage-query-export.md) → `usage_snapshot_http_freezes_totals_details_and_exports` and the controlled process HTTP harness. Local evidence and limits: [implementation report](reports/issue-72-usage-query-export-20261025.md).

## 2026-10-25 Messages count implementation (#68)

[ADR-0127](adr/ADR-0127-cpa-compatible-token-counting.md) is implemented through production
HTTP, Router admission and the runtime counting executor. The amended
[BC-PROTOCOL-003](contracts/BC-PROTOCOL-003-exact-token-count-capability.md) preserves exact
capabilities and adds explicit provider-reported / estimated provenance without inference Usage
or billing. [Support scope](support/messages-count-tokens.md) and
[local implementation evidence](reports/issue-68-count-tokens-20261025.md) retain the distinction
from actual-client, fixed-service, real Provider and release qualification.

## #74 quota observation history (2026-10-25)

OPT-07 / T22 → [ADR-0129](adr/ADR-0129-account-quota-history.md) → [BC-MGMT-018](contracts/BC-MGMT-018-account-quota-history.md). Independent quota samples; no Usage/ledger semantic change or new polling.

## 2026-10-25 integrated baseline

#68 / #72 / #74 and their security successors → source `6a7ae73e79b57576ee37b3ace1d70d60f1909a9b`
→ [integration acceptance](reports/parallel-integration-20261025.md): Full44/44; count HTTP4/4;
Usage process517/517; quota process20/20; schema38→39 preserves original Usage/ledger/price cells.
`quota_history_cancelled_waiter_keeps_blocking_capacity` preserves bounded blocking work after cancellation.
Historical branch evidence keeps its original identities; final documentation successor is recorded separately.

## 2026-10-25 #69 CPA controls and model names

#69 / OPT-02 → [ADR-0130](adr/ADR-0130-cpa-request-controls-model-names.md) →
[BC-PROTOCOL-017](contracts/BC-PROTOCOL-017-cpa-controls-model-names.md) → public JSON/SSE
`cpa_69_model_controls_reach_independent_receiver`, `cpa_69_prefixed_suffix_names_keep_permissions_and_native_wire`,
`cpa_69_named_controls_keep_two_tool_cycles_and_followup`, count
`cpa_69_count_names_reuse_authorized_resolution_without_inference`, management prefix validation
and `cpa_69_prefix_graph_publish_rollback_and_pinned_names`.
[Implementation and actual gates](reports/issue-69-controls-model-names-20261025.md) remain local evidence;
#62/#64 clients, fixed service, real Provider, CI and release qualification remain separate.

#69最终本地受测源码 `46c2807eacb4390ad7500bba5613414ddc07a365`：Full44/44，Rust1719通过/0失败/21忽略。
三轮独立静态审查及已修复问题、RED/FAIL历史、binary/lock/输入hash见上述实施记录；不改变远端票或实际服务资格。

## #73 reviewed price source (2026-10-25)

OPT-06 → [ADR-0131](adr/ADR-0131-reviewed-price-source-versioning.md) → [BC-MGMT-021](contracts/BC-MGMT-021-reviewed-price-source-versioning.md). Uses schema40 review evidence, existing immutable catalogs/ledger and #72 frozen results. Local validation and source identity are recorded in the [implementation report](reports/issue-73-price-preview-20261025.md).

## #75 bounded historical backup capacity (2026-10-25)

OPT-08 / #75 → [ADR-0132](adr/ADR-0132-bounded-disk-backed-backup.md) →
[BC-MGMT-007](contracts/BC-MGMT-007-encrypted-control-plane-backup.md) →
`gateway_store::backup::{create_encrypted_backup_file,preflight_encrypted_backup_reader,restore_encrypted_backup_reader_to_empty_target}`
and protected existing restore handlers. Fixed scale and pre-change boundaries are in
[the experiment plan](reports/issue-75-capacity-plan-20261025.md). No migration; schema39,
#72 query/export limits and #74 quota history ownership remain unchanged. Final process,
Full and review evidence are recorded separately from implementation and historical #65.

#75 final local acceptance → [capacity report](reports/issue-75-history-backup-capacity-20261025.md):
qualified baseline53/53, stock process86/86, Full44/44; 1699 passed / 0 failed / 22 ignored.
Explicit disk-capacity suite7/7; original recording4/4; 58 original table projections preserved
plus the exact concurrently committed prefix. This is a documentation successor to tested
`656c99b2`, not a claim about production, real Provider/client, or a full128MiB qualification.

## 2026-10-25 wave2 integration

#69/#73/#75 → [joint integration](reports/wave2-integration-20261025.md) → ADR0130/0131/0132,
BC-PROTOCOL017 / BC-MGMT021 / BC-MGMT007. Actual code6165a9f1, Full44/44, Rust1726/0/23;
`cpar-wave2-integration.py` stock-process schema39→40, nonempty reviewed catalog, exact public-model
pricing, encrypted model_thinking and supported recovered continuation:198/198.
Explicit backup suite7/7 includes ignored capacity; #72 process517/517; #74 schema40 process21/21.
Historical RED/FAIL and schema39 evidence remain source-bound; remote/client/Provider/release boundaries remain.

## #70 production strategies and ordinary Build affinity (2026-10-25)

OPT-03 → [ADR-0133](adr/ADR-0133-production-routing-build-affinity.md) → [BC-ROUTE-010](contracts/BC-ROUTE-010-production-strategies-build-affinity.md). Local implementation and qualification evidence are tracked separately; no remote closure or Provider qualification is inferred.
## #71 / OPT-04 — versioned request rules and custom upstream headers

[ADR-0134](adr/ADR-0134-versioned-request-rules-upstream-headers.md) →
[BC-MGMT-022](contracts/BC-MGMT-022-request-rules-upstream-headers.md) →
[public scope and examples](support/request-rules-upstream-headers.md).
Endpoint configuration owns scope/revision; ordinary three-protocol runtime owns final-body
validation; existing Secret Store owns header values. No #70 selection policy or frontend.

Local delivery: [implementation receipt](reports/issue-71-request-rules-upstream-headers-20261025.md),
tested2dc8c87c / Full44/44 / Rust1733 passed,0 failed,23 ignored / explicit backup7/7.
61 inference receives +1 native count are controlled local HTTP evidence; real clients/providers and
shared #70 migration integration remain separate. Original FAIL/INTERRUPTED and partial scout evidence retained.

## #70/#71 shared schema42 integration

[ADR-0135](adr/ADR-0135-integrated-schema-identity-and-atomic-downgrade.md) → [BC-STORE-001](contracts/BC-STORE-001-versioned-control-plane-schema.md) → `integrated_schema` regressions and the schema42 mode of `scripts/acceptance/cpar-wave2-integration.py`. Historical standalone41 evidence remains source-bound.

Current joint receipt: [wave3 integration](reports/wave3-integration-20261025.md), tested e06ac169 / schema42 / Full44 / Rust1751/0/23 / default-process225 / Usage517 / quota21 / explicit backup7. All75 optimization AC mappings retain their original reports and measured sources.

## 2026-10-29 client acceptance branch convergence and #65 recovery delta

[Common baseline](reports/client-baseline-convergence-20261029.md) binds merge b93d1610 to
both acceptance branches without changing production runtime, schema or dependencies.
Codex EOF remains PARTIAL/NOT_FIXED; three narrow passes do not replace the latest complete-run FAIL.
Claude D2 current-contract acceptance and M4 schema37→42 recovery remain bound to 6af46192.
The merged tree ran driver tests17+6 and format/docs checks, not new actual-client or restore runs.

[#65 original six-AC mapping](reports/cpar-65-recovery-delta-20261029.md) separates historical
schema35→36 evidence, wave3 schema39→42 three-namespace recovery and C4/M4 schema37→42 evidence.
Successful Responses extra metadata remains NOT_ADMITTED under #61. Existing counts are not added
into one qualification; a combined C4/M4/all-namespace run is not a newly imposed acceptance criterion.
GitHub state remains OPEN with existing blockers; this local convergence does not claim remote sync,
Full, binary/OCI, real Provider, release or deployment qualification.

## 2026-11-02 #61/#63 failed JSON observation

[ADR-0136](adr/ADR-0136-failed-build-json-usage.md) and [BC-OBS-006](contracts/BC-OBS-006-native-usage-evidence.md)
extend received failure Usage observation to the stock Build JSON path without admitting successful extra metadata.
[The implementation/AC report](reports/cpar-61-63-production-20261102.md) binds Full source e8439251 and
stock-process source99d07cda: Rust1754/0/23, process402/402; Full and independent audit FAIL on the unchanged zstd chain.
[The minimum target](support/grok-build-minimum-release.md) preserves actual required client shapes and D2 configuration.
#61 AC7 and #63 fixed-service visible-history continuation remain blocked; #62 ownership and progress are unchanged.
No real Provider, release/OCI, deployment, push/PR or GitHub write is inferred.

- EXP-03 / EXP-08: [ADR-0139](adr/ADR-0139-gemini-native-and-binding-lifecycle.md), [implementation and qualification](reports/bindings-gemini-20261105.md).

- EXP-09 authorization/native slice: [ADR-0140](adr/ADR-0140-antigravity-google-oauth-and-native-envelope.md), [implementation and qualification](reports/antigravity-20261105.md). Quota and general scheduler affinity remain pending.
