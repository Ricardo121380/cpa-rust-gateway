# 渠道预设、接入事务与配额接线：2026-11-05

本轮为用户已选功能的首批实现，完整未完成范围见[EXP-01–13](../support/provider-expansion-plan.md)；
媒体按要求后置。没有把“列入目录”算作完成 Provider，没有生产部署或真实上游调用。

## 来源与保全

- 工作树：`worktrees/cpar-parallel-70-71-integration-20261025`。
- 分支：`feature/parallel-70-71-integration`；起点 HEAD：`b9142497e3fd2b095fb03ed0fec696b176e9e8eb`，存在继承 dirty 改动。
- 独立证据目录：`/Volumes/Asgard/Agentprojects/CPA-Rust/maintenance/2026-11-05-channel-development-9WzL7j`。
- 修改前保存 inherited-status、inherited-hashes 和 inherited.diff；本轮没有 reset、stash、clean、整体暂存或提交。
- 来源和选择见 [ADR-0138](../adr/ADR-0138-channel-presets-and-atomic-onboarding.md)；不更新旧验收的 SHA。

## 实现

1. 后端单一厂商目录，13 条记录，10 条可选，24 个协议选项。区分 DeepSeek 直接 API 与 CommandCode，
   区分 GLM/MiniMax 套餐及 Kimi API Key 与 OAuth。OpenCode Go/Zen、TypeSafe 明确不可创建。
2. 受保护的完整接入事务：出口→渠道→端点→密封凭据→绑定→模型→路由→候选→权限组/授权；
   一次 revision，一次审计，失败完全回滚。用户手填模型显式采用现有 allow_unlisted_model，
   不伪造模型目录。创建不调用上游、不发布、不签发 Key。
3. 控制台接入表单读取后端目录；能从空实例创建草稿，填写渠道、协议、Key、模型和权限；
   成功后进入现有审阅/发布、访问控制。切换厂商清空未提交 Key；冲突刷新上下文后手动重试。
4. Kimi 元数据转换至统一 live_quota，旧字段保留；配额缓存和读取固定配置/凭据版本；
   账号详情增加 7 天历史、分页、来源、重置、过期和缺失时段。

## 发现并修复的问题

- 原先只建图但没有 catalog admission，会保存成功却无法发布。新增手工模型例外与 RouteCompiler 回归。
- 表单遇 revision conflict 后原先持旧 revision；现在刷新上下文与权限组，不自动重放写入。
- Kimi 元数据与 UI 的配额字段不一致；跨版本 quota cache key 也缺少身份，两者已修。
- HTTP 新测试最初把既有管理鉴权的隐藏式 404 预期写成 401；修正断言，未放宽鉴权。
- 第一次浏览器进程与构建完成发生竞争，运行旧 binary，观察到 candidate override 为 `{}`、发布校验失败。
  保留原独立数据库/日志；后继必须等待构建完成，使用新空数据库和明确 binary 身份复验。

## 验证

| 验证 | 结果 / 边界 |
| --- | --- |
| gateway-control + gateway-http-actix 全功能测试 | 377 passed / 0 failed / 4 ignored；`backend-tests.log` |
| 可选配方 | 全部 24 个协议选项的图关系、AAD 解密、一次 revision/audit 和空 Catalog 路由编译 |
| 管理 HTTP | 鉴权、stale/duplicate、最终 grant 写入失败的完整回滚；账号管理集成 59 passed |
| 控制台 | typecheck、57 项 Vitest、2 项服务测试、正式 build、生成契约/CSP/四文件包检查通过 |
| 完整后端门禁 | **Full 44/44 PASS**；Rust 1770 passed / 0 failed / 23 ignored；真实网关受控多轮/流式/失败/取消、source policy、契约、密钥扫描、依赖策略和 RustSec 均通过。结束于 2026-11-05 12:21:57 CST；`full.md`/`full.log` |

Ego Lite 使用回环独立网关、空数据库和测试 Key，后台 Provider 任务关闭：

1. 空实例建草稿 → DeepSeek Chat 预设 → 新权限组 → 审阅验证通过 → 初次发布成功。
2. 最终控制台包重新加载 → 从生效版本 fork → Kimi Coding API Key / Messages →
   复用原权限组 → 差异审阅、验证与发布成功。
3. 账号页显示两个账号/绑定；详情显示配额未知/不支持和“没有观测记录”，未填造额度。
   最终流程的页面 error/unhandledrejection 监听为零。
4. SQLite 独立读回：活动版本有 2 个 upstream/binding/model/route/candidate/grant，
   1 个 group，0 个 client key；两个 candidate 均显式 allow_unlisted_model。
   初始版本 archived，后继 active。测试服务已停，数据与日志保留。

受测 debug gateway SHA256：
`aa0a7a45a4288c0255dd2e8ef6b6b9f9417b0f09c92971775e06ccbbb3021f70`。
控制台 main.js SHA256：
`531587dcf22dba9f810e57e7cf22e6441ccb2db1d2d1e41433f812e4daef2c9f`。
最终文档/类型生成后的控制台包与浏览器受测包 hash 一致。
Cargo.lock SHA256：`6d34f9454586e3e9d27f48cdcc9a44f82c548114248f8b0a5544e2dd473d64ae`。
这些是本地开发制品，不是已发布安装包或生产版本。
Full 的进程夹具随后重新构建了 `target/debug/gateway`，该路径当前文件不自动等于以上
浏览器受测开发制品；浏览器身份固定在 `artifact-manifest.json`。
最终源码/lock/console 输入清单为 `final-input-manifest.json`（646 个文件），SHA256
`ef3d8f0b1c6114756b453c1aa3710ba7f36b62879003ed04eb2ab510f30b5281`。
独立 docs 门禁通过；旧调研报告的 17 个本地 `:line` 链接转换成仓库相对 `#Lline`
格式，不删出处。最终差异无 whitespace 错误。

[首次发布](assets/channel-presets-20261105/browser-published-settled.png) ·
[Kimi 接入回执](assets/channel-presets-20261105/browser-kimi-connection.png) ·
[配额历史与未知状态](assets/channel-presets-20261105/browser-quota-history.png)。

## 保持开放

EXP-01/02 的 OpenCode/TypeSafe、模型发现选择、端点测试及 OAuth 流程补全；
EXP-03/05–13 的绑定生命周期、批量导入、请求/金额限制、Gemini、Antigravity、Devin、
原生 WS、多轮兼容与亲和仍需实现。真实供应商账号和实际客户端资格不由本地 PASS 代替。
