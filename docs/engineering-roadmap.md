# CPAR 当前状态与开发顺序

更新：2026-11-05（Asia/Shanghai）。本页是**当前功能状态、CPA 对照版本和下一步开发的唯一汇总入口**。
[架构文档](03-target-architecture-draft.md)负责代码位置，[支持清单](support/first-release-candidates.md)负责客户端与交付证据，
[GitHub 工单](https://github.com/Ricardo121380/cpa-rust-gateway/issues)负责具体验收条件及远端状态。
旧计划的“待定”“未实现”和历史 PASS 均按原日期理解；后续实现与证据在这里汇总。

**11 月 5 日功能扩展已选定。** [完整范围与顺序](support/provider-expansion-plan.md)登记厂商预设、Gemini、Antigravity、Devin 和八项管理/会话能力，媒体按用户要求后置。首批增加后端预设目录、完整 API Key 接入事务和控制台入口，并修复 Kimi 配额接线、增加配额历史。**本地 Full 44/44、Rust 1770/0/23、前端57项与服务2项通过；Ego Lite 实际网关初次发布及 fork 后接入/发布通过。** 实现与验证见[本轮记录](reports/channel-presets-onboarding-20261105.md)。该条为首批历史结果；第二批原生 Gemini 与绑定维护见下条，其余功能保持开放，生产未随本轮变化。

**11 月 5 日第二批：凭据绑定编辑/解绑与 Gemini API。** 已增加 exact pair 的 PATCH/DELETE、草稿编辑和解绑确认，以及原生 generateContent/SSE、countTokens、模型发现、三种公共协议映射与 Gemini 预设。**本地 Full 44/44、Rust 1787/0/23、前端64项与服务2项通过；Ego Lite 实际网关接入、编辑/解绑、待命发布及重新绑定通过。** [实施与验证记录](reports/bindings-gemini-20261105.md)区分本地门禁、实际浏览器、真实 Google 账号和生产状态。没有变更生产，真实 Google 账号/客户端未验。

**11 月 5 日第三批：Antigravity Google 授权和原生接入。** 固定 CPA `585f97de`；OAuth/刷新、project、native envelope、三协议工具两轮、count/catalog 和控制台草稿接入已落地。**Full 44/44、Rust 1803/0/23、前端70项＋服务2项通过**；Ego Lite 真实管理面与 SQLite、合成 Google exchange 的接入/发布/重新授权/取消/窄屏通过。真实 Google 账号、生产 runtime/部署、额度和通用会话亲和保持各自未验证/待实现边界。详见[本批记录](reports/antigravity-20261105.md)。

**11 月 5 日本地代码审查。** 本轮处理了账单检查点、原生账号恢复和控制台版本审阅，并统一了编译器与执行器使用的适配器清单。[结构分析、回归与后续顺序](reports/architecture-code-review-20261105.md)。线上版本及其证据仍见下文。

**限定 CommandCode 渠道已正式启用。** 生产原实例已升级至 schema 42，活动配置为 `production-commandcode-clean-20261104` / rev-2。正式域名实测 18 个成功请求、4 个主动取消，三个实际客户端的工具、续问、401 与取消均有记录。Codex 测试沙箱的 FSEvents 限制和 Claude D2 显式 `(none)` 见[生产启用记录](reports/commandcode-production-20261104.md)。当前仅保留 CommandCode 和 DeepSeek，三把原 CommandCode Key 均已核对。旧 Grok 账号、旧 Key 与旧请求账单已清理。[当前生产复验](reports/commandcode-production-20261104.md#清理旧账号客户端-key-和请求账单)

**控制台初次使用和自托管安装。** 新加坡生产 WebUI 已启用该版本，默认打开生效配置；已移除顶栏版本菜单；切换和明细集中在「配置版本」页。配置版本页优先列出生效项和草稿，可展开归档。[生产浏览器复验](reports/commandcode-production-20261104.md#移除顶栏版本菜单)覆盖了生效配置及草稿两种状态。登录页默认使用账号密码；[正式域名复验](reports/commandcode-production-20261104.md#登录与总览读取修复)覆盖管理读取并发与 WebKit 总览。全新实例提供建配置入口。前端 44 项、控制台服务 2 项、类型与正式包检查通过；本机独立网关用真实浏览器验证了首次改密、空首页、生效配置优先及手动切换已有草稿。普通用户的[首发安装方案](deployment-guide.zh-CN.md#self-host-release)覆盖 Linux 双架构、网关与 WebUI 同包、首次登录及升级恢复。目前没有已发布的整套安装包。

**切换前后端Full已通过：`19ebdd40`，44/44，Rust1761/0/23，schema42。管理查询并发500已修复并部署独立ARM64 staging。**
[最新修复与浏览器复验](reports/management-read-concurrency-20261104.md)确认根因是共享读取容量错误被压成500；现在返回503 busy与Retry-After，
读取上限和取消时permit寿命保持。目标binary `53723188…f690d`的12并发回归为4×200/8×503，随后恢复。
PR #76最新核对head `6a78e189`加本地修复的console来源`506a7216`运行文件未变；37项前端单测、2项服务测试通过，
正常浏览器114次管理请求全部成功、500为0，12页及发布/回滚复验通过。以上为切换前的独立 staging 结果。
此前[#70夹具与Full记录](reports/issue70-full-webui-20261104.md)的原始RED、`b11b2ca8` Full和修复前浏览器500均保留。
[此前冻结候选与副本演练](reports/production-candidate-recovery-20261104.md)仍绑定`9f495cbc`、binary `812368d6…`及299项PASS；
staging 验收当时保留了原生产 schema31 和原活动图，后续原实例升级见本页顶部。

11月3日已在独立ARM64 staging接入CommandCode，原版Pi、Codex基础工具与Claude D2显式`(none)`配置的
工具/续轮、401及同PID取消均通过；[实际客户端与运行记录](reports/commandcode-clients-20261103.md)
固定源码清单`da6bac98…`及binary`2f19e24f…`。该轮Full44/44、Rust1759/0/23；这些结果不授予Grok Build资格，也不改写11月4日Full失败。
已集成 #61/#63 的 failed JSON Usage 修复、#62 的10月30日有效EOF现场和 PR #76 的独立控制台。
[11月3日集成与预发布准备](reports/release-console-integration-20261103.md)记录当前来源和验证。
前一轮已从`d07d897c`构建Linux ARM64 release并安装独立staging，实际网关与WebUI管理闭环通过；
[ARM64安装与运行记录](reports/arm64-staging-20261103.md)固定binary、状态、进程与验收范围。该次安装仅限 staging。
前轮后端Full44/44、Rust1754/0/23绑定`4714db30`；至d07的后继仅调整前端runner及成功率展示，Rust/Cargo输入相同。
历史Build配置的Codex仍PARTIAL/NOT_FIXED；Claude D2、Pi及M4既有资格按原身份保留。
CommandCode的当前限定配置另有上述真实结果；默认带thinking的Claude历史桥接仍失败。固定Build与真实首版验收继续待完成。

**2026-11-02 #61/#63原独立执行记录：** `feature/61-63-build-production` 从共同HEAD `08e5ed89` 隔离推进，
复现并修复原生failed JSON丢失已接收Usage，进入正式Build adapter，沿用observer/AEAD/reader；
[本轮来源、AC和验证记录](reports/cpar-61-63-production-20261102.md)。[首版最小目标](support/grok-build-minimum-release.md)
保留实际Codex正常请求的声明/历史字段及D2四变量。尚无新额外成功字段准入，固定服务可见历史续轮仍UNKNOWN，
#61/#63继续PARTIAL/BLOCKED；不改变共同分支或#62并行尾项的状态。
本轮Rust1754/0/23、stock进程差额402/402通过；完整Full停于继承zstd链的4项RustSec漏洞，独立audit另有11条警告。
该次lock未改；其安全阻断已由11月3日升级消除。原FAIL与原源码保持，固定服务依据及成功字段资格仍待完成。

**以下为生产运行代码祖先 `e06ac169fb8217b00530d9f4e70cfefdd594a513` 的原受测结果：**
[第三批集成记录](reports/wave3-integration-20261025.md)：Full44/44、Rust1751/0/23、默认gateway联合恢复225/225、Usage517/517、额度21/21、显式备份7/7。八票均已纳入同一后端；GitHub #68–#75已关闭，18份正文与原生关系独立读回通过。首版仍未READY。

## 1. 产品方向与当前基线

CPAR 是 CPA/CLIProxyAPI 网关行为的 Rust 实现。优先直接对照固定的 Go 实现，再修改对应 Rust 模块。
已有 Grok Web/Console、Kiro、持久化管理与账本继续保留。`web/console` 现独立连接管理API，Rust构建保持独立。
现阶段按用户已选范围推进兼容厂商接入和 Gemini / Antigravity / Devin；同时保留已有渠道及客户端资格的独立边界。媒体后置，插件等未被此次选择的扩展不自动启动。

| 基线 | 当前身份及用途 |
|---|---|
| 当前本地集成 | `feature/parallel-70-71-integration`；后端Full来源`19ebdd40`，44/44；console运行来源`506a7216`；schema42；[本轮修复与部署](reports/management-read-concurrency-20261104.md) |
| 历史ARM64副本演练制品 | `9f495cbc`，binary SHA `812368d6…fccd6188`；生产非空副本31→42、加密恢复、新进程采用及旧版回退299项PASS；原制品和身份保留，不改绑最新binary |
| 当前Linux ARM64 staging | gateway来源`19ebdd40`、binary `53723188…f690d`、PID3433024；console仍`506a7216`、PID3124390；19180/19181/8790仅回环；[原真实客户端证据](reports/commandcode-clients-20261103.md)与[本轮管理回归](reports/management-read-concurrency-20261104.md)分列；旧程序和停写备份保留 |
| 当前 Linux ARM64 生产实例 | `19ebdd40`、schema42、CommandCode 单渠道 rev-2；PR #76 衍生控制台的新界面（主脚本 `5261a0f2cd52`）接生产 18181，[正式域名](https://cpar.142857142.xyz/)在公网提供鉴权 WebUI，SSH 备用入口为 8791。两个生产服务均为 active/enabled。[生产验收](reports/commandcode-production-20261104.md) |
| 实际检查目录 | `worktrees/cpar-parallel-70-71-integration-20261025`；来源工作区和继承改动保留，来源/保全见本轮集成记录 |
| 当前功能对照及后续移植参考 | [CPA v8.0.40](https://github.com/router-for-me/CLIProxyAPI/tree/d946c4fba6fc9a5cfbca1f3d85184d62ad2fb683)，commit `d946c4fba6fc9a5cfbca1f3d85184d62ad2fb683` |
| 上游核对时间 | 2026-10-23 14:48:53 UTC；当时最新 release tag 与 main 一致。固定此提交，不追随浮动 main 改变预期 |
| 已有实现来源 | ADR-0125 等仍基于 v7.2.158；ADR-0126 的 Messages effort 提取基于 v8.0.40。既有差分样例保留 v7.2.80/v7.2.101 的来源，不宣称整体 v8 对齐 |
| 功能证据 | [10 月 23 日 CPA v8 对照报告](reports/cpa-v8-functional-comparison-20261023.md)；后续 effort 增量和新源码验证见 [10 月 24 日实施记录](reports/cpa-v8-messages-effort-20261024.md) |
| GitHub 状态核对 | 2026-10-29核对#58及#61–#67均OPEN；2026-11-04重新只读核对#66/#67仍OPEN，PR #76仍OPEN、head `6a78e189`，本轮未远端写入。八张优化票10月25日关闭的[回执](reports/wave3-integration-20261025-evidence/github-sync.json)保留 |
| 本轮交付边界 | 现有 CPAR 主机的限定 CommandCode 渠道已上线。Grok Build 正式资格、签名制品远端交付及旧 CPA 全量替代依各自条件单独推进 |

更新移植参考只决定后续查哪份 Go 代码，不覆盖已接受 ADR 的具体行为，也不重标旧测试、署名和收据。
此前 effort 增量通过 ADR-0126 限定后继修订记录行为变化；ADR-0125 原始来源和历史回执保留。

## 2. 当前功能状态

“接入生产”表示当前正式构建的调用链有实现，不表示已在真实 Provider 或线上环境验收。
实现、装配和验证分别记录；功能没有进入正式路径时，写清缺的是接线、启用条件还是实现。

| 功能 | 当前代码与装配 | 验证边界 / 下一动作 |
|---|---|---|
| Chat / Responses / Messages，JSON/SSE、常规工具 | 已实现并接入公共 handler 与 runtime；ADR-0137补齐普通Responses C4/M4本地记录、有界历史及文本SSE索引别名 | CommandCode真实Pi/Codex基础工具/Claude D2+none闭环通过；默认Claude thinking历史仍有缺口；Build既有范围独立，不重开基础协议开发 |
| Claude adaptive/effort/cache 兼容 | ADR-0125 已接入 native / CanonicalBridge；ADR-0126 已补齐 v8 显式 effort 提取及优先级 | effort-only、enabled 无预算、预算/disabled 优先级已验证；#69限定后继补充冻结模型范围、0/-1及tier，见新矩阵；D2当前受控复验通过，原始Claude完整范围与固定服务另验 |
| Messages count_tokens | #68 已按 ADR-0127 接通生产 RuntimeFactory、HTTP、Router 与 executor；适用 Anthropic 第一方 count API，其余支持路径为明确标识的 CPA O200kBase 估算 | [支持范围](support/messages-count-tokens.md)、[本地实施记录](reports/issue-68-count-tokens-20261025.md)；计数不产生推理 Usage/账本；真实 Provider、实际客户端、发布独立验收 |
| namespace、hosted search、部分 input IDs/history、Build parallel | codec/受控测试已有；Build资格分支仍为false。ADR-0137单独接纳普通HTTP Responses的消息ID和有界history | 普通渠道有实际Codex结果；namespace/search与Build parallel仍按独立资格，不以普通渠道通过放开 |
| Responses 查询/删除、续接、compact | 已实现归属保护和存储；StoredResponses按渠道能力及显式配置准入，compact限Build | 本批受控ordinary兼容endpoint显式stored_responses配置的精确lineage恢复/续接已验；按渠道能力和配置限定，不推广到全部adapter |
| 入站 Responses WebSocket | 已实现并桥接现有 HTTP/SSE 出站 | 原生上游 WS、Realtime 尚未实现；已有入站接口不重复开发 |
| Claude/Codex/Kimi 账号 | 授权、导入、刷新与兼容 adapter 推理路径已有 | 具体账号/渠道真实调用另验；不是旧矩阵里笼统的“未来 OAuth” |
| Grok 官方/Build/Web/Console、Kiro | 专用 adapter 与账号管理已有 | Web 当前文本流式、工具不支持等限制保留；不能据注册数宣称全部组合已验收 |
| 模型发现和目录 | Build、官方 Codex、Kiro，以及配置 models_path 的兼容 endpoint 已有 runtime source | 其余渠道未因此自动获得 discovery；模型发现不自动授予 Key 权限 |
| 账号池、路由、重试和权限组 | #70显式RR/WRR/fill-first已进入共同后端，沿用候选/credential租约，旧默认和priority方向保持 | [共同Full和进程验证](reports/wave3-integration-20261025.md)，原独立分支报告保留 |
| Build 普通 cache affinity | 同一运行代与普通请求规则共存；实际请求生成绑定，发布后重绑，恢复后保留 | [第三批证据](reports/wave3-integration-20261025.md)；15分钟TTL/4096边界，严格lineage不软切换；不据此扩大Provider/固定服务资格 |
| 管理 API、配置发布/回滚 | /admin 已有；管理 API 发布时装配新运行代；四条管理GET容量耗尽现返回503 busy与Retry-After，保留4个读取名额及取消保护 | `19ebdd40`的四路容量回归已纳入Darwin Full；新ARM64程序12并发回归及staging WebUI草稿/修改/验证/发布/回滚通过，见[最新记录](reports/management-read-concurrency-20261104.md)。此前同PID发布前key401、发布后模型200与离线CLI新进程采用仍按[原运行记录](reports/arm64-staging-20261103.md)使用 |
| Request/Attempt/Usage、账本和加密恢复 | 持久化与查询/恢复已有；#72 新增统一过滤、全范围汇总、冻结快照和 CSV/JSONL 分页导出，已接入管理 API | 见 [#72 实施记录](reports/issue-72-usage-query-export-20261025.md)；未知费用及 cost_in_usd_ticks 未准入保持；后续[独立安全升级](reports/crypto-bigint-security-fix-20261025-issue72.md)已消除 RUSTSEC-2026-0387 阻塞，原分支本地 Full 44/44 通过；本轮集成结果单独记录。有限快照不代表大规模性能或实际生产数据；#75 容量扩展见 [ADR-0132](adr/ADR-0132-bounded-disk-backed-backup.md)，[本轮容量验收](reports/issue-75-history-backup-capacity-20261025.md)单独记录 |
| 价格获取、审阅与版本化应用（#73） | 已纳入本批共同基线：来源预览、内容/revision及全局目录围栏确认、schema40审阅证据；保留不可变目录与向前回滚 | [第二批集成](reports/wave2-integration-20261025.md)：非空review大备份/恢复、source/content digest及旧ledger/冻结导出保持；[原分支记录](reports/issue-73-price-preview-20261025.md)保留历史身份。真实来源、复杂tier另验；远端已CLOSED |
| 账号配额观察历史（#74） | 独立历史表、现有额度读取/Kimi后台观察接线、有界管理查询已实现 | 本地功能验收通过；[原交付记录](reports/issue-74-quota-history-20261025.md)保留Full供应链失败；集成验证见[集成记录](reports/parallel-integration-20261025.md)，原安全后继见[历史记录](reports/rustsec-2026-0387-from74-20261025.md)；真实Provider、部署未运行；与Token Usage/费用分离 |
| RUSTSEC-2026-0387安全修复（已集成） | p256 0.14.0 / crypto-bigint 0.7.8；保留显式Randomness错误、三个调用点与独有回归，无ignore或门禁放宽 | 上一批集成Full44/44，1695 passed /0 failed /21 ignored；见[集成验收](reports/parallel-integration-20261025.md)，原分支证据按原身份保留 |
| 外部 OTel 输出 | 接口已有，serve 使用 Noop exporter | **待接线**，不宣称已把 tracing 送到外部系统 |
| 模型前缀/后缀、请求控制 #69 | 已纳入第二批共同基线；冻结模型范围、服务档位、显式Alias与suffix | [本批集成](reports/wave2-integration-20261025.md)覆盖count/权限、public计价身份、非空model_thinking加密恢复及合法续接；[原分支记录](reports/issue-69-controls-model-names-20261025.md)保持原受测身份 |
| 请求规则、自定义上游 headers（#71） | 已纳入schema42共同后端；Endpoint规则、加密header与三个普通兼容adapter | [支持范围](support/request-rules-upstream-headers.md)、[共同恢复225项](reports/wave3-integration-20261025.md)；专用Grok/Kiro非空策略拒绝；旧standalone41按ADR-0135拒绝误用 |
| HTTP/HTTPS/SOCKS5h/认证代理 | 已有直连/固定/池化出口；当前只接纳限定 SOCKS5 | **范围差异**，后续扩展须保持明确的出站约束 |
| 厂商预设 / 接入向导 | 后端目录、十种可选配方和完整图原子事务；控制台可手填模型并进入审阅发布 | [EXP-01/02](support/provider-expansion-plan.md) 部分实现；OpenCode/TypeSafe、发现选择、端点测试、真实厂商验证仍开放 |
| Gemini / Antigravity / Devin | Gemini API 原生适配已在本地实现，真实账号/客户端未验；Antigravity Google 授权/原生接入本地 Full 与受控浏览器通过，真实 Google 未验（ADR-0140）；Devin 待实现 | 按 [EXP-08/09/13](support/provider-expansion-plan.md) 独立交付；Gemini 本批结果见[第二批记录](reports/bindings-gemini-20261105.md)，不能以厂商目录条目代替 Provider 实现 |
| 图片/音频/视频、Realtime、Grok Web MGW | 用户要求记录并后置 | [MEDIA-01–05](support/provider-expansion-plan.md)；本轮未打开能力位 |
| 动态插件、Home、多存储后端、对外 SDK/TUI | 未发现 CPA 等价产品功能 | **未实现、按需后置** |
| 管理控制台 | 生产运行 PR #76 衍生控制台，新界面主脚本 `5261a0f2cd52`，[公网复验](reports/commandcode-production-20261104.md#登录与总览读取修复)；原 staging 验收对应 `506a7216` | [最新浏览器复验](reports/management-read-concurrency-20261104.md)：12主页面、草稿修改/验证/发布/回滚、375px、登录会话；114次管理请求全部成功、500为0，37单测/2服务测试通过。并发500修复已进入生产，公网登录及匿名拒绝见[生产复验](reports/commandcode-production-20261104.md#生产-webui-的公网-https-入口)；既有绑定为只读。运行依赖原审计0漏洞，开发生成器中危链和复制组件许可待处理；[运行说明](../web/console/README.md) |

主要代码入口：

- [公共路由与默认计数器](../crates/gateway-http-actix/src/lib.rs)、[生产计数器装配](../apps/gateway/src/runtime/reload.rs)。
- [runtime 注册、能力、资格、catalog source 与 OTel 装配](../apps/gateway/src/runtime.rs)：
  `p12_api_format_adapter_registry`、`p12_adapter_capabilities`、`validate_native_field_candidate`、`RuntimeModelCatalogWorker::try_new`。
- [兼容投影](../crates/gateway-router/src/protocol_transform/compatibility.rs)、[实际路由排序](../crates/gateway-router/src/provider_scoped_selector.rs)、
  [Build 亲和库](../crates/provider-grok/src/continuity_state.rs)、[常规 OAuth 刷新](../apps/gateway/src/credential_refresh/ordinary.rs)。
- [配置运行代接线](../apps/gateway/src/deployment.rs)、[原子发布](../crates/gateway-control/src/snapshot_publisher.rs)、
  [当前代理范围](../crates/gateway-upstream/src/upstream_client.rs)。

完整 CPA 差异和逐项出处使用[功能调研报告](reports/cpa-v8-functional-comparison-20261023.md)；
统计生态使用[CPA/CPAMP/Keeper 报告](reports/cpa-ecosystem-comparison-20261023.md)。
旧 [313 项功能选型矩阵](01-feature-selection-matrix.md)保留范围决定和 ID，不再用其“待定”计算当前实现进度。

## 3. 旧工作分解如何对应现在

[10 月 18 日路线图](reports/engineering-roadmap-20261018.md)中的 S1–S5 是当时的拆分，不能原样重新启动：

| 旧工作项 | 当前应如何理解 |
|---|---|
| S1 字段/行为契约 | 已有后续 ADR、局部字段及请求兼容实现；#61 适用字段和服务资格仍有缺口，不能说全部从零待做 |
| S2 标准 Responses | 公共执行、工具/历史及加密证据相关实现和受控记录已有；生产资格和真实支持范围仍有限 |
| S3 标准 Messages | 摘要完整加密留存、JSON/SSE、工具续轮和后续请求控制已有本地实现；不能继续写“摘要留存尚未实现” |
| S4 三个实际客户端 | 10月28日D2受控与M4恢复通过；Pi三场景通过；10月29日Codex窄场景通过但EOF根因未修，最新完整七场景FAIL。已有复验结果按范围使用，不再笼统写尚未执行 |
| S5 候选/交付 | 已有 binary/OCI 生命周期证据；同源三客户端、固定服务资格和真实验收仍未完成 |

这些对应关系只纠正开发状态，不抹掉旧失败和未勾选验收。
具体源码、版本、限制以[候选支持清单](support/first-release-candidates.md)和原报告为准；10月29日客户端受控结果见[分支收敛](reports/client-baseline-convergence-20261029.md)，该轮只运行driver回归和静态检查。11月3日真实CommandCode结果和11月4日新ARM64管理回归分别按本页顶部来源使用。

## 4. 工单、生产资格与远端同步状态

八张优化票状态沿用2026-10-25同步；#58及#61–#67于2026-10-29重新只读核对正文/评论与blocked-by。客户端新结果尚未写入远端。
2026-11-04只重新核对#66/#67与PR #76，三者仍OPEN；没有把这个局部读回称为全部工单的当日核对。
OPEN不等于没有代码，CLOSED也不代表整个渠道已完成；2026-10-25已关闭8张优化子票，父票与既有阻塞保持。

| 工单 | 远端状态 | 当前使用方式 |
|---|---|---|
| [#59](https://github.com/Ricardo121380/cpa-rust-gateway/issues/59)、[#60](https://github.com/Ricardo121380/cpa-rust-gateway/issues/60) | CLOSED | 已关闭的诊断/映射切片，不重新排入待实现；原字段、别名及适用范围限制保留 |
| #68–#75 | CLOSED | 75项原AC、共同schema42、Full与默认gateway恢复通过；详见[逐项映射](reports/wave3-integration-20261025-evidence/acceptance-map.json) |
| [#61](https://github.com/Ricardo121380/cpa-rust-gateway/issues/61) | OPEN | 11月2日独立分支补failed JSON Usage失败观察；[记录](reports/cpar-61-63-production-20261102.md)。适用字段/固定服务依据仍有限，cost_in_usd_ticks为NOT_ADMITTED；无新增获准成功字段 |
| [#62](https://github.com/Ricardo121380/cpa-rust-gateway/issues/62)、[#63](https://github.com/Ricardo121380/cpa-rust-gateway/issues/63) | OPEN | Responses 客户端与 Messages 本地实现/受控证据已有；各自依赖和完整验收未解除 |
| [#64](https://github.com/Ricardo121380/cpa-rust-gateway/issues/64)、[#65](https://github.com/Ricardo121380/cpa-rust-gateway/issues/65) | OPEN | 当前D2与M4 schema42恢复已有受控结果；[#65六项差额](reports/cpar-65-recovery-delta-20261029.md)明确成功Responses元数据仍受#61阻塞 |
| [#66](https://github.com/Ricardo121380/cpa-rust-gateway/issues/66) | OPEN | 最新`19ebdd40`已有native ARM64构建、受控读取容量回归和独立systemd staging/WebUI复验；没有该binary的正式GitHub签名/OCI或三客户端Grok Build复验，不关闭本票。历史OCI及普通渠道真实客户端资格保留各自制品身份 |
| [#67](https://github.com/Ricardo121380/cpa-rust-gateway/issues/67) | OPEN，未开始 | #66 条件满足后，按明确账号/环境/预算和新 epoch 执行真实 Grok Build 验收 |
| [#58](https://github.com/Ricardo121380/cpa-rust-gateway/issues/58) | OPEN | 首版 Codex、Claude D2、Pi 均通过 Grok Build 的产品范围保持，尚未 READY |
| [#9](https://github.com/Ricardo121380/cpa-rust-gateway/issues/9)、[#47](https://github.com/Ricardo121380/cpa-rust-gateway/issues/47)、[#57](https://github.com/Ricardo121380/cpa-rust-gateway/issues/57) | OPEN | 现有渠道和全范围收口义务保留，不用局部兼容改动关闭总项 |

已核验的原生阻塞：`#59/#60 → #61 → #62/#63`，`#63 → #64/#65`，`#62/#64/#65 → #66 → #67`。
#66 不要求先通过 #67 的真实 Provider 验收，二者不存在相互等待的要求。

**历史规格与工单同步（2026-10-24）：** 已修订 #9、#39–#50、#57、#58、#61–#67 共22张开放票，
纳入后端方向、ADR-0125/0126请求兼容及ADR-0127计数策略。#64的原始Claude阻断和旧effort预拒绝按历史受测源码解释，
当前行为与后续重验要求分别列出；原source、214项验收及勾选、依赖和资格边界保留。
当时的规格发布不新增运行证据；10月25日优化票已有本页所列共同验证，当前原版客户端和真实服务验证义务仍未完成。

[当前产品规格 #58](https://github.com/Ricardo121380/cpa-rust-gateway/issues/58)统一列出8张优化票；
#61–#67和#68–#75已关联为其15个原生子票。#9的既有48个子票关系保持，父子关系不等于阻塞。

## 5. 下一项与后续顺序

**限定 CommandCode 渠道已完成生产部署和现场验收。** 日常使用可在实际客户端配置正式地址及各自的 Key。管理页面可从正式域名首页登录，在版本栏选择生效版本。程序身份、旧图保留、最终备份、回退方式和各客户端限制见[生产启用记录](reports/commandcode-production-20261104.md)。

若目标是替换旧 CPA，下一阶段按[全量替代手册](p12-rollout-runbook.md)盘点并迁移其他客户端，完成入口回退/恢复及 72 小时、至少 1,250 个成功样本的观察。若目标是交付原 Grok Build 首版，继续下列工单。生产运行时另有三个旧绑定报告过期，使用相应渠道前应按账号核对。

#62已取得有效EOF现场，后续沿原生Codex watcher/FSEvents路径定位与修复。
#61/#63固定服务依据仍待补齐，随后按实际准入增量补#65并固定#66交付候选，真实验收按#67另行执行。

[#65核对](reports/cpar-65-recovery-delta-20261029.md)已确认schema42三namespace同库恢复存在，C4/M4双版本另有524项记录；不把这些计数相加，也不把全组合单次记录列为新增关闭门槛。#62原工作树继续独立处理尾项；共同状态更新由协调会话负责。本轮未push，GitHub最新结果仅准备本地稿。

### 历史批次记录（下述状态均属于原执行时点）

**#70 独立本地交付完成。** 从共同开发起点 `7c16070bb66f7f3008022f7870b5d1f96b63f167`，分支 `feature/70-routing-build-affinity` 的最终动态受测代码 `731c318320ae6f9df69cc77a708ea67c468a2695` 已通过 Full44/44、Rust1738/0/23、显式备份7/7和双轴审查；[逐项验收及固定身份](reports/issue-70-routing-build-affinity-20261025.md)。此独立结果不改写下面第二批共同基线的历史回执；远端保持OPEN，没有push/合并/部署。#71并行分支与本票独立占用不同schema41，后续共同集成必须协调唯一迁移顺序，禁止按相同版本号交换数据库。

**第二批本地集成完成：#69/#73/#75已进入同一共同开发基线。**
[第二批记录](reports/wave2-integration-20261025.md)：受测代码6165a9f1；Full44/44、Rust1726/0/23，
联合schema40容量/恢复198/198，#72正式进程517/517，#74正式进程21/21，显式备份专项7/7。
本地完成不等于远端关闭；三票本轮读取仍OPEN、无评论、未分配。
#70/#71已从该批最终基线7c16070b建立独立worktree。#71的本地受限实现和验证已完成：
[交付报告](reports/issue-71-request-rules-upstream-headers-20261025.md)，受测2dc8c87c；Full44/44、Rust1733/0/23、备份专项7/7。
#70工作区保持独立，本票不代替其验收，也没有合入共同基线。两票独立采用不同的migration0041/schema41；
共享集成必须先统一迁移链，不能交换两种schema41库/备份。模型控制、价格身份、权限和精确续接边界保留。

上一批#68/#72/#74及安全修复的84fbfbf7是本批祖先，原Full44/44、Rust1695/0/21、
schema38→39及[原集成报告](reports/parallel-integration-20261025.md)按原身份保留。
下方effort/Tokio/#68及各独立分支结果均是历史，不代替本批结果。

**已完成本地实现：对齐 CPA v8 的 Messages effort 提取和优先级。**

| 项目 | 当前结果 |
|---|---|
| 用户行为 | 独立 output_config.effort、enabled 无预算均保留显式强度；disabled 和正预算优先 |
| Go 来源 | [extractClaudeConfig](https://github.com/router-for-me/CLIProxyAPI/blob/d946c4fba6fc9a5cfbca1f3d85184d62ad2fb683/internal/thinking/apply.go#L740) |
| Rust 实现 | [compatibility::thinking](../crates/gateway-router/src/protocol_transform/compatibility.rs)；沿用现有解析、路由和 builder |
| 行为决定 | [ADR-0126](adr/ADR-0126-cpa-v8-messages-effort.md)限定修订 ADR-0125；enabled 无有效 effort 两目标均为 auto |
| 本地验证 | 路由回归 9/9；公共 JSON/SSE 40 个跨协议和 10 个 native 正向请求、12 个零新增发送负例通过；完整门禁结果及源码身份见[实施记录](reports/cpa-v8-messages-effort-20261024.md) |
| 剩余边界 | 未新增模型专用 clamp；0/-1 预算和 malformed controls 仍拒绝；实际客户端、固定服务、发布另验 |

**质量门禁修复（2026-10-24）：** Tokio 最低版本与锁文件已更新为1.53.3，
RUSTSEC-2026-0386 阻碍已通过实际升级消除；cargo deny通过，独立 audit无漏洞或警告。
当前源码加依赖增量的完整门禁 **PASS 44/44**，Rust测试1671通过、0失败、21忽略；
源码绑定与结果见[安全维护记录](reports/tokio-security-fix-20261024.md)。
[effort 实施记录](reports/cpa-v8-messages-effort-20261024.md)保留原始 FAIL 和原受测源码，不改写历史结果。

**Messages count_tokens 已完成 #68 本地实现与生产装配。**
工作分支 `codex/68-count-tokens`，共同基线 `444558a8de930f5f1febd5a40ec5bdbbc30a15fb`；
具体受测源码、门禁与审查见[本地实施记录](reports/issue-68-count-tokens-20261025.md)。
本票本地行为验收通过；44 项门禁已执行，42 通过、2 项供应链检查因继承的
`crypto-bigint 0.5.5` / `RUSTSEC-2026-0387` 失败，同一问题已在共同基线复现；未添加忽略规则。
随后在同工作区独立完成 Grok P256 依赖链安全维护，锁定 `crypto-bigint 0.7.8`，
完整门禁 **PASS 44/44**，Rust测试1683通过、0失败、21忽略。
修复范围、受测源码及重复依赖评估见[安全维护记录](reports/crypto-bigint-security-fix-20261025-issue68.md)；
原 #68 实施记录及原始失败日志保留，不追溯改写历史结果。
上述为 #68 原分支历史；三票首次共同验证见[历史集成记录](reports/parallel-integration-20261025.md)。当前八票已进入schema42共同候选并在GitHub关闭。
当前第一方与估算输入限制见[计数支持范围](support/messages-count-tokens.md)。
实际客户端若依赖此能力，仍需在 #64 或对应渠道票复验；不替代三客户端和固定服务资格。
其中兼容控制、普通亲和与路由配置已由后续优化票实现；客户端新结果已汇总，当前下一项是Codex尾项及固定Build资格。
高级工具的生产资格与固定服务证据继续按各自条件推进。
2026-11-05 的后继选择已明确启动 Gemini / Antigravity / Devin 和 EXP-01–13；多模态明确后置。插件、Home 等未选内容保持原边界。

**八张优化票的历史交付索引（当前已全部进入共同schema42候选）：**

| 工单 | 交付目标 | 优先级 |
|---|---|---|
| [#68](https://github.com/Ricardo121380/cpa-rust-gateway/issues/68) | Messages 计数：上游计数与明确标识的本地估算 | P0 |
| [#69](https://github.com/Ricardo121380/cpa-rust-gateway/issues/69) | CPA 请求控制与模型命名兼容 | P0/P1 |
| [#70](https://github.com/Ricardo121380/cpa-rust-gateway/issues/70) | 生产路由策略与 Build 会话亲和；[独立本地实现/Full/审查](reports/issue-70-routing-build-affinity-20261025.md)完成；本轮schema42共同集成通过，远端已CLOSED | P1 |
| [#71](https://github.com/Ricardo121380/cpa-rust-gateway/issues/71) | CPA 请求规则与自定义上游 headers | P1 |
| [#72](https://github.com/Ricardo121380/cpa-rust-gateway/issues/72) | Token 与费用的统一查询及快照导出；本地实现与证据见 [实施记录](reports/issue-72-usage-query-export-20261025.md)，独立安全升级后本地 Full 已通过；共同候选已复验，远端已CLOSED | P1 |
| [#73](https://github.com/Ricardo121380/cpa-rust-gateway/issues/73) | 价格获取、审阅与版本化应用；已纳入[第二批本地集成](reports/wave2-integration-20261025.md)，原分支记录保留 | P1 |
| [#74](https://github.com/Ricardo121380/cpa-rust-gateway/issues/74) | 配额观察的历史与重置窗口查询 | P1 |
| [#75](https://github.com/Ricardo121380/cpa-rust-gateway/issues/75) | 大历史查询与加密备份恢复的容量闭环；已纳入[第二批集成](reports/wave2-integration-20261025.md)，以下为原 #75 独立分支历史：已实现 [ADR-0132](adr/ADR-0132-bounded-disk-backed-backup.md) 的 v2 磁盘分块备份、128 MiB 明文上限与管理恢复；[本轮本地验收](reports/issue-75-history-backup-capacity-20261025.md)：新进程86/86、Full44/44；1699 passed / 0 failed / 22 ignored，约94MiB合成数据；真实Provider/客户端/发布独立验收 | P1 |

2026-10-25同步后8张票均为CLOSED，ready-for-agent已移除；75项原AC保留并勾选。票间没有新增阻塞边；请求控制→模型命名和统计查询→导出已按票内顺序完成。
#69的请求控制保留P0、模型命名保留P1；合并不增加首版门槛。八票及安全后继均在单一feature分支；共同验证单独记录，不复用原分支PASS。

已接受的 native-v1 方向及原 N1–N4、Kiro cap、Grok Web 多轮/能力、#9/#47/#57 的剩余承诺保留。
具体历史范围见[归档路线图](reports/engineering-roadmap-20261018.md)及原工单；本次没有取消这些目标，
也没有重新使用历史真实请求预算。

## 6. 如何保持同步

每次相关实现或资格变化，只更新本页受影响的功能行和下一项，引用代码及有准确源码身份的证据；
README、AGENTS、文档索引保持短入口，不再复制一整份动态进度。

- **实现变化**：同时核对注册、生产装配和能力限制；库或测试存在不算已接入。
- **证据变化**：记录候选/source、客户端/环境和适用范围。历史报告保持原日期、失败、计数和身份。
- **上游变化**：显式更新本页固定版本，列出实际行为差异；旧实现来源和差分样例分别保留。
- **工单变化**：需要最新状态时读取 GitHub；没有远端写入时明确记录待同步，不把本地表当关闭工单。
- **范围变化**：已接受 ADR/契约按正式后继流程调整；旧选型“待定”不否定后续明确决定，也不授权顺手加功能。

## 7. 文档分工

| 文档 | 负责内容 |
|---|---|
| 本页 | 当前基线、功能实现/接线、阻塞、下一项 |
| [后端架构](03-target-architecture-draft.md) | Go/Rust 模块对应和修改入口 |
| [候选支持清单](support/first-release-candidates.md) | 客户端、固定服务、binary/OCI 与真实验收的证据身份 |
| [CPA v8 对照报告](reports/cpa-v8-functional-comparison-20261023.md) | 日期固定的详细调查与出处 |
| [历史路线图](reports/engineering-roadmap-20261018.md) | 10 月 18 日原目标/访谈/工作卡，含仍保留的扩展义务 |
| [旧参考基线](00-reference-baseline.md)、[选型矩阵](01-feature-selection-matrix.md)、[P0–P13 计划](06-development-plan.md) | 原版本、需求 ID、阶段与决定；不作为当前实现状态表 |
| [Traceability](traceability.md)、ADR、contracts | 需求—决策—实现—证据关系及适用约束 |
| reports/assets | 固定时间与源码的证据，按原身份读取 |

10 月 23 日入口整理保留为文档历史；10 月 24 日 effort 代码与契约变化已按 ADR-0126 登记。
本轮没有修改 AGENTS/CLAUDE，也没有改写旧失败、原请求计数或已保存的测试源码身份。

10月29日共同基线的历史身份见[当日收敛记录](reports/client-baseline-convergence-20261029.md)；最新本地/staging来源以本页顶部及[11月4日记录](reports/management-read-concurrency-20261104.md)为准。原生产程序的完整门禁与恢复证据继续属于[第三批集成记录](reports/wave3-integration-20261025.md)。7c16070b、84fbfbf7及444558a8保留为历史祖先，不是重置或重新实现指令。

## 2026-10-25 #69 请求控制 P0 / 模型命名 P1

从已验证集成基线 `84fbfbf778b582f746c1cafe31a2ce58962e8f77` 独立实施。
P0 先提交 `551961c0`，随后 P1 复用同一规范化和 #68 计数解析。最终受测源码
`46c2807eacb4390ad7500bba5613414ddc07a365`：Full44/44，Rust1719通过/0失败/21忽略；
公共JSON/SSE/name/count、发布/回滚、旧payload均纳入。独立Standards/Spec发现已修复并有回归。
[行为与资格边界](support/cpa-request-controls-model-names.md)、[ADR-0130](adr/ADR-0130-cpa-request-controls-model-names.md)、
[实施记录](reports/issue-69-controls-model-names-20261025.md)给出真实源码绑定及最终结果。
本页前述 10 月 24 日 effort 的 0/-1 拒绝和无模型 clamp 是历史原受测范围；本票限定后继见新矩阵。
不把本地实现、GitHub 关闭、真实客户端/Provider、固定服务与 release 资格混同。
