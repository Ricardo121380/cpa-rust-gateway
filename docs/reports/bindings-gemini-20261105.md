# 2026-11-05 凭据绑定维护与原生 Gemini API

当前实现已落入共同工作区。Full 44/44、控制台检查和 Ego Lite 浏览器验收通过；真实 Google 账号/客户端和生产部署仍未验收。

- 工作区：`worktrees/cpar-parallel-70-71-integration-20261025`，HEAD `b9142497e3fd2b095fb03ed0fec696b176e9e8eb` 加继承改动及本轮增量。
- 本轮保全/日志：`maintenance/2026-11-05-bindings-gemini-kzix_igs`。修改前保存 baseline.patch、状态、文件哈希及 inherited-untracked；没有 reset/clean/stash 或提交继承工作。
- 保全核对：基线 7,557 个文件中 7,518 个未变，本轮修改 39 个、增加 18 个（含 3 张验收图），没有删除基线文件。继承的 ConfigBar 删除保持原状；以本轮基线比较，不将整个 HEAD diff 算成本轮成果。
- 范围：EXP-03 与 EXP-08。没有生产部署、GitHub 写入或新媒体/OAuth 功能。
- 设计与边界：[ADR-0139](../adr/ADR-0139-gemini-native-and-binding-lifecycle.md)。

## 实现

绑定 PATCH/DELETE 使用原有 draft、revision、管理鉴权/CSRF、审计事务和阻塞读取池。
修改四个调度字段；解绑只移除关联及该绑定的专属出口配置，账号密文、路由、权限和历史保留。
控制台可编辑、启停、确认解绑；自动 fork 保留表单；固定表单快照的 revision 防止静默覆盖。

`provider-gemini` 是独立 wire 模块；运行时继续使用现有出站、调度、租约和事件账本。
Google Gemini API Key 可在接入向导选择。原生 JSON/SSE、系统提示、函数工具、工具续轮、
countTokens、分页模型发现均接线。没有公共 Google ingress；客户端仍用 Chat、Responses 或 Messages。

固定 CPA 来源为 `62c58a7480f3544d8cf08e7f3aadb1a1192a8949`。关键差异是 native count 请求依据
[Google schema](https://generativelanguage.googleapis.com/$discovery/rest?version=v1beta)使用 generateContentRequest，
把系统提示与工具声明纳入计数；ProviderReported 表示来源，不承诺未来生成费用。

## 验证记录

最终 Full：**44/44 PASS，退出码 0**，开始于 `2026-11-05T05:24:08Z`，完成于 `2026-11-05T05:36:07Z`。
Rust 合计 **1,787 passed / 0 failed / 23 ignored**；原有忽略项保持不变。
格式、Clippy、真实进程启动、多轮流式回归、源码/契约/文档/秘密扫描、cargo deny 和 RustSec audit 均通过。
回执为 `full-final.md`、`full-final.log`。前两次中断不计为通过，也不抹除开发过程中的失败证据。

- 控制台：类型检查、64 项前端测试、2 项服务测试、生产构建、CSP/产物检查通过，见 `frontend-final.log`。
- Gemini 定向：8 项 provider 单元测试与 7 项 runtime 测试通过；后者覆盖三种公共协议、JSON/SSE、两轮工具、原生计数、分页发现、HTTP 失败、取消、首语义事件前超时用量保留和候选预检。见 `gemini-tests-8.log`、`provider-final.log`。
- Binding 管理 HTTP：鉴权、CSRF/revision、四字段、路径身份、审计失败事务回滚、删除专属出口配置、账号和其他资源保留；前端覆盖自动 fork、打开时 revision 固定、失败保留表单和跨版本操作竞争。

### Ego Lite 浏览器

采用真实 `gateway-final` 进程、独立 SQLite/凭据目录与实际构建后的控制台，不使用前端 mock。
地址为管理端 `127.0.0.1:24981`、数据端 `24980`、控制台 `24990`；未使用生产实例。
Gemini Key 为本地合成测试值，没有向 Google 发起真实调用。

1. 管理登录后创建初始草稿，选择 Google Gemini API Key，保存完整接入事务；确认原生协议、适配器和官方模型路径，验证并发布成功。
2. 生效配置中编辑绑定，自动 fork；设 priority=2、weight=3、concurrency=2 并停用，列表准确更新；重新启用并发布成功。
3. 从新的生效配置确认解绑，自动 fork 后绑定消失，账号池仍为 1 个账号。
4. 解绑后的配置可发布为待命状态，实际运行时 availability 为 `[]`。这是既有 `administrative_standby_retains_routes_without_admitting_capacity` 契约，不能误记为发布失败。
5. 从待命版本创建草稿，使用既有管理 POST 重新绑定；控制台显示 P2/3/2，重新发布后实际运行时恢复 1 个 available 绑定。
6. 本次采集的 90 次管理资源请求没有 5xx；`window.error` / `unhandledrejection` 为 0。退出后返回登录页，无凭据的管理请求返回 404。该结果只对应此轮页面旅程，不推导压力容量或 Safari 资格。

回执：`browser-observation.json`、`browser-api-receipt.json`、`browser-auth-check.json`。
浏览器空间与两个验收服务均已关闭，状态目录保留在证据目录。
浏览器脚本曾遇到旧 ref、过早快照及账号名称等待条件不匹配；检查页面后调整驱动，未改产品断言以掩盖问题。

已人工查看的最终截图：

- [原生 Gemini 渠道](assets/bindings-gemini-20261105/browser-gemini-published.png)
- [账号保留](assets/bindings-gemini-20261105/browser-account-retained.png)
- [重新绑定](assets/bindings-gemini-20261105/browser-binding-restored.png)

### 受测身份与修复记录

`full-final-inputs.json` 记录最终 Full 启动时的逐文件哈希；`browser-final-artifacts.json` 记录同一代码构建的二进制和控制台。
门禁启动后只有 ADR、实施报告、路线图和范围清单的文档收尾；产品代码与锁文件未变化。
收尾再检查文档链接、计划状态与 diff 空白，结果通过。`preservation-check-final.json` 保存基线保全核对。

| 对象 | SHA-256 |
| --- | --- |
| 浏览器网关二进制 | `eae4782c0aaccf7beaff443b2fed8848204d0102d816a293957d0548fee742b3` |
| Cargo.lock | `d075b86b9e5385b5e2f48a4b788343a149419a7ba6329ca5daf6dfd8f2776e98` |
| 控制台 main.js | `8fd5c9383a33a0e19fa0523e9c1b640957957bd6ef766780bb9827be3604721a` |

独立检查促成的修复包括：自动 fork 时编辑器卸载/表单丢失、后台读取造成 revision 漂移、fork 期间切换版本被旧响应覆盖；
Gemini 无参数函数与签名续轮、并行工具结果顺序、会话中间系统指令、分片累计用量合并、原生 count 请求结构；
首语义事件前外层超时导致已测用量丢失，以及取账号之后才检查不支持的模型控制。
最后补充重复 `totalTokens` 字段的 RED/GREEN，拒绝含歧义的官方计数结果。

`full-1`、`full-2` 在上述修复发生后主动中断，均明确标记为未完成；最终判定只看 `full-final`。
没有提高超时、弱化断言、增加安全忽略项或删除已有测试来获得通过。

## 明确限制

未使用真实 Google Key，没有真实 Gemini 账号、模型权利、实际客户端或生产资格声明。
Google OAuth、Antigravity、Vertex、原生 Gemini Live/WS、媒体、结构化输出 response_format、
签名 reasoning 历史和持久跨重启工具签名续轮不在本批范围。模型 thinking 能力仍需目标账号验证。

签名缓存只在当前运行代中保留，按端点/客户端 Key/账号 ID 与 revision/模型隔离；1 小时、128 项、每项64KiB。
缺失采用 CPA bypass 标记，不能据此保证所有模型可恢复。用量缺失保持未知，reasoning 包含在 output 中；
不会将 countTokens 写成推理用量。取消的本地回归与真实客户端断连分开记录。

解绑若使端点没有可用凭据，可按既有待命语义发布，但该端点不再具备可调度容量；恢复需重新绑定或调整路由。
本批控制台支持已有绑定的编辑与删除；把已有账号重新绑定到端点仍使用原有管理 API，完整新增绑定表单留在接入向导后续工作中。
旧二进制不认识 Gemini 协议，回退应同时选用不含该端点的已有配置；schema42 无迁移。
