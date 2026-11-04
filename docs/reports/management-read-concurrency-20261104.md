# 管理查询并发 500 修复、Full 与 ARM64 WebUI 复验（2026-11-04）

**管理查询并发 500 已定位并修复；受测代码 `19ebdd40` 的 Full 44/44 通过，原生 ARM64 程序已安装到独立 staging，PR #76 后继 WebUI 复验通过。生产尚未切换到该版本。**

本轮从 `ba938d38bd09f2a2b826dc9db460567ec745a3e8` 继续，保留此前全部提交、历史 RED、原权限 overlay 和旧制品。
工作树仍为 `worktrees/cpar-parallel-70-71-integration-20261025`，分支 `feature/parallel-70-71-integration`。
本轮没有 reset、clean、stash、整体暂存、GitHub 写入或新的 Provider 调用。

## 1. 根因与修改范围

共享管理读取通道有 **4 个 permit**，通过 `try_acquire_owned()` 限制实际 blocking 读取工作。容量耗尽时，
`read_operations()` 在进入 store closure **之前**就返回 `ManagementOperationsError::ReadCapacityExceeded`。
请求列表、请求汇总、统一账户库存和 Client Key 活动查询把这一外层错误压成了 generic 500，绕过了已有的 busy mapper。

因此本轮确认的是**读取容量错误的 HTTP 映射丢失**。原 CR 中的 SQLite busy/locked 是当时的假设；
本轮没有取得 SQLite 锁竞争作为这些 500 根因的证据。两个 reader 已使用独立只读 SQLite connection 和既有 busy timeout，
管理员 session 校验也不依赖 SQLite 查询。

修复提交为 `19ebdd40476a882e25ff46183f6f395263c0fa6e`，仅修改以下六个文件：

- [管理 handler 与 busy mapper](../../crates/gateway-http-actix/src/management_resources.rs)：Client Key 活动的外层错误使用既有 management mapper；busy 增加 `Retry-After: 1`。
- [请求历史 handler](../../crates/gateway-http-actix/src/management_resources/request_history.rs)：列表及汇总区分内层 store error 和外层读取错误。
- [账户库存 handler](../../crates/gateway-http-actix/src/management_resources/account_inventory.rs)：外层读取容量错误使用同一 mapper。
- [容量回归](../../crates/gateway-http-actix/src/management_resources/read_capacity_tests.rs)：四条真实受保护管理路由及 blocking 工作取消的资源寿命。
- [管理 OpenAPI](../openapi/management-v1.json)：四个 GET 的 503、busy code、可选 Retry-After 和既有 endpoint-specific 503 的说明。
- [生成的 TypeScript 类型](../../web/console/src/api/schema.d.ts)：对应契约；运行 JavaScript 未变化。

容量耗尽现在返回 `503 management_operations_busy`，带 `Retry-After: 1` 和 `Cache-Control: no-store`。
**读取上限仍是 4**，没有新增无限等待队列，也没有增加 timeout。`OwnedSemaphorePermit` 仍由实际 blocking job 持有，
HTTP future 被取消时不会提前放出名额。内层真正的 store failure 仍为 500；已有 400、409 和其他 503 分类保持。

## 2. 先复现、后修复的证据

使用 stock `gateway serve`、独占的空合成配置、numeric-loopback、关闭后台 Provider 任务；没有配置上游，自动重试为 0。
先打开 12 条连接，再一次发送混合的请求列表、请求汇总和账户库存读取；前后各有三条顺序成功对照。

| 程序 | 12 并发实际结果 | 顺序对照与退出 |
|---|---|---|
| Darwin 修复前，`ba938d38`，binary `ae2590eb…fe092` | **4×200、8×500** | 前后均 200，程序退出 0、监听关闭 |
| Darwin 修复后，`19ebdd40`，binary `77ae3156…61187` | **4×200、8×503 busy** | 前后均 200，程序退出 0、监听关闭 |
| 本轮原生 ARM64 release，binary `53723188…f690d` | **4×200、8×503 busy** | 前后均 200，程序退出 0、监听关闭 |

两份 Darwin 顺序对照的成功响应 SHA256 逐项相同，没有通过改写成功数据消除 500。
ARM64 的 8 个 busy 均有预期 code 和 Retry-After；三组实际程序均没有 Provider 调用。
[修复前回执](assets/management-read-concurrency-20261104/baseline-burst.json)、
[修复后回执](assets/management-read-concurrency-20261104/fixed-burst.json)、
[目标平台回执](assets/management-read-concurrency-20261104/native-burst.json)分别保留。

新增回归最初为 **1 passed / 1 failed**，原来的三条读取路由实际返回 500，且没有 Retry-After；
同一测试也确认容量错误先于 store closure 发生。最终扩展到四条受保护 GET，
满容量时 503、未认证仍 404、释放名额后各自 200，permit 最终回到 4。
另一项测试以真实 started/release 信号控制 blocking job，取消外层 future 后第五次读取仍被拒绝，实际工作结束后才释放 permit。
最终两项回归均通过；这项取消测试验证 helper 的资源所有权，不把它称为真实客户端 socket FIN 验收。

原 RED、原程序和源码归档仍在私有 maintenance 目录；[诊断摘要](assets/management-read-concurrency-20261104/diagnosis-summary.json)与
[私有原始文件摘要](assets/management-read-concurrency-20261104/private-original-digests.json)固定其身份。
独立只读审查未发现 actionable finding；审查没有代跑测试、Full 或服务。

## 3. 完整门禁和前端检查

| 项目 | 实际结果 |
|---|---|
| Full 受测提交 | **`19ebdd40476a882e25ff46183f6f395263c0fa6e`** |
| Full 运行平台 | Darwin 27.0.0 arm64；Linux ARM64 实际程序回归与部署另见第 2、4 节 |
| 冻结输入 | 7,496 项；运行后 verify PASS；manifest SHA256 `bd63e4bada77e5d220e6a778634bf09503a88cbdd08a18e932b3d4fe0659414e` |
| 命令 | `bash scripts/check.sh full`，退出 **0**，**699.11 秒** |
| 全部门禁 | **44/44 PASS**，包括 format、Clippy、契约、tracked secret scan、cargo deny 和 RustSec audit |
| Rust | 137 份 test summary 合计 **1761 passed / 0 failed / 23 ignored**；没有删除 ignore、放宽断言或拼接多次部分结果 |
| 前端 | typecheck、**37 项单测**、**2 项服务测试**、build、静态契约/CSP 检查均退出 0 |
| 依赖与 schema | Cargo.lock 和迁移未改；锁文件仍为 `6d34f9454586e3e9d27f48cdcc9a44f82c548114248f8b0a5544e2dd473d64ae` |

[Full 日志](assets/management-read-concurrency-20261104/full.md)、
[Full 摘要](assets/management-read-concurrency-20261104/full-summary.json)、
[源码绑定](assets/management-read-concurrency-20261104/source-binding.json)、
[前端检查](assets/management-read-concurrency-20261104/frontend-checks.json)分别保存。
本报告及状态文档是受测提交之后的文档增量，不改称 Full 已测试这些后继文档提交。

与已部署 console 来源 `506a7216b475b2c706d397c0302ecc9c9eacd568` 比较，四个 dist 文件和
`scripts/serve-csp.mjs` **全部逐字节相同**；仅 OpenAPI 生成类型新增错误响应。
因此继续使用现有 PR #76 后继运行包，没有重启或替换没有变化的 WebUI。
[运行文件连续性](assets/management-read-concurrency-20261104/console-runtime-continuity.json)给出五项摘要。

## 4. 原生 ARM64 制品与 staging 切换

从同一冻结源码提取 758 项 Rust 构建输入，经 `scripts/build-release.sh` 在固定 ARM64 builder 镜像内离线构建，
前后源码 verify 均通过。第一轮构建在编译前被 Git 的目录所有权检查拒绝（退出 128）；
原日志保留。第二轮仅在构建进程内为 `/work/source-candidate` 设置精确 safe.directory，未修改全局 Git 配置或产品源码，退出 0。

| 对象 | 固定身份 |
|---|---|
| Builder | `sha256:71b7567cd4bc34efbc0bb6ef22bc47c1dda5d8dec1dbdbf77b656ab59f05773a`；network=none，2 CPU，6 GiB |
| 构建输入 gzip | `c8853e55715424dd22fe880abad68dc1d55be8f974c4a58b7ce898691ff14f4a` |
| ARM64 binary | **`53723188ec2770135fa6f9cedded7a85596c8c0ca747967d610e508c042f690d`**，24,546,736 bytes；ELF64 AArch64 |
| SBOM | `e498c5d8e62f2a198bc7f24c34f55e8bdcb96f728697f97d347801611e50e8d9` |
| 实际安装目录 | `/opt/cpa-rust-gateway-staging/releases/management-read-19ebdd40-53723188ec27` |
| 新 staging gateway | PID **3433024**；19180/19181 只绑定回环；`/healthz` 200；无自动重启 |
| WebUI 保持 | PID **3124390**；目录 `/opt/cpa-rust-gateway-staging/console-releases/pr76-6a78e189-973aae8d1e74`；8790 只绑定回环 |
| 生产保持 | PID **499070**；binary `0b516c319d901f5a544f0ca9e10bf0338601ba4dc40c92ea6921bb0706fbc54b` |

先保留旧可执行文件、旧 current 指针及 unit，停止独立 staging gateway，在停写时点以 SQLite Backup API 备份
`control.sqlite3` 与 `admin-auth.sqlite3`，两份 integrity_check 均通过，并保留主机本地凭据及 operator 文件。
随后原子切换 staging current 指针并启动；unit 内容和 LoadCredential 交付方式未改。
回退材料位于主机 `/home/ubuntu/cpar-management-concurrency-20261104-19ebdd40/rollback`，旧 release 和旧构建 cache 程序副本均保留。
凭据未下载到制品或报告。

[构建回执](assets/management-read-concurrency-20261104/native-evidence.json)、
[部署回执](assets/management-read-concurrency-20261104/staging-deployment.json)、
[最终主机核对](assets/management-read-concurrency-20261104/remote-final-check.json)分别绑定制品、切换和浏览器结束状态。
最终 SQL 核对 staging 的 Request=33、Attempt=27、Usage=21，全部事件行摘要与切换前备份相同；
原活动配置恢复为 `commandcode-20261103 / rev-14`，本轮 `draft-20261104055705 / rev-2` 已归档。
生产 gateway 和 console PID、unit 摘要、Caddy 摘要均保持。服务仍为 disabled，没有顺手启用或操作生产原库。

最终检查器最初把 `ss` 输出中的 peer wildcard 当成监听地址，产生一次断言失败；
保留该检查器和 stderr 后，按 local-address 列及实际 PID 精确核对三条 loopback listener，最终通过。
这没有触发再次部署、Full 重跑或放宽产品行为。

## 5. WebUI 浏览器复验

通过 Ego Lite 的单一 TaskSpace 3、既有 SSH tunnel 访问 `http://127.0.0.1:8790/admin-ui/`，使用真实 staging 后端。
没有 mock 响应、导出 session token、推理、端点测试、OAuth 或配额刷新。

| 路径 | 本轮实际观察 |
|---|---|
| 构建身份 | 系统页显示 `19ebdd40…`、`aarch64-unknown-linux-gnu`、Rust 1.97.1、schema 42 |
| 12 主页面 | 总览、请求、用量账单、账号池、接入账号、上游端点、模型路由、访问控制、配置版本、运行时、审计备份、系统逐项访问；记录的页面 GET 全部 200 |
| 请求与库存 | 总览和请求页保持 33 Request、27 Attempt；库存显示实际 1 个 API Key 账户；平均尝试次数 0.82，缺失 usage 和未定价成本保持未知 |
| 请求详情 | 打开实际已取消的 Claude 请求，查看一条真实 Attempt 及展开信息，没有用占位记录替代 |
| 草稿写入 | fork 201；上游停用和恢复 PATCH 各 200，If-Match 为 rev-0/rev-1，草稿最终 rev-2；认证和 CSRF 头存在 |
| 验证、发布、回滚 | 验证通过，实际 publish 200 后新版本 active，实际 rollback 200 后恢复 commandcode-20261103 / rev-14；主机 SQL 独立确认 |
| 命令面板与通知 | ⌘K 搜索运行时并跳转；健康通知与实际 availability 一致；未发恢复探测 |
| 主题 | 明暗主题实际截图已查看，最后恢复明亮主题 |
| 375px | 请求页、请求详情、系统页 page width 和 viewport 均为 375；横向主导航可到系统，没有整页横向溢出 |
| 会话 | 两次正确登录 200、两次退出 204；退出后刷新仍为登录页；localStorage/sessionStorage 均空；TaskSpace 已 finish，未保留测试页 |
| 浏览器记录 | **114 次管理请求：111×200、1×201、2×204；500=0**；uncaught/unhandled error、console.error 和 CSP violation 均 0 |

**本轮正常页面没有触发 503**，因此不把它写成一次新的“浏览器过载重试已触发并恢复”证明。
同一 ARM64 程序的显式过载及恢复见第 2 节；前端原有最多两次重试和 busy 与“未启用”的区分保持，
没有通过无限重试掩盖错误。既有凭据绑定仍为只读，其修改接口不在本轮范围内。

[浏览器摘要](assets/management-read-concurrency-20261104/browser-summary.json)、
[全部脱敏管理请求](assets/management-read-concurrency-20261104/browser-management-requests.json)、
[草稿发布回滚](assets/management-read-concurrency-20261104/browser-draft-publication.json)提供结构化证据。
仅为本轮登录临时取回的 staging 密码已删除本地副本，主机原文件保持。

![修复后的实际 staging 总览](assets/management-read-concurrency-20261104/overview-fixed.png)

[回滚后配置版本](assets/management-read-concurrency-20261104/config-rollback.png)、
[暗色运行时](assets/management-read-concurrency-20261104/runtime-dark.png)、
[375px 请求页](assets/management-read-concurrency-20261104/requests-mobile.png)、
[375px 详情](assets/management-read-concurrency-20261104/request-detail-mobile.png)、
[375px 系统页](assets/management-read-concurrency-20261104/system-mobile.png)均已查看实际渲染。

## 6. 正式上线仍需完成的工作

若当前目标是先正式使用已验证的 **CommandCode / DeepSeek V4.1 Flash 限定渠道**，余项以部署与配置为主：

| 顺序 | 工作 | 当前事实与完成条件 |
|---|---|---|
| 1 | 收口生产管理入口，固定切换对象和回退包 | 当前公网 `cpar.142857142.xyz` 仍将 `/admin` 等路径代理到 18181，与现有私有管理面要求不符。正式入口应只发布数据面；WebUI/管理 API 通过 SSH 或其他已选私有入口访问。只改该站点，不动其他站点、全局 timeout 或 SSE 压缩 |
| 2 | 生产原实例最终备份及 31→42 升级 | 原生产仍为 schema 31，已有非空历史。停写窗口制作最新 control/admin-auth、六份凭据与匹配旧程序备份，安装本轮固定制品，验证启动、历史和配置采用。回退须使用旧程序与匹配旧库，不能让旧程序直接读已升级的新库 |
| 3 | 生产接入 CommandCode、模型和客户端 Key | 生产活动图中 **CommandCode endpoint 为 0**；当前可用配置在 staging。从生产当前活动版本 fork，保留原有配置，再通过正式管理 API 增量加入渠道、加密凭据、路由/访问组及实际客户端的独立 Key，验证后发布；不要跨库复制绑定原 AAD 的 ciphertext。核对 Key 只看到获准模型及错误 Key 被拒 |
| 4 | 配置生产 WebUI 与服务启用 | 现有 WebUI 指向 staging 19181。沿用本次通过的 PR #76 后继运行包，将生产管理目标指向生产管理面并保留私有访问；选择正确的生产 units 设置开机启用。当前核对的 gateway 与 staging console units 都是 disabled，不能把 running 当成 enabled |
| 5 | 最终地址的小规模客户端烟测和观察 | 使用生产地址/新 Key，按明确调用范围做最小真实请求与必要工具/续轮、失败、取消核对，观察请求事件落库和回退信号。已有 Pi/Codex 基础工具/Claude D2+显式 `(none)` 结果仍绑定 11 月 3 日原制品；本轮未新增 Provider 资格。版本、制品摘要、配置、客户端设置和回退步骤固定到交付记录 |

此前[299 项生产非空副本演练](production-candidate-recovery-20261104.md)仍属于 `9f495cbc / 812368d6…`。
本轮核对 storage/migrations、runtime 装配、Cargo.lock、工具链及 release 脚本在两提交间无差异，
[输入连续性](assets/management-read-concurrency-20261104/recovery-input-continuity.json)不改绑原 299 项，也不替代生产最终停写备份与原实例升级。
本轮 staging 的新进程实际采用及历史保持另见第 4 节。

本轮只读 GitHub 核对：**PR #76 仍 OPEN、未合并，head 为 `6a78e189…`；#66/#67 仍 OPEN**。
[读回记录](assets/management-read-concurrency-20261104/github-readback.json)与
[生产管理路由事实](assets/management-read-concurrency-20261104/launch-readiness-live.json)分别保存；没有 push、改票、merge、发布或远端 CI 结果声明。
后续应按选定交付方式收敛这些本地修复与远端 PR，不能把原 PR head 当作本轮完整受测来源。

原 **Grok Build 首版**仍须补齐 #61/#63 固定服务/适用字段依据、#66 同源候选要求以及 #67 三客户端真实验收与交付材料；
Codex 完整 Build 范围和原始 Claude 默认 thinking 也没有因此获得资格。上述义务保留，但不作为限定 CommandCode 启用方案的新增前置。
若按[现有 CPA 全量替代 runbook](../p12-rollout-runbook.md)下线旧 CPA，还要完成其全量回退演练、72h 和至少 1250 成功样本的观察要求；
不能把本轮管理面回归或个人限定使用替代该阶段。

## 7. 证据保存与范围

[Artifact manifest](assets/management-read-concurrency-20261104/artifact-manifest.json)列出 28 个明确选择的非秘密证据文件及摘要。
完整原始日志、原程序、RED 源码与操作 helper 位于本机私有
`maintenance/2026-11-04-management-concurrency`；服务器保留 staging 回退材料和两个已退出的构建容器。
生产未重启、未升级、未改路由，Caddy 公网管理入口问题仍待正式切换工作处理。
