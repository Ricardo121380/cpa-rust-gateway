**CPAR 功能扩展调研 · CPA、grok2api、sub2api 最新源码对照**

2026-11-05，Asia/Shanghai。

最适合启动的工作是渠道接入闭环、兼容厂商预设和 Gemini API。随后可按使用需求推进 Vertex／Bedrock、图片与视觉输入、原生 Responses WebSocket、每 Key 配额限制。现有 Codex、Claude、Kimi、Kiro、Grok 应按具体能力补齐。上述为调查时的建议。用户后续选择已登记到[开发范围](../support/provider-expansion-plan.md)；实现状态按该清单和当前路线图读取，未远端发布新工单。

**本次读取的版本**

以下三个源码快照取自此前项目参考清单中的原仓库。2026-11-05 11:19:45 CST 再次执行远端 main 查询，均与本地快照一致。“最新”指这个查询时点的默认分支，发布版支持范围需另按 release 评估。

| 项目 | 源码提交 | 提交时间 CST | 本次主要读取范围 |
|---|---|---|---|
| CPA／router-for-me/CLIProxyAPI | `62c58a7480f3544d8cf08e7f3aadb1a1192a8949` | 11-05 10:40 | executor 注册、认证、公共路由、模型目录、thinking、WS／Realtime |
| chenyme/grok2api | `e2fd7ab481a30a1965bb61395d437154cf247c92` | 10-22 11:13 | 三渠道注册、媒体、Web 协议、账号转换、额度与任务 |
| Wei-Shaw/sub2api | `8e92c892b47f3f934f18ce63da4c4dcb75f0b6bd` | 11-05 09:34 | 网关路由、Provider profiles、OAuth、Vertex／Bedrock、缓存、预算、账号管理 |
| CPAR 当前工作树 | `b9142497e3fd2b095fb03ed0fec696b176e9e8eb` 加当前未提交改动 | 本次磁盘读取 | runtime 注册与能力、Provider、控制／存储／管理接口、控制台 |

CPAR 对照目录为 `/Volumes/Asgard/Agentprojects/CPA-Rust/worktrees/cpar-parallel-70-71-integration-20261025`。上轮迁出的 Responses 解码测试已经纳入当前读取。上游快照和查询清单保存在[本轮源码清单](/Volumes/Asgard/Agentprojects/CPA-Rust/maintenance/2026-11-05-upstream-features-6PwVZT/source-manifest.json)。三个上游工作树均干净。本次做了路由→实现分支→注册装配的静态核验，并抽查对应测试定义，未执行这些项目的测试或使用真实账号调用上游。仓库当前固定的 CPA v8.0.40 移植基线仍由原 ADR 和路线图管理，本报告记录新的调研候选。

**三个项目分别能提供什么**

| 项目 | 适合参考的模块 | 本次看到的关键事实 |
|---|---|---|
| CPA | 原生渠道、认证、协议转换、thinking／history、WS | 核心注册包含 Gemini、Gemini Interactions、Vertex、AI Studio relay、Antigravity、Codex、Claude、Kimi、xAI、Devin、Meta、OpenAI-compatible。旧渠道介绍需要重新按实际注册核对。[执行器注册](https://github.com/router-for-me/CLIProxyAPI/blob/62c58a7480f3544d8cf08e7f3aadb1a1192a8949/sdk/cliproxy/service_executors.go#L210) |
| grok2api | Grok Web／Build／Console 的完整业务能力 | 三种 Provider 独立注册。图片、视频、音频、Web 会话、账号额度已有具体实现，媒体能力因渠道而异。[注册](https://github.com/chenyme/grok2api/blob/e2fd7ab481a30a1965bb61395d437154cf247c92/backend/internal/app/application.go#L210) · [公共路由](https://github.com/chenyme/grok2api/blob/e2fd7ab481a30a1965bb61395d437154cf247c92/backend/internal/transport/http/inference/handler.go#L87) |
| sub2api | 厂商接入预设、Google／AWS 渠道、账号操作、配额治理与自助服务 | 原生平台和兼容 API 厂商共存；按入站协议或模型选择上游端点。预算、订阅、用户门户是独立于转发协议的功能。[平台清单](https://github.com/Wei-Shaw/sub2api/blob/8e92c892b47f3f934f18ce63da4c4dcb75f0b6bd/backend/internal/domain/platforms.go#L37) · [Provider profiles](https://github.com/Wei-Shaw/sub2api/blob/8e92c892b47f3f934f18ce63da4c4dcb75f0b6bd/backend/internal/service/provider_profile.go#L90) |

CPA 当前的 Gemini CLI 文件凭据会转交插件解析，插件未处理时直接忽略。Qwen、iFlow、GitHub Copilot 在本次核心 executor／auth／配置检索范围内没有专用实现。因此这三类订阅渠道列为后续专项调研；Gemini CLI 可参考 sub2api 的 Code Assist／Google One OAuth 实现，CPA 插件仓库需要另行读取。OpenAI-compatible 地址能够接入某厂商 API，与接入该厂商订阅账号是不同的交付项。[CPA 插件边界](https://github.com/router-for-me/CLIProxyAPI/blob/62c58a7480f3544d8cf08e7f3aadb1a1192a8949/internal/watcher/synthesizer/file.go#L109) · [sub2api Gemini OAuth](https://github.com/Wei-Shaw/sub2api/blob/8e92c892b47f3f934f18ce63da4c4dcb75f0b6bd/backend/internal/service/gemini_oauth_service.go#L125)

**CPAR 已有的复用基础**

当前运行时实际绑定八种 adapter，包括通用 Chat、Responses、Messages，Grok Build／Console／Official／Web，以及 Kiro。Codex、Claude、Kimi OAuth 通过相应现有模块管理。注册表、能力声明与实际启动分支都已存在。新增相同协议、相同鉴权形态的厂商，首先复用这些模块。[实际工厂](../../apps/gateway/src/runtime.rs#L2372) · [闭合 API format](../../crates/gateway-protocol/src/api_format.rs#L20)

| 能力 | CPAR 当前事实 | 后续工作含义 |
|---|---|---|
| 三种文本协议、SSE、工具调用、计数 | 已实现并接入；高级历史和工具有具体渠道限制 | 针对缺失的原生字段和使用场景扩展 |
| 多账号、权限组、路由、健康、配额 eligibility | 已有 RR／WRR／fill-first、重试、账号租约和运行态检查 | 新渠道提供自己的认证、额度观测和错误映射 |
| 用量、账本、价格、导出、配额历史、加密备份 | 已有正式代码和管理入口 | 复用现有数据，再补用户体验或准入执行 |
| Responses 入站 WebSocket | GET `/v1/responses` 已注册；当前普通出站采用 HTTP／SSE | 新增上游原生 WS 的连接和会话生命周期 |
| 图片理解／视觉输入 | 生产 adapter 能力表均未授予 Vision | 需要协议、Provider、运行时能力与实际调用一起闭环 |
| 图片／视频／语音生成 | 当前公共路由没有对应端点，管理存储没有媒体任务模型 | 属于新功能模块，需要自己的输入、产物和生命周期 |
| 账号接入 UI | 已有授权和单条导入；端点／绑定页仍有 API／CLI 操作提示 | 完成创建、绑定、发现、开放模型和发布的连贯流程 |

来源包括[公共路由](../../crates/gateway-http-actix/src/lib.rs#L1062)、[能力表](../../apps/gateway/src/runtime.rs#L579)、[账号调度](../../crates/gateway-router/src/credential_scheduler.rs#L562)、[接入页](../../web/console/src/features/onboarding/Onboarding.tsx#L25)、[绑定页面](../../web/console/src/features/upstreams/Upstreams.tsx#L62)。当前生产 CommandCode 资格沿用[已有部署记录](/Volumes/Asgard/Agentprojects/CPA-Rust/worktrees/cpar-parallel-70-71-integration-20261025/docs/reports/commandcode-production-20261104.md)，本轮没有重新验证线上状态。

**可以较快增加的渠道预设**

这些项目适合先做配置模板、鉴权与路径差异、模型发现及测试向导。通用协议代码能否满足具体能力仍需逐厂商验证。下表的协议事实来自 sub2api 当前 profiles，其端点配置应在实施时用目标账号核实。

| 供应商／渠道 | 上游参考中的接入方式 | CPAR 最小增量 | 建议 |
|---|---|---|---|
| DeepSeek 直接 API | Chat／Messages／Responses profile；Responses 有独立 path | 建立直接 API 预设、模型映射和调用验证；与目前通过 CommandCode 访问 DeepSeek 分列 | 第一批 |
| 智谱 GLM，按量／Coding | Chat 与 Messages 两类地址，未登记原生 Responses | 两种套餐预设、对应 endpoint 和工具／thinking 验证 | 第一批 |
| MiniMax，按量／Coding | 同一厂商有多个协议入口与套餐身份 | 复用兼容 adapter，补套餐标识、模型选择和调用验证 | 第一批 |
| Kimi API／Kimi Coding API Key | 按量、Coding 及各自协议地址 | 与现有 Kimi OAuth 分开配置；补原生 Messages 路径和模型发现 | 第一批 |
| OpenCode Go／Zen | 按模型选择 Chat／Messages／Responses | 厂商预设＋模型到现有 Endpoint 的明确映射 | 第二批 |
| Cline、TypeSafe／Jev | Cline 为 Chat profile；进一步核对确认 TypeSafe 使用专用 System One，不是 Messages | Cline 可复用 Chat；TypeSafe 需要独立协议/校验/转发，不能只填 Messages 地址 | 第二批 |
| CommandCode 扩展 | 已有当前生产配置；上游参考另有按模型选协议的规则 | 根据实际可用模型扩充现有 endpoint 和公开模型；复用已有真实客户端证据的适用范围 | 按需增量 |
| OpenRouter／其他兼容聚合器 | CPA 提供通用 OpenAI-compatible 执行器 | 复用自定义 Base URL／Key 能力，先给可检查的配置模板 | 按需增量 |

来源为[sub2api 平台清单](https://github.com/Wei-Shaw/sub2api/blob/8e92c892b47f3f934f18ce63da4c4dcb75f0b6bd/backend/internal/domain/platforms.go#L37)、[协议与套餐 profile](https://github.com/Wei-Shaw/sub2api/blob/8e92c892b47f3f934f18ce63da4c4dcb75f0b6bd/backend/internal/service/provider_profile.go#L90)、[CPA 兼容执行器](https://github.com/router-for-me/CLIProxyAPI/blob/62c58a7480f3544d8cf08e7f3aadb1a1192a8949/internal/runtime/executor/openai_compat_executor.go#L103)。这类预设应在一处声明，再由管理 API 提供给 UI，避免前后端分别硬编码地址和协议。能用现有端点配置表达的部分沿用该配置；真正独有的签名、转换或错误处理进入对应 Provider 实现。

**需要新增原生实现的渠道**

| 渠道 | 已核实的上游实现 | CPAR 模块落点与首个可交付范围 | 相对成本与顺序 |
|---|---|---|---|
| Gemini API／AI Studio API Key | CPA Gemini executor 有 generateContent、SSE、countTokens；sub2api 有原生 Gemini handler | 建议新增 Gemini codec 与 provider 模块，接现有 registry。首批 API Key、文本、JSON/SSE、工具两轮、用量；其后扩展图片和原生 `/v1beta` 入口 | 中，优先原生新渠道 |
| Gemini Code Assist／Google One OAuth | sub2api Gemini OAuth 按 Code Assist／Google One／AI Studio 分支处理 | 复用上一行 codec，增加授权、project、refresh、账号额度与管理接入 | 中高，接在 Gemini API 后 |
| Vertex AI 的 Gemini | CPA Vertex executor 有 API key／Service Account 分支，含 region、project、模型路径 | 复用 Gemini codec，专用 Google Service Account token 和端点构造；先一种认证与一个区域 | 中高，企业渠道候选 |
| Vertex AI 的 Claude | sub2api Anthropic Vertex 使用 Service Account | 复用 Anthropic codec，专用 Google token、模型路径及错误转换 | 中高，独立于 Gemini Vertex 验收 |
| AWS Bedrock 的 Claude | sub2api 实际分派到 Bedrock API Key 或 SigV4，再进行流解码 | 独立 Bedrock adapter，复用 Anthropic 语义，处理 region、model ID、SigV4／临时凭据和 EventStream | 高，有 AWS 账号需求时优先 |
| Antigravity | CPA 内置 Google OAuth／project 及 generateContent 家族调用；sub2api 有独立 forward | 复用 Google 协议基础，保留其独有模型目录、token、quota、thinking 与会话规则 | 高，Google 基础后 |
| Meta／Muse | CPA 内置 device OAuth、mint API key 和 Responses 执行 | 复用 Responses codec，新增授权／按需更新凭据、模型目录与独立渠道身份 | 中高，专项候选 |
| Devin | CPA 内置 OAuth/session、Interactions 中间表示、protobuf 和 Connect envelope | 独立 provider，处理二进制流、模型 UID、session/cascade 与工具映射 | 高，后置 |
| AI Studio browser relay | CPA AIStudioExecutor 依赖已连接 WebSocket relay session | 专用 relay 会话管理与传输；和 AI Studio API Key 分列 | 高，后置 |

可直接定位的源码为[Gemini](https://github.com/router-for-me/CLIProxyAPI/blob/62c58a7480f3544d8cf08e7f3aadb1a1192a8949/internal/runtime/executor/gemini_executor.go#L82)、[Gemini OAuth](https://github.com/Wei-Shaw/sub2api/blob/8e92c892b47f3f934f18ce63da4c4dcb75f0b6bd/backend/internal/service/gemini_oauth_service.go#L125)、[Vertex](https://github.com/router-for-me/CLIProxyAPI/blob/62c58a7480f3544d8cf08e7f3aadb1a1192a8949/internal/runtime/executor/gemini_vertex_executor.go#L239)、[Anthropic Vertex](https://github.com/Wei-Shaw/sub2api/blob/8e92c892b47f3f934f18ce63da4c4dcb75f0b6bd/backend/internal/service/vertex_service_account.go#L62)、[Bedrock](https://github.com/Wei-Shaw/sub2api/blob/8e92c892b47f3f934f18ce63da4c4dcb75f0b6bd/backend/internal/service/gateway_bedrock.go#L103)、[Antigravity](https://github.com/router-for-me/CLIProxyAPI/blob/62c58a7480f3544d8cf08e7f3aadb1a1192a8949/internal/runtime/executor/antigravity_executor.go#L34)、[Meta](https://github.com/router-for-me/CLIProxyAPI/blob/62c58a7480f3544d8cf08e7f3aadb1a1192a8949/sdk/auth/meta.go#L37)、[Devin](https://github.com/router-for-me/CLIProxyAPI/blob/62c58a7480f3544d8cf08e7f3aadb1a1192a8949/internal/runtime/executor/devin_executor.go#L397)、[AI Studio relay](https://github.com/router-for-me/CLIProxyAPI/blob/62c58a7480f3544d8cf08e7f3aadb1a1192a8949/internal/runtime/executor/aistudio_executor.go#L64)。上述成本是源码结构判断，实际账号、可用模型和地区条件本轮尚未验证。

**现有渠道值得补的功能**

| 功能包 | CPAR 的具体差额 | 参考与最小交付 |
|---|---|---|
| Kimi 原生三协议、双域和额度展示 | 已有 OAuth、设备身份和 Chat／Responses；管理 prepare-target 固定 api.kimi.com/coding。前端额度组件只读取 live_quota，后端 Kimi 分支把信息放在 kimi 字段 | 先统一 quota 展示，再按 CPA 的 Messages／Responses／Chat 分派补支持矩阵；`.ai`／`.com` 保持各自授权身份。[CPA Kimi](https://github.com/router-for-me/CLIProxyAPI/blob/62c58a7480f3544d8cf08e7f3aadb1a1192a8949/internal/runtime/executor/kimi_executor.go#L103) · [CPAR metadata](../../crates/gateway-http-actix/src/management_resources.rs#L7240) · [CPAR UI](../../web/console/src/features/accounts/quota.tsx#L34) |
| Claude thinking／工具历史继续兼容 | 已有 effort／预算转换；默认 thinking 历史跨协议范围仍有限 | 选择一个实际目标渠道补齐多轮、签名或不透明 reasoning 的归属、恢复与失败路径。CPA replay 用于行为参考，按真实报文决定最小差额。[CPA reasoning](https://github.com/router-for-me/CLIProxyAPI/blob/62c58a7480f3544d8cf08e7f3aadb1a1192a8949/internal/runtime/executor/codex_executor_reasoning.go#L48) · [CPAR 现有校验](../../crates/gateway-router/src/protocol_transform.rs#L941) |
| 原生 Codex／xAI Responses WS | CPAR 已有下游 WS，普通上游仍为 HTTP/SSE | 先 Codex 单渠道实现连接复用、中断、账号绑定、有限重连及用量去重，再按需求加 xAI。断线恢复的可重放条件须逐项规定。[CPA auto executor](https://github.com/router-for-me/CLIProxyAPI/blob/62c58a7480f3544d8cf08e7f3aadb1a1192a8949/internal/runtime/executor/codex_websockets_executor.go#L74) · [sub2api resolver](https://github.com/Wei-Shaw/sub2api/blob/8e92c892b47f3f934f18ce63da4c4dcb75f0b6bd/backend/internal/service/openai_ws_protocol_resolver.go#L38) |
| Grok Web 新会话传输／工具／附件 | CPAR Web 运行时只授予文本流式和存储续接相关能力 | grok2api 已使用 MGW WS，含附件、搜索引用、工具桥接。先更新会话与续轮，再独立开放明确标识的工具模拟及附件。[Web gateway](https://github.com/chenyme/grok2api/blob/e2fd7ab481a30a1965bb61395d437154cf247c92/backend/internal/infra/provider/web/gateway.go#L64) · [工具桥接](https://github.com/chenyme/grok2api/blob/e2fd7ab481a30a1965bb61395d437154cf247c92/backend/internal/infra/provider/web/tools.go#L75) |
| Grok Build 高级工具、搜索与 compaction | codec、历史和受控测试已有，生产部分高级字段仍受资格限制 | 按工具种类完成声明→调用→结果→下一轮，区分上游原生工具和 function 包装／模拟。grok2api 的 compaction 包含网关 summary 与加密 capsule。[Build 工具分派](https://github.com/chenyme/grok2api/blob/e2fd7ab481a30a1965bb61395d437154cf247c92/backend/internal/infra/provider/cli/responses_tool_declarations.go#L256) · [compaction](https://github.com/chenyme/grok2api/blob/e2fd7ab481a30a1965bb61395d437154cf247c92/backend/internal/infra/provider/cli/responses_compaction.go#L29) |
| Grok Console 额度、模型与账户操作 | 现有专用 adapter／SSO 账号可复用 | 比对当前 WorkOS usage-status 数据源、DPoP 与 apiKeyId 缓存；增加有来源和时间的额度观测。Web→Console 同步是复制 SSO 种子，后续仍需验证；Web→Build 涉及实际授权动作。[Console quota](https://github.com/chenyme/grok2api/blob/e2fd7ab481a30a1965bb61395d437154cf247c92/backend/internal/infra/provider/console/quota.go#L48) · [Web→Build](https://github.com/chenyme/grok2api/blob/e2fd7ab481a30a1965bb61395d437154cf247c92/backend/internal/infra/provider/web/sso_build.go#L46) |

其中 Kimi 配额字段不一致已经由本轮源码交叉检查确认；本报告只登记该缺口。Claude 历史与 Grok Build 的运行结果沿用各自已有报告范围，本轮没有重新复现。Grok 的 Web、Console、Build 和官方 API 继续作为不同渠道管理。

**可以独立开发的产品功能**

| 功能 | 现有基础和差额 | 最小工程落点 | 优先级 |
|---|---|---|---|
| 完整渠道接入向导 | 后端已能建 upstream／endpoint、prepare-target、授权、创建 binding、测试和发现；UI 仍要求 API／CLI 完成部分操作 | 用现有 API 串起选厂商、凭据、端点、绑定、发现、公开模型、权限和发布。已有 binding 目前仅 list/create，编辑／解绑需补 mutation/store/HTTP | 第一批 |
| 批量账号导入与预检 | 已有单条导入、部分格式导出和导入回执 | 在现有管理模块增加逐条预检、重复识别、部分失败结果与幂等重试；UI 展示哪些成功、哪些需处理 | 第二批 |
| 统一配额和健康页面 | 已有上游额度观测、history、eligibility、runtime 状态 | 补 Kimi 字段映射、配额历史 UI、来源／新鲜度／恢复窗口，复用已有数据 | 第一批 |
| 每 Key／Group 的 RPM、并发和金额上限 | 现有 Key 只有权限组、状态、到期；group limits 未进入编译后准入。账本已有事后计费 | Key／Group 配置→store→snapshot→准入。RPM／并发先行；金额需另定义窗口、在途成本、未知费用、结算与重启恢复。TPM 需明确估计／预留语义 | 第二批 |
| 通用会话亲和与缓存观测 | Build 已有持久 affinity、版本与账号约束；其他渠道可利用 scheduler preference 挂点 | 一次扩展一个 Provider，保留健康、配额、权限判断；展示真实 cache Usage 和亲和切换原因 | 第二批 |
| 视觉输入 | 当前 production Vision 为关闭 | 选一个确定支持的渠道，打通图片格式、大小、URL 获取约束、协议转码、用量与工具续轮，再授予能力 | 第二批 |
| 图片生成和编辑 | CPAR 还缺公共 image 服务路径 | 先一个稳定渠道的同步生成／编辑，复用账号、路由、鉴权，单独定义图片结果和计费单位；流式预览后补 | 第二批 |
| 视频生成／查询／下载 | CPAR 缺持久媒体 job 和产物生命周期 | 新增任务状态、账号归属、上游 request ID、轮询恢复、产物引用、下载权限与清理；Console 编辑／延长作为后续增量 | 第三批 |
| TTS／STT | grok2api Console 已有 TTS／STT 及 OpenAI 音频适配 | 先短音频同步接口，再支持流式 STT；音频格式、时长和费用单独计量 | 第三批 |
| Realtime／语音会话 | 上游项目已有部分 WebRTC／WS 能力 | 在音频、会话归属和长连接基础上实现一个明确能力集合 | 后置 |
| Gemini 显式上下文缓存 | sub2api 已有 cachedContents CRUD、owner 绑定、TTL、恢复与存储计费 | 在 Gemini API／Vertex 可调用后增加独立资源。cache ID 必须指向创建它的账号和上游 | Google 第二阶段 |
| 自助 Key 与用量门户 | CPAR 目前是单管理员登录＋推理权限组 | 增加用户身份和最小只读／Key 权限，复用按 Key 过滤的 Usage。订阅、兑换、充值、支付分别按产品需求决策 | 多人使用时推进 |
| 外部可观测性接线 | 已有事件、指标、Prometheus、OTel 接口；外部 OTel exporter 尚未装配 | 选实际观测目标接线，利用已有指标做失败率、额度和队列告警 | 按运维需求 |

产品差额的本地出处为[Key 输入](../../crates/gateway-control/src/management_mutation_service.rs#L443)、[编译后的 Group](../../crates/gateway-control/src/route_compiler.rs#L589)、[绑定创建](../../crates/gateway-control/src/management_mutation_service.rs#L1898)、[管理配额历史](../../crates/gateway-http-actix/src/management_resources.rs#L2751)、[单管理员模型](../../crates/gateway-store/src/admin_login.rs#L31)。上游参考为[sub2api 预算准入](https://github.com/Wei-Shaw/sub2api/blob/8e92c892b47f3f934f18ce63da4c4dcb75f0b6bd/backend/internal/service/billing_cache_service.go#L744)、[会话选择](https://github.com/Wei-Shaw/sub2api/blob/8e92c892b47f3f934f18ce63da4c4dcb75f0b6bd/backend/internal/service/openai_gateway_scheduling.go#L100)、[模型发现](https://github.com/Wei-Shaw/sub2api/blob/8e92c892b47f3f934f18ce63da4c4dcb75f0b6bd/backend/internal/service/upstream_models.go#L225)、[账号测试](https://github.com/Wei-Shaw/sub2api/blob/8e92c892b47f3f934f18ce63da4c4dcb75f0b6bd/backend/internal/service/account_test_service.go#L361)、[媒体作业](https://github.com/chenyme/grok2api/blob/e2fd7ab481a30a1965bb61395d437154cf247c92/backend/internal/application/gateway/video.go#L180)、[音频](https://github.com/chenyme/grok2api/blob/e2fd7ab481a30a1965bb61395d437154cf247c92/backend/internal/infra/provider/console/voice.go#L30)。

图片与语音的支持按渠道逐项登记。grok2api Web 支持图片生成／编辑和文本生视频；Console 才包含视频编辑／延长、TTS、STT、Realtime。Build 的 Responses image_generation 声明透传与独立 `/images` 服务是两个入口。视频还需要后台任务与恢复，不能按同步聊天请求的生命周期处理。[Console 能力](https://github.com/chenyme/grok2api/blob/e2fd7ab481a30a1965bb61395d437154cf247c92/backend/internal/infra/provider/console/definition.go#L11) · [Web 图片分派](https://github.com/chenyme/grok2api/blob/e2fd7ab481a30a1965bb61395d437154cf247c92/backend/internal/infra/provider/web/image.go#L280) · [视频恢复](https://github.com/chenyme/grok2api/blob/e2fd7ab481a30a1965bb61395d437154cf247c92/backend/internal/application/gateway/video.go#L365)

两个缓存功能也应独立排期。会话亲和影响请求发送到哪个账号；Gemini 显式缓存创建了有 owner、TTL 和费用的远端资源。sub2api 显式缓存只接纳官方 AI Studio API Key、自声明支持的兼容 API Key、Vertex Service Account，并排除 Vertex API Key、OAuth 等范围。[显式缓存资格](https://github.com/Wei-Shaw/sub2api/blob/8e92c892b47f3f934f18ce63da4c4dcb75f0b6bd/backend/internal/service/gemini_cached_content.go#L150)

Realtime 的候选范围应依据真实实现声明。CPA 虽注册多条相关路由，其 Codex 后端明确不支持 translation、transcription-only 和 SIP 控制。引用这些端点时必须同时携带能力限制。[CPA Realtime 限制](https://github.com/router-for-me/CLIProxyAPI/blob/62c58a7480f3544d8cf08e7f3aadb1a1192a8949/internal/client/codex/live/capabilities.go#L19)

**模块化开发方式**

复用当前单进程结构，以一次用户操作或一次上游调用为交付单位。共享部分继续由已有鉴权、路由、重试、账本和配置发布承担；渠道差异集中在 Provider、认证和 codec。具体接口签名在选定首个功能后再冻结。

| 实际差异 | 应拥有它的模块 | 示例 |
|---|---|---|
| 默认地址、协议、模型、套餐和可用接入方式 | 现有渠道目录／控制面和 UI 预设 | DeepSeek、GLM、MiniMax、Kimi API、OpenCode |
| 授权、签名、刷新和上游错误 | 对应 provider 模块、现有 credential refresh／账号管理 | Google Service Account、Bedrock SigV4、Meta device |
| 请求／流式事件语法 | 对应 protocol 模块及必要的投影 | Gemini parts、tool calls、usage、thinking |
| 可用性、配额与账号选择 | 现有 catalog、router、runtime | 每账号模型目录、sticky 与 reset window |
| 媒体任务／产物 | gateway-control、gateway-store、对应 HTTP 模块与 provider 媒体子模块 | queued/running/completed/failed、request ID、下载引用 |
| 接入引导、配额页面与批量操作 | web/console，调用既有和少量新增管理接口 | 创建端点、绑定、发布、逐项导入结果 |

Gemini 的协议差异足以形成独立 codec／provider 模块，可按现有 crate 命名惯例组织。Vertex Gemini 能复用其中编解码，认证和端点保留专用实现。Bedrock 的签名与二进制流由专用 adapter 拥有。现有 Kiro 的 EventStream 经验可以复查，具体帧格式仍按 Bedrock 源码验证。媒体接口按操作新增，只有出现两个可复用实现时才提取共有接口。[当前架构](/Volumes/Asgard/Agentprojects/CPA-Rust/worktrees/cpar-parallel-70-71-integration-20261025/docs/03-target-architecture-draft.md) · [现有 Provider 接口](../../crates/gateway-provider/src/inference.rs#L11)

**建议的实际开发顺序**

| 顺序 | 工作包 | 完成时用户能做什么 | 依赖与验收重点 |
|---|---|---|---|
| 1 | 兼容厂商预设＋渠道创建／绑定／发布闭环 | 从空配置接入一个厂商，选择模型并给客户端 Key 调用 | 可先用当前 CommandCode 验证工作流，再加 DeepSeek／GLM／MiniMax 预设；新渠道实际调用按各自账号验证 |
| 2 | Kimi 额度 UI、配额历史、批量导入 | 看懂现有账号状态并批量管理 | 复用现有 metadata/history；导入逐条结果、修订冲突和恢复 |
| 3 | Gemini API 最小原生渠道 | 使用现有客户端通过 CPAR 调 Gemini | API Key→编译／发布→JSON/SSE→工具两轮→用量；403／429、断连、取消和刷新配置 |
| 4A | Gemini OAuth／Vertex 或 Bedrock | 使用实际持有的 Google／AWS 凭据 | 按用户账号需求选择一条；与 4B 可独立推进 |
| 4B | 视觉输入＋一个图片生成渠道 | 发送图片提问、调用生成／编辑接口 | 视觉输入与图片输出分别声明能力；产物权限与计费 |
| 5A | 每 Key 限额及多用户最小自助 | 给不同客户端或使用者分配可执行上限 | 并发、重启、窗口重置、取消与未知费用 |
| 5B | Codex 原生 WS 或 Claude 历史增强 | 改善具体日常客户端工作流 | 根据实际慢点／失败样例选一个目标；相应渠道的会话归属与取消 |
| 6 | 视频／音频／Gemini 显式缓存／Meta／Devin | 获得新的工作负载和渠道 | 以使用需求选择，分别继承对应基础模块 |

如果只启动下一张开发票，建议选择第 1 项。它能立即减少当前日常接入对手工 API／CLI 的依赖，也为之后每个新 Provider 提供同一条可用的配置入口。若用户最关心新增模型来源，Gemini API 可以作为独立后端工作包与第 1 项并行，最终通过同一管理流程验收。

现有 Grok Build 正式资格及历史客户端尾项按各自支持范围继续管理；它们只约束相关 Build 功能的开放。上述兼容 API 预设、管理体验和 Gemini 新渠道可分别安排自己的支持范围。

**来源与交付范围**

CPA 和 grok2api 根许可证为 MIT。sub2api 根许可证为 LGPL-3.0，本项目已有参考政策将其限定为行为参考和独立实现。实施时按相应来源保留出处，测试样例和代码移植遵循项目既定政策。[CPA LICENSE](https://github.com/router-for-me/CLIProxyAPI/blob/62c58a7480f3544d8cf08e7f3aadb1a1192a8949/LICENSE) · [grok2api LICENSE](https://github.com/chenyme/grok2api/blob/e2fd7ab481a30a1965bb61395d437154cf247c92/LICENSE) · [sub2api LICENSE](https://github.com/Wei-Shaw/sub2api/blob/8e92c892b47f3f934f18ce63da4c4dcb75f0b6bd/LICENSE) · [CPAR 既定参考政策](../00-reference-baseline.md#L25)

本次交付为源码调研报告。比较依据是冻结源码中的实现、装配与声明，缺项结论限于已列出的 CPAR 注册／路由／控制／存储／UI 范围。没有进行上游账号资格、模型可用性、性能或生产运行验证。报告中的模块划分与开发顺序是建议，当前工作树中的功能代码和既有未提交内容均保留。
