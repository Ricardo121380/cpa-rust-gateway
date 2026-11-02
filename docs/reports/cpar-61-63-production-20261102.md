# #61/#63 正式路径差额与字段准入核对

日期：2026-11-02（Asia/Shanghai）。**本轮修复失败 JSON 的已接收 Usage 丢失；首版正式支持仍 PARTIAL / BLOCKED。**
工作树 `worktrees/cpar-61-63-build-production-20261030`，分支 `feature/61-63-build-production`，
从已核实且 clean 的共同 HEAD `08e5ed89c66965c5cdcdb1692ac533003ede72a6` 开始，schema42。
没有覆盖目录/分支、回退共同树、reset/clean/stash、整体暂存或修改 develop/main。

本记录分开保存本地实施、受控协议、stock进程、固定服务与真实Provider结论；完整门禁本轮为FAIL。
真实账号/Provider、生产配置变更、部署、发布、push/PR、GitHub 写入均不在本轮执行范围。

## 最小目标与实际生产缺口

[首版最小目标表](../support/grok-build-minimum-release.md)按既有原样请求记录列出 Codex/Pi/D2 的必需字段。
普通回答、串行两工具循环、后续问答、失败和取消共同保留。
Codex 正常请求已带 namespace/web_search 声明、parallel=true 和非 assistant IDs；不能把这些字段删掉来缩小范围。
声明与实际调用分列：本轮不自动增加 namespace 子工具、hosted search 或真正并行批次的执行义务。
Claude D2 四变量及原始 M1/M2/M5 后续义务保持；当前合法 effort 继续按 ADR-0126/0130 接受，不恢复旧预拒绝。

| 路径 | 已实现 | 正式装配 | 当前资格/实际差额 |
|---|---|---|---|
| Responses 标准 JSON/SSE、回答/summary/串行工具 | 现有 decoder/projector/工具历史实现复用 | runtime factory、实际 Build adapter 和公共 HTTP 已接通 | 新额外字段成功资格仍缺；受控正例不证明固定服务 |
| Build 原生 failed JSON | 本轮复现 Usage0/预期1，复用 failed SSE handler 修复 | `GrokBuildInferenceAdapter::execute` 使用有限事件解码；非 cfg(test) | 仅失败观察，不新增成功字段或费用资格 |
| Messages summary、读回及可见工具历史 | collector、独立 AEAD、reader、确认/取消均已存在，复用原实现 | 实际 Build + Messages + CanonicalBridge 门控已存在 | 固定 Build 对无隐藏 summary 的可见历史续轮仍 UNKNOWN |
| runtime 请求资格 | parser/受控实现已有 | `validate_native_field_candidate` 在非测试构建仍拒绝受限的必需声明/历史；provider builder 的独立 bool 默认 false | 必须取得相应服务资格；不能只改一个检查或通过 dev feature 开通 |
| capability / reload | `p12_adapter_capabilities` 中 Build 没有 ParallelTools；`deployment_route_compiler` 与 RuntimeFactory/reload 复用同一装配 | 已核对当前路径，本轮不改能力或生产配置 | 所有未来准入须同时核对 candidate/builder/capability/reload；目前没有可合法直接启用的完整集合 |

## 官方材料与准入结论

本轮用 gh 只读取得 #58/#61/#63 最新正文、全部评论与原生 blocked_by/blocking；原 AC 和依赖保留。
#59/#60 CLOSED，#61 OPEN；#63 OPEN 且被 #61 阻塞；#63 阻塞 #64/#65。
公开 Build main 仍为 `2bdd1d6a6369de0e8c68132ea4539e9abd9e14a8`，tags/releases 仍为空。
未重扫旧的4487文件归档。两个官方stable指针当前均为1.0.70；只记录版本漂移，固定profile仍为1.0.50。

| 一手来源 | 本轮核实的事实 | 仍不能证明的事项 |
|---|---|---|
| [冻结 Build client.rs](https://github.com/xai-org/grok-build/blob/2bdd1d6a6369de0e8c68132ea4539e9abd9e14a8/crates/codegen/xai-grok-sampler/src/client.rs#L124)、[conversation.rs](https://github.com/xai-org/grok-build/blob/2bdd1d6a6369de0e8c68132ea4539e9abd9e14a8/crates/codegen/xai-grok-sampling-types/src/conversation.rs#L829) | 与旧 manifest 一致：completed/incomplete SSE 提取正 i64 ticks，独立保存；单位注释与非正归 absent 的客户端处理仍存在 | JSON 和固定服务 profile 的字段域、missing/null/zero、合法阶段和数值边界；客户端消费能力不是服务 schema |
| [官方 Cost Tracking](https://docs.x.ai/developers/cost-tracking) | 当前页说明公共 API 的每请求成本、ticks和工具成本口径，示例指向 `api.x.ai` | 没有目标 Build proxy/profile1.0.50 的共同适用声明，不能用于准入或 CPAR 结算 |
| [Build Headless](https://docs.x.ai/build/cli/headless-scripting)、[Sessions](https://docs.x.ai/build/features/sessions) | CLI stdout 格式、磁盘保存和 resume 的使用方式；ego-browser 已实际读取对应页面 | 标准 HTTP 可见历史无需隐藏 summary 的服务规则，以及 HTTP JSON/SSE 字段契约 |
| [官方 changelog](https://x.ai/changelog/build) | 搜索可定位1.0.50版本说明；直接GET403保留 | 不是源码/制品/服务端 schema 的1.0.50绑定，不据此解除资格 |

公开资料仅接收了公开 URL/查询，没有发送仓库私有代码、请求捕获或 Provider 响应。
`cost_in_usd_ticks` 继续 **NOT_ADMITTED**；旧草案仍 PROPOSED。其他额外计数、匿名 object、未映射 root/item/part 和真实别名分别保持未知/阻断。
本次没有一个新获准的额外成功字段，所以 #61 AC7 不能完成，不能用空集合宣称 #61 或 #63 完成。

## 实施：失败 JSON Usage

公共 Responses/Messages → production compiler/factory → actual Build adapter → 独立 loopback TCP receiver 的新回归，
在未修改的库上复现：HTTP200 native failed JSON 被 success-only decoder 直接拒绝，observer没有得到已接收的合法Usage。
原始 RED 为0条Usage，期望1条；随后修复的正例和严格反例分别保留。

[ADR-0136](../adr/ADR-0136-failed-build-json-usage.md)记录有限事件序列与成功 `CanonicalResponse` 的区别。
失败 JSON 复用 SSE 的 root/model/status/Usage 验证和安全 StreamError，已知计数/完整 Usage 原文继续通过原 observer、事务确认、AEAD 和 reader。
失败 snapshot 的 output 不被发布成完成回答/工具；公共 success-only decoder 仍拒绝失败对象。
已知计数与账本仍为 exact Attempt、唯一source、未知费用；没有新存储格式、schema、TTL、key策略或生产资格开关。

CPA 参考固定为 v8.0.40 / `d946c4fba6fc9a5cfbca1f3d85184d62ad2fb683`，
核对 `XAIExecutor.Execute` 在转换前观察Usage及失败保留 detail 的处理。
CPA 此处采用上游SSE收敛而非CPAR的JSON请求模式；不把它当固定Build失败JSON或费用字段的服务证明。
本轮没有复制CPA源码，沿用CPAR已有严格校验，不新增兼容框架。

#62 工作树只读核对为 clean，最新路径是专属 driver/诊断报告，与本轮生产改动无交集；已按用户要求向该会话告知文件归属。
本轮不修改其工作树、driver、观察器、退出预算、历史诊断或进度。共同状态只增加本轮 #61/#63 条目。

## 原 AC 对照

编号按两票原始JSON/SSE列表顺序，原文及勾选不改。本轮全票完成状态不能由局部PASS抵销。

| #61 原 AC | 实现/装配及已有验证 | 本轮差额/结论 |
|---|---|---|
| 1 字段资格及 root/item/part/Usage 范围 | 既有严格边界和逐字段记录复用 | PARTIAL；未取得新成功字段的固定服务适用契约 |
| 2 JSON 成功前完整加密确认/读回 | 失败证据链已有；本轮补 failed JSON 来源 | BLOCKED；失败读回不替代获准元数据成功路径 |
| 3 两相关工具/问答/summary/Usage/model | 既有公共五请求JSON/SSE矩阵 | PARTIAL；获准额外字段变体缺失 |
| 4 预知请求不兼容零接收 | 既有公共负例 | 受限PASS；正常客户端必需字段仍须正式资格 |
| 5 严格失败与持久化故障 | 既有负例，本轮补 failed JSON 的计数、精度/读回和私钥缺失 | PARTIAL；新获准成功字段故障矩阵仍缺 |
| 6 metadata/reasoning区分，Responses保留summary | 现有投影和限定Messages例外 | 受限PASS；未加入native-v1或summary删除 |
| 7 至少一个实际获准字段正例 | 没有此资格 | **BLOCKED**，不以合成字段/空集合完成 |
| 8 原未知object及真实别名保持 | 既有严格拒绝 | 受限PASS，未解除原样本或真实服务阻断 |
| 9 JSON/SSE共享新准入及写入 | 现有严格解码共享；failed snapshot handler复用 | BLOCKED；没有新成功字段策略 |
| 10 真实分片/合法交错/完整工具参数 | 既有公共1/7/31-byte工具矩阵 | PARTIAL；缺新获准字段变体 |
| 11 成功SSE前确认/late failure | 原失败/summary确认覆盖保持 | BLOCKED；成功额外元数据路径尚未获准 |
| 12 cancel/断流/timeout/资源 | 现有公共真实RST/FIN、EOF/deadline/lease矩阵 | 受限PASS，新增成功元数据变体不冒称已验证 |
| 13 接收/Attempt/Usage/ledger，无重试 | 本轮增加failed JSON exact Attempt，既有SSE/标准流程保持 | PARTIAL；获准成功字段及实际客户端资格另缺 |
| 14 公共SSE两工具/后续问答及JSON回归 | 现有测试复用 | PARTIAL；未取得新字段资格 |

| #63 原 AC | 实现/装配及已有验证 | 本轮差额/结论 |
|---|---|---|
| J1 公共JSON/Build/summary/AEAD/reader | 已实现正式装配；本轮复用并核对 | PARTIAL/BLOCKED_BY_61；未取得新字段及固定续轮资格 |
| J2 身份/层级/顺序、missing/empty | 现有完整读回oracle | 受限PASS，不补造缺失body |
| J3 mode/UA/Lossless/Passthrough | 既有限定门控 | 受限PASS，无新例外 |
| J4 两工具和可见历史续轮 | 现有真实公共受控矩阵及D2记录 | PARTIAL；固定服务接受不含隐藏summary的续轮仍UNKNOWN |
| J5 预拒绝和响应后一次失败 | 现有正反例；当前effort后继保持 | 受限PASS，不恢复旧effort400 |
| J6 summary/身份/写入等严格失败 | 现有矩阵；本轮补失败JSON的Usage归属 | 受限PASS，不取得额外Usage成功权利 |
| J7 回答/工具/Usage/model及成功前确认 | 现有确认与读回；本轮failed JSON计数保持 | PARTIAL；新字段成功路径依赖#61 |
| J8 公开说明及其他协议不继承 | 现有support与本轮最小目标表 | 受限PASS，真实客户端资格另列 |
| S1 共享契约和公共SSE生产装配 | 既有collector/decoder接线 | PARTIAL/BLOCKED_BY_61 |
| S2 生命周期/两工具/JSON一致 | 既有分片、可见历史与读回oracle | 受限PASS；固定服务连续性不由本地推出 |
| S3 终态前完整确认/合法失败 | 既有写/密钥/ACK/冲突矩阵 | 受限PASS；新获准元数据变体尚不可运行 |
| S4 cancel/断流/timeout/无ahead或重复 | 既有资源及独立计量矩阵 | 受限PASS，保留各原运行身份 |
| S5 接收/读回/四账及其他协议 | 既有矩阵；本轮补failed JSON正式来源 | PARTIAL；#61成功字段仍缺 |
| S6 不冒称实际Claude/真实渠道 | 证据层级明确 | PASS于说明边界，不等于渠道已通过 |

## 验证与交接

本轮受测 source/tree、lock、test/stock binary、fixture和日志绑定见
[source binding](assets/cpar-61-63-production-20261102/source-binding.json)，原AC逐条原文见
[acceptance map](assets/cpar-61-63-production-20261102/acceptance-map.json)。
历史 Full44/44、Rust1751、恢复225/823/524、D2/Pi受控PASS均保留其原候选身份，不计为本轮执行。

| 本轮执行 | 结果与准确范围 |
|---|---|
| 基线RED | 新公共回归在未修改的生产库上得到Usage0/预期1；原日志保留。该次新test源码/binary未当场记录hash，标NOT_CAPTURED，不事后补造；最终回归身份由下方Full固定 |
| 三项新增公共回归 | 28个变体：Responses/Messages × 合法已知/额外Usage、身份/root/Usage负例、missing/null及缺私钥；最终Full逐项通过。缺私钥为既有RecordingUnavailable/503，计数保留，证据不冒称已留存 |
| 最终Full | **FAIL**，源`e8439251472e7e711472372cdcb7d37272f794b5`，tree`342fce549f26158132ace5d9e858133ee51061f5`；实际执行43/44步，42 PASS、1 FAIL，后续audit未在该命令执行；Rust1754/0/23 ignored；严格Clippy、serve、工具回归、文档/秘密/边界均通过 |
| 独立audit | **FAIL**，继承zstd链有4项漏洞，另有11条警告（含crypto-bigint yanked）；allowed是cargo-audit的默认标签，不是项目批准的例外 |
| stock生产包含 | `cargo build --locked --offline -p gateway --bin gateway`；dev/non-test，gateway与provider-grok features均为空；生成副本后再验hash，不借用测试资格制品。不是release构建 |
| stock实际进程差额 | **PASS_LOCAL_CONTROLLED：402/402**；6个serve PID、72次reader、7次独立完整接收；schema42重启、key1旧读/key2新写、加密backup及管理API空目标restore后新进程采用、同/异内容replay均通过 |
| 独立Standards/Spec | `08e5ed89→54f23f18`及`54f23f18→e8439251`各自独立核验：新增实现问题0；Spec保留原完成阻塞。后续umask077为主代理直接核验的fixture权限修复，由stock进程执行覆盖 |
| 最终文档检查 | `scripts/check.sh docs` **7/7 PASS**；114秒，覆盖链接、契约测试引用、计划状态、canary、Caddy、tracked secrets及whitespace。[原回执](assets/cpar-61-63-production-20261102/docs-final-check-report.md)与[日志](assets/cpar-61-63-production-20261102/docs-final-log.txt)保留；随后仅补该回执、修正文案并检查受影响文档与暂存diff |

Full的生产代码与后续stock/probe源码之间，全部471个Rust/Cargo/toolchain等输入逐字相同。
stock/probe源为`99d07cdacec76af6d8cdfc7fc28562bb1860ab4c`、tree`fa3a8ae0a6e763a76fa7f828927aa1d41433464c`；
后继仅为Python driver在生成私有材料前设置umask077，不把Full改名为99d07cda上的新执行。

| 制品 | SHA256 / 用途 |
|---|---|
| stock gateway及同一reader | `3ae3a9df2cc372ee63f482081c28630144b127277bb88854c6e78a5164bd8162`；六个serve及授权reader实际使用 |
| #65 operator | `466a4798a5d19f721605d501036ebe16601b427c64098f25d870ff2aa8ad011e`；仅backup/replay helper，绝不作为serving进程 |
| Cargo.lock | `3b0c82a72bea2fba0b9de42ff4fa6083d08b42fb2a7ba1a33d007807079de445`；与08e5ed89共同基线逐字相同 |

[进程回执](assets/cpar-61-63-production-20261102/process-summary.json)保留PID、输入hash、独立接收、每次reader与四账。
7次接收包含ordinary1、原严格Usage JSON/SSE2、Messages summary JSON/SSE2、native failed JSON在key1/key2各1。
恢复后的serve PID为22274，所有六个serve均正常exit0并回收；恢复不替换活动库。
新failed JSON仍失败，但完整原始Usage以`build_json`读回；summary身份/顺序和缺失/空body保持；ordinary无原生证据仍UNKNOWN。
本轮snapshot比较限定为复用#65 helper列出的业务表，不宣称验证schema42所有namespace、C4/M4组合或版本升级。
公共两轮工具及其完整可见历史由同轮Full中的既有JSON/SSE矩阵验证，stock差额不冒称实际客户端工具执行。

网络边界沿用受控CA、DNS/connect shim、固定TLS主机名及OS只允许自有receiver端口，IPv4/IPv6/无关loopback负探针被拒绝。
这验证正式编码、默认非测试装配及本地TLS接线，不能证明公网DNS、真实Provider TLS/OAuth或固定Build接受该行为。
密钥、DB、reader明文、真实provider/client原文均不进入Git；原始合成状态只在本lane私有目录保留。

本地完整材料位于容器`output/cpar-61-63-build-production-20261102/`。
[日志索引](assets/cpar-61-63-production-20261102/log-index.json)与[日志包](assets/cpar-61-63-production-20261102/verification-logs.tar.gz)
保存原RED、开发期编译/503预期/Clippy失败、第一次sandbox执行ps失败、第二次Full的helper长度失败，以及最终Full/audit失败。
仓库默认入口修正了额外wrapper造成的ps阻断；helper拆分保留全部断言，没有提高timeout、伪造客户端错误或透明重试。

### 当前供应链阻断

当前advisory数据库对继承锁文件报告以下漏洞；官方记录的Issued均为2026-10-26，故不重写10月25日Full原回执。

| 依赖 | 本轮报告 |
|---|---|
| zstd0.13.3 | [RUSTSEC-2026-0391](https://rustsec.org/advisories/RUSTSEC-2026-0391.html) |
| zstd-safe7.2.4 | [RUSTSEC-2026-0398](https://rustsec.org/advisories/RUSTSEC-2026-0398.html)、[RUSTSEC-2026-0403](https://rustsec.org/advisories/RUSTSEC-2026-0403.html) |
| zstd-sys2.0.16+zstd.1.5.7 | [RUSTSEC-2026-0410](https://rustsec.org/advisories/RUSTSEC-2026-0410.html)，此项官方限定wasm32；不据此绕过当前通用门禁 |

独立audit另有10项zstd-safe unsound警告与crypto-bigint0.7.8 yanked警告。
这不是本轮依赖增量；当前共同基线使用相同lock，也会命中当前数据库的相同条目。
本轮不擅自升级整条压缩依赖链、不添ignore、不宣称已完成目标架构可利用性分析；独立安全维护及其门禁必须另行完成。

#65新增的是**failed JSON来源的既有NativeUsage记录**，不是获准的成功Responses元数据或新namespace。
复用同schema42 reader/事务/AEAD及现有恢复设施，已完成这个来源与既有summary/UNKNOWN共存的402项实际进程差额。
成功Responses额外元数据恢复仍受#61阻塞；不重复或累加历史823/225/524为本轮结果。

#66须合入本轮独立增量后重新固定同源候选和binary/reader；该失败路径修复不改变固定Build资格、D2采用或#62尾项状态。
不把本地构建/受控TLS替换/恢复升格为生产Provider、正式release/OCI、远端CI或部署验收。
[远端同步草稿](cpar-61-63-github-draft-20261102.md)仅在本地，不修改工单状态、原AC或依赖。

## 剩余最小输入

需要可核验、固定版本/日期、明确适用于目标endpoint/profile1.0.50的一手服务契约，集中覆盖：

1. #61 AC1/2/7/9/11：至少一个实际额外字段的JSON/SSE路径与容器、可出现阶段、类型/上下界、missing/null/zero、单位和累计口径、可分离依据。cost不是唯一可选字段，但现草案不能代替批准。
2. #63 J1/J4/J7/S1/S2/S3：不回传隐藏summary时，显式可见text/function-call/result历史可续轮的适用条件；native IDs/ciphertext/server continuation是否必需。
3. Codex正常请求必带声明、parallel控制和历史身份的目标服务适用关系；区分声明/串行工具与高级工具实际执行，不删字段规避。

这些材料仍须作实际准入判断，再实施对应成功确认/投影和专有回归；更多孤立样本不能替代字段契约。
没有为获取材料而提出新的真实Provider请求，也没有重问是否批准已保持未批准的cost草案。

### 2026-11-03 后续确认

用户确认手头没有上述适用服务材料。本次答复没有增加字段或服务行为证据，也没有调整原AC、
固定profile1.0.50、cost草案未批准或真实Provider请求的授权边界。
这项确认不证明材料不存在，也不证明固定服务拒绝该行为；#61/#63保持原PARTIAL/BLOCKED结论。

既有公开取证仍绑定[原检索记录](assets/cpar-61-63-production-20261102/public-source-manifest.json)的时间与来源，
本次没有重跑同一批搜索、修改资格开关或重跑行为测试。下一份有决策价值的输入仍是服务方明确覆盖上述目标的字段及续轮契约；
孤立样本、更多本地PASS或无边界真实请求均不能替代它。本补记仅更新交接说明，不改变11月2日各项验证的受测来源和结果。
