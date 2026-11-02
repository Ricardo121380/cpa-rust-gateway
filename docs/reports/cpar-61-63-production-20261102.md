# #61/#63 正式路径差额与字段准入核对

日期：2026-11-02（Asia/Shanghai）。**本轮修复失败 JSON 的已接收 Usage 丢失；首版正式支持仍 PARTIAL / BLOCKED。**
工作树 `worktrees/cpar-61-63-build-production-20261030`，分支 `feature/61-63-build-production`，
从已核实且 clean 的共同 HEAD `08e5ed89c66965c5cdcdb1692ac533003ede72a6` 开始，schema42。
没有覆盖目录/分支、回退共同树、reset/clean/stash、整体暂存或修改 develop/main。

本记录先明确交付边界；动态门禁和 stock-process 回执在最终冻结后追加，未完成项不提前标 PASS。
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
未重扫旧的4487文件归档，也没有静默更新 profile1.0.50。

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

本轮受测 source/tree、lock、test/stock binary、fixture和日志绑定及最终门禁回执将随本报告追加。
历史 Full44/44、Rust1751、恢复225/823/524、D2/Pi受控PASS均保留其原候选身份，不计为本轮执行。

#65新增的是**failed JSON来源的既有NativeUsage记录**，不是获准的成功Responses元数据或新namespace。
复用同schema42 reader/事务/AEAD及现有恢复设施，只验这个来源与既有summary/UNKNOWN共存的实际进程差额。
成功Responses额外元数据恢复仍受#61阻塞；不重复或累加历史823/225/524为本轮结果。

#66须合入本轮独立增量后重新固定同源候选和binary/reader；该失败路径修复不改变固定Build资格、D2采用或#62尾项状态。
不把本地构建/受控TLS替换/恢复升格为生产Provider、正式release/OCI、远端CI或部署验收。
远端同步只准备本地草稿，不修改工单状态、原AC或依赖。
