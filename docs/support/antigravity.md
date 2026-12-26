# Antigravity Google 授权与原生接入

本模块使用 Antigravity 的 Google OAuth 和 Cloud Code 原生协议，不使用 Gemini AI Studio API Key。
实现决策见 [ADR-0140](../adr/ADR-0140-antigravity-google-oauth-and-native-envelope.md)；
未完成项仍在 [EXP-09/12](provider-expansion-plan.md)。

## 控制台接入

1. 登录控制台，在“接入账号”选择“接入 Antigravity”。空实例先创建配置版本。
2. 点击“开始 Google 授权”，再打开 Google 链接，使用有 Antigravity 权限的账号确认授权。
3. Google 跳转到 `http://localhost:51121/oauth-callback` 后，复制完整地址并粘贴回控制台。
   远程部署时，该 localhost 页面无法打开不等于授权失败；地址必须保留 code 和 state。
   不要把回调地址发到工单、聊天或日志。会话有效期为 10 分钟，授权码只提交一次。
4. 授权成功后填写账号实际可用的上游模型及公开模型名称，选择现有权限组或新建独立组。
   保存会原子创建绑定、模型、路由和权限。该路由使用所选端点的账号池；不会锁死到刚授权的单一账号。
5. 审阅并发布草稿，在访问控制中签发或选择有相应组权限的客户端 Key，再验证公开模型和实际调用。
   授权或保存草稿不代表已发布、已完成上游资格验证。

当前向导创建标准 `antigravity` 上游与 `antigravity-native` 端点。自定义 Antigravity 上游
使用管理 API；界面不把它静默换成标准上游。账号详情支持重新授权，保持已有绑定和停用状态。

## 配置与接口

- Adapter：`antigravity.generate-content`，API format：`google/generate-content`。
- 固定默认 Base URL：`https://daily-cloudcode-pa.googleapis.com`；`inference_path` 和
  `models_path` 均填写动作前缀 `/v1internal`，runtime 构造 `:streamGenerateContent`、
  `:countTokens`、`:fetchAvailableModels`。不得把动作冒号路径填进通用路径字段。
- 管理接口：`POST /admin/account-channels/antigravity/prepare-target`、
  `/admin/upstreams/{upstream_id}/antigravity-authorization/{start,callback,cancel}`、
  `/admin/account-channels/antigravity/connections`。需管理鉴权、草稿版本与 If-Match。
- 结果不确定时读取 `GET /admin/account-authorization/{session_id}`；不要重复提交 code。
  失败/过期后重新授权。取消接口失败也可以关闭页面，未领取的会话按期限过期。
- 包装凭据包含上游观测到的账号身份、project、access/refresh token 和有效期；保存时加密。
  Google 换取和续期目的地固定，无环境代理或重定向。续期复用既有持久 claim/CAS/backoff。
- 原生推理使用 Bearer + project + Hub 身份，HTTP/1.1 连接池按账号隔离；不在消费者和企业地址之间降级。
  JSON 客户端也由网关消费上游 SSE，再转换为所请求的公共格式。

## 本批范围与限制

覆盖文本、SSE、工具两轮及后续问题、usage、官方计数、模型目录、失败和活流取消；
兼容 Chat Completions、Responses、Anthropic Messages 三种公共入口。
模型目录来自账号观测；首次手填 ID 不代表该账号实际可用。计数不产生 Usage 或账单。

本地自动化和浏览器验收使用合成 Google 交换/上游，不代表真实 Google 登录、project 准入、
模型资格、真实客户端或生产部署已验证。签名 Claude thinking 历史、结构化输出、媒体、
账号额度展示、通用调度会话亲和仍未作为本批交付；sessionId 和账号连接池隔离不等于这些功能。

回滚前先切换到旧二进制支持的配置版本。旧二进制不认识新增 adapter；不能继续启用该端点后直接回退。
本批没有数据库迁移，也没有变更生产配置。
