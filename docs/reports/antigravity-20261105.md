# Antigravity Google 授权与原生接入：2026-11-05

## 范围与基线

用户要求“先做 Antigravity 的 Google 授权和原生接入，保留现有改动，完成后跑完整门禁和浏览器验收”。
本批对应 EXP-09 授权/原生切片；额度与通用调度会话亲和仍在 EXP-09/12，未把整个扩展计划标为完成。

- 工作树：`worktrees/cpar-parallel-70-71-integration-20261025`；分支 `feature/parallel-70-71-integration`。
- HEAD：`b9142497e3fd2b095fb03ed0fec696b176e9e8eb`，叠加继承改动与本批增量；不能仅用 HEAD 表示受测源码。
- 开始前保存 baseline patch、7575 文件哈希及继承的 untracked 文件副本。
- 证据目录：`maintenance/2026-11-05-antigravity-bfc_0j1k`，位于外层 CPA-Rust 工作区。
- CPA 单独冻结在 `585f97deac9aa57c700301221fb1a7085e1827cc`，没有替换早期参考版本或旧验收结果。
- 不新增 crate、数据库 schema 或后台服务；复用 Gemini codec、现有 OAuth 会话/加密存储/刷新、runtime 和发布边界。
- 未 commit、push、部署、修改生产账号或生产配置。已有 ConfigBar 删除及其余继承改动保留。

## 已实现

| 模块 | 本批行为 |
| --- | --- |
| Google 授权 | 固定 Google installed-app origin、S256 PKCE/state、一次性 code claim、用户身份及 observed project 发现、有限 onboard 轮询 |
| 持久凭据 | 独立 `antigravity_oauth` envelope；token 加密，身份/project 保留；重新授权校验账号身份并保持停用状态 |
| 日常刷新 | 固定 Google token endpoint；可省略新的 refresh token；沿用 durable claim、revision CAS、backoff、revocation 和运行代同步 |
| Native runtime | `antigravity.generate-content` + `google/generate-content`；Bearer/project/request/session 包装，HTTP/1.1、账号隔离连接池；消费者地址固定，不跨层 fallback |
| 公共协议 | Chat Completions、Responses、Messages；JSON/SSE、两轮工具与后续问题、签名 tool part 回放及 measured usage |
| 计数/目录 | 原生 countTokens，计数不产生 Usage/账单；按 observed project POST 模型目录；缺失目录与成功空目录区分 |
| 控制台 | 标准目标准备、Google 链接、完整回调输入、只读回执恢复、原子保存 binding/model/route/group grant、审阅发布；重新授权与取消 |
| 既有行为 | 普通 Gemini terminal 规则不变；API Key 与 OAuth 分开；版本/actor/owner/revision 继续隔离 |

代码入口：`crates/provider-gemini/src/antigravity.rs`、其 `credential.rs`，
`crates/gateway-http-actix/src/management_resources/antigravity_authorization.rs`，
`apps/gateway/src/runtime/gemini.rs`，以及控制台 `AntigravityConnectionDialog.tsx`。
具体接入说明见[支持文档](../support/antigravity.md)，决策见 [ADR-0140](../adr/ADR-0140-antigravity-google-oauth-and-native-envelope.md)。

## 审查与回归发现的修复

1. 原生模型目录的动作冒号不能直接传入通用 URL path 校验；使用 provider 内的固定动作构造，配置仍为 `/v1internal` 前缀。
2. `count_tokens` 回归使用生产 `RuntimeFactory::bootstrap`，验证真实计数执行器的装配和不记账边界。
3. 同一回调已领取后，外部 provider-error 不能再终止它，避免凭据已保存而回执永久显示 denied。
4. 错 state 保留真实 pending；确定性 exchange 失败显示 failed，过期显示 expired；重放不覆盖终态。
5. Antigravity STOP 后的空文本 usage 尾帧可正常合并；工具结束后的空文本不制造新的文本生命周期。
6. 缺 native terminal 的 EOF 必须已观察到实际内容/工具和有效输入/输出计数。signature-only、空文本和空 usage 不能伪造成功。
7. Button 的 asChild 只传单一 child，消除打开 Google 链接时的 Slot 渲染错误。
8. 即使取消接口失败，控制台仍清空回调并关闭；自定义 owner 行不再静默接入 canonical owner。

没有删除失败日志、放宽安全策略或以抬高超时通过回归。Clippy 指出的体积问题通过拆分输入校验、Google 请求头/请求体及目录构造解决。

## 验证状态

最终 **Full 44/44 PASS**，`scripts/check.sh full` 退出 0，2026-11-05 09:45:25 UTC 完成。
Rust **1803 passed / 0 failed / 23 ignored**；原有 23 项忽略没有计作通过，本批未新增忽略。
服务启动、Agent 多轮、格式、Clippy、源码策略、crate 边界、契约、文档、秘密扫描、cargo deny、cargo audit 全部通过。
完整记录为 evidence 目录的 `full-r3.md` / `full-r3.log`，前两轮 RED 保留。

受测代码清单（803 文件，apps/crates/web/scripts、Cargo/lock 与管理 OpenAPI）的 SHA-256：
`8a42ea09dea06a062f64ea829ef78cac292398a095237b3551ce9010121511fd`。
锁文件：`5f1ba26e1255172a2814d5a464de68a0d452c6a929ac3dffd43ab4f08ad6bba4`。
服务启动门禁所用 gateway：`a5f0508775540f74b4de5d0e959fb181a7616cfbe2694111f93e4f8dbb893f8c`。
浏览器 fixture：`466a58aa517d4f5bfceb19c8ac3bc06df76d78ceeb8bae68b669d88bdd40657c`。
控制台 main.js：`4fe8d7557648f062b90a9b23c0a3078e620178d2ff22b49f06426376c998095e`。
完整映射保存于 `qualification-identity.json` / `candidate-code-hashes.json`。


- 专项：Google parser/refresh、PKCE/claim/receipt、HTTP native、count、catalog、错误/取消及 pool isolation 通过。
- 前端：类型生成、typecheck、70 测试、2 静态服务测试、production build、资源检查通过。
- 保留 RED：`auth-tests.log`、`native-tests.log`、`ui-antigravity-tests-r2.log`、`antigravity-tests-r2/r4.log`、`full-r1/r2.log`。
- Full r1 停在 Clippy；Full r2 的 Rust tests 在渠道目录旧断言 11→12 处失败。更新准确数量并新增 Antigravity 条目可用性断言，定向复验通过。Full r3 全部通过。
- 候选工作文件扫描包含 untracked。两处 scanner 命中为 `self.access_token.clone()` / `self.refresh_token.clone()` 源码引用，并非 literal token；人工判定记录于 `candidate-secret-scan.json`，未增加忽略规则。

## Ego Lite 浏览器验收

TaskSpace 22；使用控制台 production dist + 隔离 Actix 管理监听 + SQLite + SecretStore。
独立 fixture 在 evidence 目录，以当前工作树为 path dependencies；仅 Google exchange 返回 synthetic 账号。
没有给生产程序增加测试开关，也没有访问生产数据。

已实操：Key/CSRF 登录；首次 Google challenge→回调→账号保存；模型与权限保存；审阅与首次发布；
账号显示；生效配置自动 fork 后重新授权；取消清空回调；390px 宽度无横向溢出。
最终重新授权仅把草稿凭据 revision 从 0 增至 1，原 active 凭据保持 revision 0，两个版本各保留一条原绑定。

初始 fixture 未装配失败记录和配额历史读取源，页面曾报错；补齐真实 SQLite 读取源并重启后，
两项恢复正常。管理面 fixture 没有 data-plane runtime：`provider-account-pools` 明确返回 503、
界面显示调度状态未知；该限制没有被空的健康结果掩盖，也不是生产上的统计 503 复现。
最终账号页观测 0 JS exception、0 console error，网络观测保留上述 503。TaskSpace 已关闭；临时服务在交付前停止，SQLite/日志保留供复查。
浏览器验证不包括真实 Google 登录、真实 project 准入、真实模型调用或生产 runtime 采用。

![模型连接保存](assets/antigravity-20261105/connected.png)
![首次发布](assets/antigravity-20261105/published.png)
![重新授权](assets/antigravity-20261105/reauthorized.png)
![窄屏授权](assets/antigravity-20261105/mobile.png)

## 未声明的资格与后续

真实 Google 账号与客户端测试仍待具备账号后进行。额度观测/展示、通用 scheduler 会话亲和、
完整 Claude signed-thinking 历史、结构化输出和媒体不是此切片的完成项。
新旧二进制回退前需先选择旧版本能识别的配置；本批无数据库迁移。

CPA 原始许可保留在 [THIRD_PARTY_NOTICES](../../THIRD_PARTY_NOTICES.md)。
Google installed-app 公开注册参数与用户 token 的安全边界见
[Google OAuth native applications](https://developers.google.com/identity/protocols/oauth2/native-app)。
