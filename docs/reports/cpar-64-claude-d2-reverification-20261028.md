# #64 当前共同候选 Claude D2 本地受控复验

日期：2026-10-28（Asia/Shanghai）。本切片结果：**D2 PASS_LOCAL_CONTROLLED；M4 schema37→42 PASS_BOUNDED**。
整票仍 **OPEN / PARTIAL / BLOCKED**；本轮没有真实 Provider、真实凭据、固定服务验收、push、GitHub 修改、release 或部署。

## 范围、起点与修改

工作树 `/Volumes/Asgard/Agentprojects/CPA-Rust/worktrees/cpar-64-claude-d2-recheck-20261028`，
分支 `feature/64-claude-d2-recheck-20261028`。开始时 root/branch/HEAD 均与任务书一致，dirty 为空。
起点 `8b1b6d3397ec718f9c1066f4f4e76f1e2b186640`，没有 reset、clean、stash、重建工作树或整体暂存。
受测实现提交 **`6af461929f28849adf3c83c96847f8d6a17d7e79`**，tree
`096a812baeb6eed7bed7b53b93d27f04f3e8c896`。后续报告和脱敏回执与受测代码分别登记。

只修改两个 Claude driver、专属 D2 oracle，并新增 `test_cpar64_recheck.py`。
生产 runtime、Provider、协议转换、迁移、共享 capture/accounting、公共 #65 driver、Cargo.lock 和全局状态文档均未修改。
roadmap/traceability 留给协调会话统一汇总；本轮不合并另一路。

- `cpar64-claude.py --d2` 默认当前契约；`--d2-oracle historical` 保留原 effort400 oracle。
  执行前校验固定二进制 SHA256，隔离内再核对运行时版本，漂移即停止。
- 当前 oracle 按实际捕获逐 Request 关联 durable Attempt、独立 receive、Usage/ledger、完整 summary 和原始 M4。
  固定对话的五个上游响应仍是 Read→结果、Bash→结果、后续回答，额外发送仍失败。
  当前模式不再增加虚构 negotiation Request；所有实际入站 `output_config.effort=high` 均验证转换为上游 `reasoning.effort=high`。
- M4 增加显式 `--schema-mode current37-42`；默认 `historical37-38` 保持原历史模式。
  迁移比较保留全部旧列、行和密文，只接纳 `model_routes.selection_policy=legacy`、
  `upstream_endpoints.request_policy_json={}` 两项规定新增列/默认值。完整 schema42 快照继续用于重启/恢复比较。
  不修改 schema/version 或删除字段来强行通过比较。
- 当前 M4 Request-only 负例把合成 thinking.type 设为 invalid，保留 effort/cache 等原字段。
  历史模式仍使用原 adaptive/effort/cache 拒绝样例。此处是独立合成请求，不修改实际 Claude 请求。
  当前模式另核对每次监听器属于启动的 PID，并在重启、轮换、恢复阶段执行 exact Attempt 和外属/错误 Attempt 读回。

## 保留的 RED 与原因

[原始失败和模式回归](assets/cpar-64-claude-d2-reverification-20261028/preserved-red.json)保持失败身份：

| 运行 | 实际结果 | 解释 |
|---|---|---|
| `d2-baseline-red-01` | 旧 oracle 在 `5 != 6` 失败；实际 Claude 三个结果 success、exit0 | 实际五个入站全200、五次接收；旧 oracle 强制首个 effort400 和额外 Request，与 ADR-0125/0126 当前契约冲突 |
| 基线 effort controls | JSON/SSE effort-only 200、独立接收1 | 与同一基线旧 oracle 的冲突得到受控回归佐证 |
| `m4-baseline-red-01` | 真实新进程使用 schema42，旧脚本要求38而失败 | 实际 schema37 合成历史由旧二进制创建，再由当前生产 bootstrap 升级 |
| `m4-controls-red-01` | 旧拒绝断言失败，独立接收1 | 当前契约已接受合法 adaptive/effort/cache；不再把该组合当零发送负例 |
| `d2-historical-red-02` | 新 driver 的显式 historical 模式仍失败 | 证明旧断言保留；不把历史400或计数改写成当前PASS |

首轮新增 Python 测试有一项把 macOS `/var` 与 canonical `/private/var` 路径当成不同 HOME，
修正测试的 canonical 路径比较后6/6通过；没有改动产品隔离策略或扩大超时。

## 客户端、隔离与构建身份

固定入口 `/Users/huangrui/.local/bin/claude` → `/Users/huangrui/.local/share/claude/versions/2.1.302`，
运行时 `2.1.302 (Claude Code)`，Mach-O arm64，SHA256
`5262ce9de86243fed0d21edc39b271555d56780d0112e2b194439fe1c6662d37`。
原安装的链接、权限、内容与运行副本前后均未变。
[身份与隔离回执](assets/cpar-64-claude-d2-reverification-20261028/client-identity.json)。

四项变量在每个实际场景完整同时生效：

```text
DISABLE_PROMPT_CACHING=1
CLAUDE_CODE_DISABLE_THINKING=1
CLAUDE_CODE_MAX_RETRIES=0
CLAUDE_CODE_DISABLE_NONSTREAMING_FALLBACK=1
```

客户端使用 runner 创建的独立 HOME/config/cache/tmp/work、`--bare --print --no-session-persistence`、stream-json、
公开 Messages listener 和字面 grok-4.5。OS fence 在身份阶段禁网、任务阶段只放行拥有的 listener；
IPv4/IPv6 文档地址、无关 loopback、任务外合成凭据读写及 shell 子进程负例被拒绝，独立拒绝接收数0。
实际原始请求/响应、CLI 输出、synthetic metadata 和私有 DB 留在本 lane，未加入公共 assets。

使用本树 `output/client-recheck/preparation.json` 的 CARGO_HOME、CARGO_TARGET_DIR、TMPDIR、jobs2/test-threads2；
依赖按固定 Rust1.97.1 与 `--locked` 获取，先完成目标预构建。driver 原600秒构建和240秒验收上限均未修改。
每次输出位于 `/private/tmp/cpar64-recheck-20261028-_tsnuvmi/tmp/runs/` 下新的目录。
没有修改当前 agent 的 HOME/CODEX_HOME，也没有全局安装、升级或替换客户端。

[完整源码/构建绑定](assets/cpar-64-claude-d2-reverification-20261028/source-binding.json)登记 Rust、manifest、lock、driver、
公共恢复/shim 输入、Cargo JSON 的 executable/features/profile、日志哈希与以下二进制：

| 产物 | SHA256 |
|---|---|
| 当前 D2 测试 executable | `1d0a491c94354e0b4f595b2ed18aacc2ec9cd32032f5a7f18f3e7b9ff0e1cc56` |
| 当前 stock gateway | `30e3063791f41a4356024419bb66621593d4fb0dc2f7b88fa4335288cc9a82b5` |
| 当前 operator support | `598b82d60b52f2d718a64a4888714b17e4313ab5b227eee857d96ba7a1dedb11` |
| 历史 schema37 gateway | `6f98a54ab06cf70bb8ee64de7f3cbb9065416ce62b92e021b94d1f8e39d965d8` |

历史37来自 `worktrees/validation/cpar64-metadata-schema37-4099`，源码
`4099d260fd40fa63ad328844c06fa677705b488b`，tree `e5bdd35cbcec0ccdd835d7629c6ccd3daf36ff5e`；
旧二进制/manifest/lock 与原冻结记录匹配。support 由本树当前源码构建，未借用旧 schema38 的 support。
stock gateway 和 operator helper 分开记录；本轮没有重新构建或资格化 release/OCI。

## 实际 D2 结果

[逐请求关联与场景回执](assets/cpar-64-claude-d2-reverification-20261028/d2-results.json)：

| 场景 | Request / Attempt / 独立receive | Usage / ledger | 客户端与终态 |
|---|---|---|---|
| 正常 | 5 / 5 / 5 | 5 / 5 | 真正执行 Read、Bash；41→42；三个结果均success且is_error=false；后续回答确认关系 |
| 失败 | 1 / 1 / 1 | 1 / 1 | 一个流内error、Failed，无重试/fallback、无成功终态或工具完成 |
| 同PID取消 | 1 / 1 / 1 | 0 / 0 | public delta→lease1→native interrupt ack→peer close→lease0→durable Cancelled；相同PID存活至释放后 |

合计7个实际Request、7个Attempt、7次完整独立接收；6个已知Usage及其唯一账本项。
每个已知Usage均为20 input /7 output，取消未收到的Usage保持未知，费用UNKNOWN、cost_in_usd_ticks NOT_ADMITTED。
每个实际入站都保留 effort=high；没有预400、后台请求或额外发送。公开SSE增量、身份、完整可见历史、
tool call/result 关联和每个实际Build execution identity均通过关联检查。

五个成功Attempt分别完整加密留存两项summary，按exact owner/Request/Attempt授权读回并与独立receiver原item、output_index相等；
summary不进入公开Messages或Claude历史，未伪造thinking/signature。七个Request的M4原始JSON均逐字读回，
实际Attempt关联、外属/错误Attempt拒绝、日志/上游隐私边界保持。
三个实际场景均未触发count_tokens，结果 **NOT_CALLED**；本轮没有验证客户端处理provider-reported/estimated/unsupported计数结果。
实际D2也未发送context_management；独立M3恢复场景不冒充客户端调用。

## M4 schema42 进程恢复

[M4完整脱敏检查回执](assets/cpar-64-claude-d2-reverification-20261028/m4-results.json)：**524/524检查通过，107次私有读回**。
8个实际serve进程：历史37种子、当前42采用、42重启、key2轮换、过期重启、备份源、restore-host、恢复后新serving进程。
每个均验证两个监听器归属、认证、预期schema、正常退出0及PID回收。新恢复服务PID为60091，schema42。

历史37种子包含非空管理配置、C4 v1、已过期回执、Request/Attempt/Usage/账本；当前42继续保留旧密文并新增M4 v2。
验证JSON/SSE M3 keep-all、有效M4、一项400 Request-only M4、raw JSON/source/owner/actual Attempt、外属和错误Attempt、
同/异内容replay、key轮换、缺旧key/错误key、过期GC及不可复活回执。新进程采用恢复状态后再次执行授权读回与replay。
恢复不替换活动库；原source、restore-target和独立新serving-state均保留。

独立TLS receiver完整接收7次；TCP accepts为8，其中一次为OS允许端口探测，未形成HTTP推理请求。
保留生产Build encoder、TLS主机名/SNI验证与受控DNS/socket映射；不由此声明公网DNS、真实Provider TLS/认证或固定服务资格。
所有库、凭据、CA与keys均为本轮私有合成材料。未接触真实库、旧keys或旧#71 standalone schema41，未引用共享#65旧PASS充当本轮结果。

## 验证与复现

[验证回执](assets/cpar-64-claude-d2-reverification-20261028/verification.json)：Python6/6；Messages定向32/0/2 ignored，
ignored实际客户端已由D2单独执行；M4持久化3/0/1 ignored（该ignored为导出helper）。
gateway all-target/all-features Clippy（warnings denied）、Rust格式、源码规则、secret scanner自测和契约测试名检查均PASS。
独立Standards审查PASS（0硬违例、0有价值smell），Spec审查PASS_SLICE_ONLY（0 findings）；
两者分别复核源码绑定，规范审查另复算三个恢复相关二进制哈希，均匹配。未以审查替代实际运行。
本轮只有测试/driver变化，没有产品运行链、依赖或迁移变化，按准备报告不重跑Full；旧Full44/44不算本轮结果。

从本工作树读取preparation.json并仅传给构建/driver子进程，使用尚不存在的新输出目录：

```text
/usr/bin/python3 scripts/acceptance/cpar64-claude.py --d2 \
  --target-dir <build_environment.CARGO_TARGET_DIR> \
  --output <future_output_parent/NEW_D2_RUN>

/usr/bin/python3 scripts/acceptance/cpar64-metadata-recovery.py \
  --schema-mode current37-42 \
  --current-binary <本lane target/debug/gateway> \
  --support-binary <本lane Cargo JSON返回的cpar65_process_support executable> \
  --historical-binary /Volumes/Asgard/Agentprojects/CPA-Rust/output/cpar64-local-controls-20261022/target-schema37/debug/gateway \
  --current-source /Volumes/Asgard/Agentprojects/CPA-Rust/worktrees/cpar-64-claude-d2-recheck-20261028 \
  --historical-source /Volumes/Asgard/Agentprojects/CPA-Rust/worktrees/validation/cpar64-metadata-schema37-4099 \
  --output <future_output_parent/NEW_M4_RUN>
```

[本轮实际命令及子进程环境](assets/cpar-64-claude-d2-reverification-20261028/commands.json)给出已执行argv；其中目录已有证据，复验必须换新目录。
确切本轮命令参数、原始日志和私有矩阵还保存在 `output/client-recheck` 及对应运行根；
原始客户端捕获、keys、DB和明文reader输出不得整体归档到Git。脱敏assets只保留断言、合成lineage、哈希和资格边界。

## 保留义务

实时只读核对：[工单#64](https://github.com/Ricardo121380/cpa-rust-gateway/issues/64)仍OPEN，原生前置#63仍OPEN；
#66仍由#62/#64/#65阻塞。D2受控PASS不勾选原始M1 adaptive/display、M2整体effort、M5 block-cache后续完整验收，
不证明原始Claude配置、固定Build或真实Provider兼容。#61费用字段继续NOT_ADMITTED；#66/#67不因此推进，首版仍未READY。
