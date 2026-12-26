# 2026-11-05 已确认的功能开发范围

来源：用户对[上游对照报告](../reports/upstream-feature-opportunities-20261105.md)的六项选择。
“已选定”表示需要交付；实现、本地验证、真实账号验证和生产启用分别记录。
本轮没有远端工单发布或生产部署。具体首批结果见[实施报告](../reports/channel-presets-onboarding-20261105.md)，第二批见[绑定与 Gemini](../reports/bindings-gemini-20261105.md)，Antigravity 授权与原生接入见[第三批报告](../reports/antigravity-20261105.md)与 [ADR-0140](../adr/ADR-0140-antigravity-google-oauth-and-native-envelope.md)。

继续复用协议 codec → Provider adapter → runtime 装配，以及现有账号、目录、调度、权限、
用量和发布模块。厂商目录只是现有资源的构造配方，不新增插件系统或持久化注册表。
新增原生协议先对照固定 CPA wire 实现，再接既有公共协议及运行时。

固定来源：CPA `62c58a7480f3544d8cf08e7f3aadb1a1192a8949`；
sub2api `8e92c892b47f3f934f18ce63da4c4dcb75f0b6bd`；
grok2api `e2fd7ab481a30a1965bb61395d437154cf247c92`。
本批 Antigravity 单独固定 CPA `585f97deac9aa57c700301221fb1a7085e1827cc`。
旧 ADR/测试保留原来源，不据此宣称整体更新为最新 CPA。

## 已选定清单

| ID | 工作 | 当前状态 | 后续完成条件 |
| --- | --- | --- | --- |
| EXP-01 | 厂商/套餐预设 | **部分实现**：十种可选配置、三种适配中条目 | DeepSeek；GLM 按量/Coding；MiniMax 按量/Coding；Kimi API/Coding Key；Cline；CommandCode；OpenRouter 已可构图。OpenCode Go/Zen 继续补会话头和模型协议分流，TypeSafe/Jev 补 System One。逐目标账号验文本、SSE、工具两轮、失败/取消，不能以模板保存成功替代调用 |
| EXP-02 | 完整接入向导 | **部分实现** | 已有空实例入口、选厂商→凭据→绑定→手填模型→权限→审阅发布。继续补模型发现结果选择、连接测试、已有 OAuth/设备授权后的绑定与后续步骤；失败可恢复，配置切换不串写，真实客户端验收 |
| EXP-03 | 绑定修改/解绑 | **本地 Full 与浏览器通过，见第二批报告** | exact endpoint+credential 更新/删除；启停、优先级、权重、并发；同 owner、revision、审计；解绑保留账号/历史，正确处理专属 egress；管理 API 与控制台闭环 |
| EXP-04 | 统一配额与历史 | **本地实现，验证见报告** | Kimi live_quota、旧字段保留、重置时间转换；缓存和请求按版本/凭据 revision 隔离；账号详情的 7 天历史分页、来源、过期/缺失。真实 Kimi/其他账号观测另验 |
| EXP-05 | 批量导入/预检 | **待实现** | 复用单条导入/回执，条目数与总大小有界；不落库预检、重复识别、逐项结果、仅重试失败项；中断与恢复不重复创建，不泄露凭据 |
| EXP-06 | 每 Key/Group RPM、并发 | **待实现** | 准入、配置、运行时诊断接线；组与 Key 叠加规则；满额429；取消后按实际资源寿命释放；并发和窗口边界验证 |
| EXP-07 | 每 Key/Group 金额窗口 | **待实现，依赖 EXP-06** | 既有账本上定义预算窗口、未知价格策略、在途预留、终态结算/退款、去重和重启恢复；不把上游额度当本地账单或未知费用按零放行 |
| EXP-08 | Gemini API/AI Studio Key | **本地 Full 与浏览器通过；真实 Google 账号/客户端未验** | CPA gemini executor/translators；Key、generateContent、SSE、countTokens、工具两轮、Usage；runtime、发现、控制台、三协议映射、失败/取消及真实客户端。API Key 与 OAuth 分开交付 |
| EXP-09 | Antigravity | **Google 授权/原生切片本地 Full 与受控浏览器通过；真实 Google 未验，额度和通用会话亲和待实现** | CPA antigravity executor/auth；Google 授权/刷新、project/模型目录、额度、会话账号绑定、包装/解包；失效、403/429、取消/重启；不是 Gemini 公共 Key |
| EXP-10 | 原生上游 Responses WS | **待实现** | 先 Codex：Upgrade、连接池/租约、账号绑定、逐轮状态、首帧前有限恢复、取消释放；与入站 WS→HTTP bridge 区分；工具副作用禁止盲目重放；实际客户端验证 |
| EXP-11 | Claude/Kimi 多轮增强 | **待实现** | 逐具体渠道补工具续轮、reasoning/thinking 历史、签名与恢复；不能删除历史伪造成功；既有 D2/OAuth 资格按原证据保留 |
| EXP-12 | 通用亲和/缓存观测 | **待实现** | 复用调度偏好，从 Build 逐渠道扩展；租户隔离、TTL/容量、账号失效和发布重绑、严格 lineage；仅展示实际缓存 Usage，缺失保持未知 |
| EXP-13 | Devin | **待实现** | 独立 Provider；CPA OAuth/session、模型 UID、protobuf/Connect 流、工具映射、Usage/错误、取消/断流/刷新；runtime/目录/控制台接线与真实账号验收 |

## 执行顺序

1. EXP-01/02 首批闭环与 EXP-04；逐目标账号验证已有兼容预设。
2. EXP-03/05 的账号维护与 Gemini EXP-08 可按独立模块推进。
3. EXP-08 → EXP-09，先 Gemini API，再 Google 授权与 Antigravity。
4. EXP-06 → EXP-07，先请求准入，再金额预留/结算。
5. EXP-10/11/12，以 Codex WS 和一个 Claude/Kimi 真实渠道为主线。
6. EXP-13 使用独立 Provider；专用 wire 不混入普通兼容预设。

未实现条目保持开放；“都做”未缩减为只做预设，登记计划不等于完成实现。

## 媒体：按用户要求记录并后置

| ID | 后置功能 | 后续边界 |
| --- | --- | --- |
| MEDIA-01 | 视觉输入 | 一个真实渠道完成图片提问；按渠道登记 Vision，输入界限和归属 |
| MEDIA-02 | 图片生成/编辑 | 公共接口、产物归属和用量；生成/编辑分别交付 |
| MEDIA-03 | Grok Web MGW/会话 | WS、附件、搜索引用、工具桥接、断线；不扩大已有文本 Web 资格 |
| MEDIA-04 | 视频任务 | 生成/查询/下载/编辑/延长；持久任务、upstream request ID、轮询恢复、归属和清理 |
| MEDIA-05 | TTS/STT/实时语音 | 先短音频，再流式识别与实时会话；逐 Web/Build/Console 记录限制 |

本轮没有新增媒体路由、开启媒体能力位或写入模拟产物。

## 参考说明

[sub2api profiles](https://github.com/Wei-Shaw/sub2api/blob/8e92c892b47f3f934f18ce63da4c4dcb75f0b6bd/backend/internal/service/provider_profile.go#L90)
用于厂商、套餐、端点事实。[TypeSafe System One](https://github.com/Wei-Shaw/sub2api/blob/8e92c892b47f3f934f18ce63da4c4dcb75f0b6bd/backend/internal/pkg/typesafe/systemone.go#L13)
修正原报告归类：它不是通用 Messages 入口。CPA/grok2api 移植保留必要署名；本轮未复制 sub2api 实现。
