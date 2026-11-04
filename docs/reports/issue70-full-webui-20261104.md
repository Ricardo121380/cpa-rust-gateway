# #70 Full 修复与 PR #76 WebUI staging 验收（2026-11-04）

后续状态：同日已完成[管理并发 500 根因修复及新 ARM64 staging 复验](management-read-concurrency-20261104.md)。
以下结果及“仍 OPEN”均保留为修复前的原受测时点；本报告的 Full、console 和原 gateway 身份不改绑后继结果。

**后端 Full 已通过：44/44，Rust 1759 passed / 0 failed / 23 ignored。PR #76 新版独立控制台已部署到现有 ARM64 staging，浏览器核心流程通过。**
管理查询并发 500 的既有问题仍能复现，前端有限重试能够恢复；本报告保留这一限制，不将验收写成零已知问题或生产已切流。

本轮保留入口提交 `1bd3d7e8789c30e66f4b528b18ce8588fa37330e` 的全部内容及原权限 overlay，没有 reset、clean、stash、整体暂存或改写既有提交。
工作树仍为 `worktrees/cpar-parallel-70-71-integration-20261025`，分支 `feature/parallel-70-71-integration`。
此前[生产库独立副本 299 项演练](production-candidate-recovery-20261104.md)及其原始 Full RED 按原源码保留。

## 1. 来源、门禁与部署对象

| 对象 | 本轮固定身份与结果 |
|---|---|
| #70 HTTP 夹具修复 | `9ae5c68702598bfe6bc67dd93f285db9c63dd58f` |
| 后置超时夹具修复 / **Full 来源** | **`b11b2ca8f79a34bc7616db1845674b047dfe24fb`**；独立冻结清单 SHA256 `994c7c9981f2fdd5db5016758c64f0b1c67da6778909b18895ec05231a0ba20b` |
| Full 实际命令 | `bash scripts/check.sh full`，退出 0，612.98 秒；[44 步日志](assets/issue70-full-webui-20261104/full.md)、[原始结果](assets/issue70-full-webui-20261104/full-result.json) |
| Rust / 依赖检查 | 137 份 Rust test summary 合计 **1759 / 0 / 23**；format、Clippy、cargo deny、cargo audit 全部通过；没有 advisory ignore 或门禁放宽 |
| PR #76 核对版本 | [`6a78e18977648719d9e620ea79140d8d90cb5e59`](https://github.com/Ricardo121380/cpa-rust-gateway/pull/76)，本轮只读核对，未合并远端 PR |
| **实际部署的 console 来源** | **`506a7216b475b2c706d397c0302ecc9c9eacd568`**；在 PR 版本及继承补丁上增加本轮浏览器暴露问题的修复 |
| console 与 Full 的连续性 | b11→506 仅 8 个 `web/console/` 文件变化；Rust、Cargo.lock、后端部署输入未变。[输入连续性](assets/issue70-full-webui-20261104/input-continuity.json)不将前端后继提交改称 Full 受测 SHA |
| console 检查 | 类型检查、**37 项单元测试**、**2 项服务测试**、构建、契约/CSP/存储静态检查全部通过。[检查回执](assets/issue70-full-webui-20261104/console-binding-final-checks.json) |
| console 包 SHA256 | `973aae8d1e74c6a4f0499c5ca8ebaac4e10789ba123a59035c684a50889f3218` |
| 新 console 实际运行目录 | `/opt/cpa-rust-gateway-staging/console-releases/pr76-6a78e189-973aae8d1e74`；Node 22.23.1；PID **3124390** |
| staging 后端身份 | PID **1126820**，binary `2f19e24fa2b3603fa82bec30c173256a72de12281a6cb1013b4e59c33071f5c9`，仍为[11 月 3 日来源](commandcode-clients-20261103.md)，本轮没有替换后端 binary |
| 生产保持 | PID **499070**，binary `0b516c319d901f5a544f0ca9e10bf0338601ba4dc40c92ea6921bb0706fbc54b`；服务身份及 Caddy 摘要前后相同，未升级生产原库或切流 |

本轮没有新建 ARM64 gateway 或 OCI，没有把 Darwin Full 当成新目标制品的运行资格，也没有新增真实 Provider/客户端资格。
Cargo.lock SHA256 保持 `6d34f9454586e3e9d27f48cdcc9a44f82c548114248f8b0a5544e2dd473d64ae`。

## 2. #70 并发失败的定位与最小修复

修改前先让发送错误保留完整嵌套 cause，再以 `cargo test --locked --workspace --all-features --no-run --message-format=json`
构建同一 workspace feature graph 的 gateway 测试程序。在整组 gateway 测试中复现：

```text
concurrent-0: reqwest::Error
  kind: Request
  source: hyper_util::client::legacy::Error(SendRequest,
    hyper::Error(UnexpectedMessage))
```

一次有界进程采样同时观察到其他测试线程同步阻塞于
`reqwest::ClientBuilder::build → rustls_native_certs → macOS SecTrustSettingsCopyCertificates`。
这组测试的入站调用和注入 transport 都只访问 numeric-loopback 明文 HTTP，却使用默认 client 构建并扫描本机证书库；
在并发负载下，夹具运行时会被不需要的证书准备工作占用。现场 NOFILE 为 1,048,575，未发现支持 FD 耗尽的证据。

修复限定在 `routing_affinity.rs` 的 `cfg(test)`：用同一个 `local_http_client()` 为两个本机 HTTP 调用点设置
`no_proxy()` 和 `tls_built_in_native_certs(false)`，并保留详细错误 cause。**没有关闭生产 HTTPS 验证、修改路由容量或降低并发数。**

容量测试仍要求：12 个并发请求、恰好 2 个成功、10 个容量 503、恰好 2 次 peer 接收、租约归零，以及下一请求 200。
7 个 #70 public HTTP 测试通过，最终 Full 也包含这组测试。定位未抓取发生错误时的原始 408 线包；
Actix 初始请求 5 秒时限是源码事实，不将其推断包装为实际观测到的响应。

## 3. 修复 #70 后 Full 暴露的另一项夹具竞争

第一轮 Full 在 `9ae5c687` 上仍失败，但 #70 已通过。新失败来自
`public_build_upstream_eof_idle_and_total_timeout_fail_once_without_resend` 的 Heartbeats 场景：
原断言要求已提交响应头后的 200/流式失败，实际却在提交响应头前返回 503。

生产调用链在取得上游头之后，仍要等待 succeeded Attempt 的真实持久化确认，才把 stream 交给 HTTP handler；
总 deadline 从发送前开始计时。原夹具的本地准备与确认可能先消费 500ms 预算，使“后置超时”场景提前结束。
本轮没有重新实施已存在的生产 HTTP/HTTPS 证书区分修复，也没有把 succeeded 时间戳误当成确认等待耗时。

使用 test-only `SlowAttemptReceipt`，先等真实 sink 返回 Persisted，再通过 blocking 工作加入 **550ms** 的确认延迟，
在旧夹具上稳定复现相同 503；peer=1、已持久化 Request+Attempt=2、writer 无错误。原 RED 和失败 Full 程序副本均保留。

最终增加只作用于该类测试的 `post_header_setup()`：准备 HTTP 响应头时暂停当前测试 runtime 的 Tokio 时间，
用有界 runnable guard 避免 idle auto-advance，得到响应后立即恢复计时；Responses 和 Messages 后置超时场景使用同一 helper。
真实 body 读取及后续 deadline 继续运行。`tokio/test-util` 仅增加到 gateway 的 dev-dependency。

这项隔离有明确范围：**准备阶段使用测试时钟；它不证明整个 public 请求仍按 500ms 墙钟结束。**
生产绝对 deadline、200ms idle/500ms total 配置、响应状态及终态断言未改；没有全局串行化、增加生产 timeout 或预热一次假推理。
带 550ms 确认延迟的 Responses 回归与 Messages 对应场景共 2 项通过，随后共同 Full 44/44 通过。

RED source archive 的最初 live verification 与编辑发生竞争，因此原验证记为 FAIL；之后独立核对归档完整性及前一冻结来源，
确认唯一差量为含 550ms 延迟、尚无时钟修复的 `lifecycle.rs`。这不被改写为一次成功 live freeze。
[诊断及历史失败摘要](assets/issue70-full-webui-20261104/diagnostic-summary.json)、[原始私有文件摘要](assets/issue70-full-webui-20261104/private-original-digests.json)
分别保存结论和未删原始材料的 SHA256。

## 4. PR #76 部署与浏览器发现的修复

只更新 `cpa-rust-console-staging.service` 的本轮 drop-in，使用版本化目录；先以目标 Node、服务 UID 对实际包 smoke，
再重启 console。原 console 目录、每个先前包、回退配置均保留；失败路径可恢复前一已核对版本。
最终 19 项部署检查和结束时 16 项身份/资产/配置核对通过。[部署回执](assets/issue70-full-webui-20261104/binding-deployment.json)、
[最终核对](assets/issue70-full-webui-20261104/remote-final-check.json)分别固定安装后及浏览器操作后的实际状态。

浏览器使用 Ego Lite，通过既有 SSH tunnel 访问 `http://127.0.0.1:8790/admin-ui/`。实际数据暴露两类错误，已最小修复：

1. **把总 attempts 减 requests 当成重试。** 实际 33 个请求、27 次尝试，旧总览显示 `-18.2%`、请求页显示 `重试 -6`。
   含零次尝试的请求时，这个减法不代表重试数。总览改为 **平均尝试次数 0.82 次**，请求页显示 **尝试 27**；
   没有把负数 clamp 成 0。7 项新回归覆盖零尝试、空分母、未知及额外尝试。
2. **把 create binding 当成已有 binding 的 toggle。** 浏览器 POST 返回 500，草稿保持 rev-0、绑定仍启用。
   OpenAPI、实际 route、control 与 INSERT 均确认只支持 list/create，没有更新既有绑定的接口；复合主键重复 INSERT 会失败。
   UI 改为真实的只读状态，并说明当前能力边界；mock 不再以重复 POST 假装更新成功，错误也不递增 revision。
   5 项新回归覆盖只读启用/停用、重复创建、旧 revision，以及合法新建。既有绑定编辑能力没有因此宣称实现。

上述前端修复绑定 `b535fd80`、`db69ddcf`、`506a7216`；每次实际发现与部署包均保留，最终检查为 37 项单测、2 项服务测试通过。

## 5. 浏览器验收结果与保留限制

| 路径 | 实际观察 |
|---|---|
| 管理员登录 | 错密码 401；正确登录 200；未修改现有密码 |
| 12 个主页面 | 总览、请求、用量账单、账号池、接入账号、上游端点、模型路由、访问控制、配置版本、运行时、审计备份、系统均访问实际 staging；下述并发 500 单列 |
| 数据与请求详情 | 33 个 Request、27 个 Attempt；请求页新计数正确；取消请求详情显示一条实际 Attempt，Usage 缺失及费用保持未知 |
| 草稿修改 | 本轮 fork `draft-20261104025326`；上游停用/恢复 PATCH 均 200；If-Match 为 rev-0/rev-1，revision 到 rev-2；管理认证和 CSRF 头存在 |
| 验证、发布、回滚 | 验证通过；发布 200 后新版本 active；回滚 200 恢复 **commandcode-20261103 / rev-14**；本轮版本归档 rev-2。最终由主机只读 SQL 独立核对 |
| 命令面板 / 通知 | ⌘K 搜索并跳转运行时；健康通知与实际 availability 一致 |
| 主题 / 375px 布局 | 桌面明暗主题、移动端横向导航到系统、请求列表与详情均检查；总览、系统、请求及详情的整页宽度均 375，无整页横向溢出 |
| 退出 / 重登 / 刷新 | logout 204；重登 200；刷新显示登录页；localStorage/sessionStorage 均空。结束前退出本轮会话，TaskSpace 已关闭 |
| JS 与 CSP | 当前文档采集的 uncaught error、unhandled rejection、console.error 调用及 CSP violation 均 0；不等于所有 HTTP 请求均成功 |

**已知限制仍 OPEN：** [CR-CONSOLE-REQUESTS-CONCURRENCY-001](../change-requests/CR-CONSOLE-REQUESTS-CONCURRENCY-001.md)。
最终 console 文档期间记录 5 次管理 GET 500，涉及 `/admin/requests` 的失败请求列表和 `/admin/accounts/inventory`。
与此前 CR 相同，当前前端最多两次 backoff 重试；没有无限重试或隐藏失败。快速离开页面的一次查询没有继续观察到同参数成功，不能补写为通过。
有界保持总览打开的最后一次核对确认：同参数 `/admin/requests?...outcome=failed&limit=6` 先 500，
下一次请求约 1.70 秒后发起并得到 200；总览所有目标查询均取得成功结果，最终没有错误提示。
这证明本轮 UI 的恢复行为，**没有修复或定位该后端并发问题的底层根因**。

因此结论是“**核心管理流程通过，并发查询有已知限制**”；这项限制应优先处理，不授予零错误生产运行资格。
[浏览器结构化回执](assets/issue70-full-webui-20261104/browser-summary.json)、
[草稿/发布/回滚回执](assets/issue70-full-webui-20261104/browser-draft-publication.json)、
[负例回执](assets/issue70-full-webui-20261104/negative-path-summary.json)保留原始问题与修复边界。

![实际 staging 总览](assets/issue70-full-webui-20261104/overview-final.png)

![恢复原生效版本](assets/issue70-full-webui-20261104/config-rollback.png)

[375px 请求页](assets/issue70-full-webui-20261104/requests-mobile.png)与[375px 请求详情](assets/issue70-full-webui-20261104/request-detail-mobile.png)另存，均已查看实际渲染。

## 6. 状态、资产与下一步

生产 gateway、staging gateway 均未重启或替换，Caddy 摘要及所有旧 console 文件保留。
本轮只有 staging console 重启与明确记录的 staging 草稿/发布/回滚；结束时原配置恢复，归档验收版本保留。
服务仍 disabled，不把已运行写成已配置开机启用。本轮没有修改 GitHub 票面、push、发布 release 或触发 Provider 推理、测试、OAuth、配额刷新动作。

临时下载的 staging 管理员密码只用于登录，未写入代码、报告或输出；浏览器任务结束后已删除本轮本地副本，主机 operator 文件保持。
原始诊断、历史 Full、程序副本与截图保存在本轮私有 maintenance 目录；仓库仅收录明确允许的非秘密证据集，
见 [artifact manifest](assets/issue70-full-webui-20261104/artifact-manifest.json)。

后续优先定位管理读取并发 500，再按正式切换单处理生产原实例的新一致备份、升级/回退、公开管理入口与服务启用。
11 月 4 日的 299 项结果仍是独立副本演练；本轮后端 Full 通过和新版 WebUI 部署不会把它改称正式生产升级。
