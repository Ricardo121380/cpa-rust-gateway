# 共同集成、安全维护与管理控制台接入

日期为2026-11-03（Asia/Shanghai）。本地共同集成和隔离预发布准备完成。
工作树为`worktrees/cpar-parallel-70-71-integration-20261025`，分支为
`feature/parallel-70-71-integration`，schema42。

同日后继已从`d07d897c`完成native ARM64 release和`new-vps`独立staging安装、退出/重启、data运行代采用及WebUI发布。
[目标主机记录](arm64-staging-20261103.md)另行固定本次binary和验收身份；下述本地Full与浏览器证据继续绑定原执行来源。

## 来源与交付

| 来源 | 固定身份 |
|---|---|
| 开工共同HEAD | `08e5ed89c66965c5cdcdb1692ac533003ede72a6` |
| #61/#63来源 | `7a7c8eb7ed1fc418fab342dd33baa39256f0a8fb` |
| #62来源 | `c6cf42b5764a575d3ff466f4bc775c5aec9d9d95` |
| [WebUI PR #76](https://github.com/Ricardo121380/cpa-rust-gateway/pull/76) | `8055d1df393f4aab3ff4338049c670fe5658052a` |
| 三路共同合并 | `3fb8bdccb6f27a352a980c99b15137ada6d14368` |
| Rust安全维护 | `dc83c1f2` |
| 完整门禁候选 | `4714db30460734833d8b986e297577a5a483e42b` |
| 前端后继实现 | `86594f99cb2ad13f278795cf41da4cba3dca8acf` |

保留三个来源父链。唯一合并冲突位于协作日志，双方历史条目完整保留。
#61/#63生产failed JSON Usage修复和恢复记录已纳入；#62有效EOF现场已纳入，生命周期仍为PARTIAL/NOT_FIXED。
旧失败、原始运行身份与计数保持原日期。

Rust锁文件更新为zstd0.13.4、zstd-safe7.4.0、zstd-sys2.1.2+zstd.1.5.7、crypto-bigint0.7.10，
其必要ctutils依赖为0.4.8。现有`cargo deny`和`cargo audit`通过，advisory ignore为空。

## 控制台运行

`web/console`从当前OpenAPI重新生成类型和操作头，适配已有Endpoint请求策略字段。
`npm start`提供四个固定构建资产，并把同源`/admin`请求代理到HTTP回环管理监听器。
代理先验证Host、Origin和Sec-Fetch-Site，再设置目标Origin；认证、CSRF、配置版本、If-Match、
ETag、错误状态和响应流继续由现有管理链处理。控制台仅绑定回环地址。

运行命令、管理员初始化和SSH tunnel见[控制台README](../../web/console/README.md)。
[systemd模板](../../deploy/systemd/cpa-rust-console.service)提供独立Node服务。
Rust构建独立于npm，部署手册已校正API发布运行代切换、资源列表及六个凭据文件。
正式安装前需核对目标机Node路径、账号、目录、原服务和备份恢复点。
本地预发布包已在独立目录解包，直接用Node启动并通过代理读回一份生效版本和一份草稿。

2026-11-03通过既有`new-vps`别名完成只读主机核对：Linux ARM64、`/usr/bin/node`22.23.1，
现有CPAR服务active，18180/18181正在监听；旧Go CPA服务inactive。
当前release目录标记为`b0cf36e`，该目录仅见gateway文件，目录名本身不提供source/binary绑定证明。
后续工作按现有CPAR升级安排。预发布拟用19180/19181与控制台8790、独立state/credential/release目录；
相应端口和staging unit在检查时均未占用。具体主机核对回执与两份隔离unit在容器维护目录`staging/`旁保留。

总览成功率现在直接使用后端summary值；空历史显示未知，取消和未知结果按后端口径处理。
Vitest升级为4.1.12，移除了原mock/worker工具链的高危公告来源。

## 验证

[固定来源的检查汇总](assets/release-console-integration-20261103/summary.json)分别记录各次执行。

| 检查 | 结果与范围 |
|---|---|
| 完整门禁 | `4714db30`上44/44；Rust1754通过、0失败、23忽略；[Full回执](assets/release-console-integration-20261103/full-report.md) |
| 前端后继 | `86594f99`上类型检查、20项client测试、2项真实HTTP proxy测试、生产构建、生成类型和CSP检查通过；[日志](assets/release-console-integration-20261103/console-final.txt) |
| 真实浏览器 | Ego Lite运行构建产物，连接默认非测试gateway及独立合成状态：首次登录→强制改密→重新登录→创建首版本→验证/发布→创建草稿均通过 |
| revision | 创建资源201并取得rev-1；旧revision再次写入409，确认未创建第二条资源 |
| 并发读取 | 12个请求明细/summary查询全部200；此限定场景未复现PR中的并发500 |
| 前端状态 | 捕获的流程运行错误和CSP违规为空；localStorage/sessionStorage均为空；新文档要求重新登录；更新后空历史不显示100% |
| 重启 | 原隔离网关正常退出后，新serve进程采用同一状态，已发布版本及草稿仍可读 |
| 文档检查 | 7/7通过；[文档回执](assets/release-console-integration-20261103/docs-report.md) |
| 独立审查 | Standards和Spec静态审查未发现新增proxy运行问题；Standards提出的roadmap状态遗漏已补齐 |

后继至`86594f99`仅修改前端runner锁文件和成功率展示，Rust/Cargo/toolchain输入与Full候选相同。
Full结果仍绑定原执行身份，前端后继使用自己的检查记录。
演练未配置真实上游或账号，后台Provider任务显式关闭。

## 仍需处理

- npm运行依赖审计0漏洞。开发生成器`openapi-typescript → @redocly/openapi-core → minimatch`
  仍有[一条中危公告链](https://github.com/advisories/GHSA-g3hv-75wg-m249)，npm按3个包报告moderate。
  全依赖审计保留该结果。旧版生成器候选的类型比较失败且引入2项high，已恢复原组合，未加入忽略或审计过滤规则。
- 原控制台说明中的复制组件许可确认工作仍待完成，公开分发前需核对具体来源和许可。
- #61成功额外字段与Codex必需声明/历史的固定Build资格、#63可见历史续轮仍待补齐。
  #65的本次failed JSON来源恢复已有原402项记录，成功元数据差额按后续实际准入处理。
- #62原生Codex watcher/FSEvents退出问题仍待解决；当前没有重跑三客户端真实资格。
- 后继已完成独立ARM64 staging安装；#66正式交付/远端门禁、#67真实Provider验收和现有CPAR生产升级切换待执行。
  本报告原操作为本地合并、构建、隔离验证和部署准备；后继主机运行以单独回执为准，GitHub远端内容保持原状态。

容器维护目录`maintenance/2026-11-03-release-console-integration/`保留完整日志、源码/制品摘要、
截图和工作树保全记录。合成状态和测试凭据仅在本地私有output目录，未进入Git。
