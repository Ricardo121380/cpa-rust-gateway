# 上线候选固化与生产库副本演练（2026-11-04）

> 后继状态见 [#70 Full修复与PR #76 WebUI验收](issue70-full-webui-20261104.md)：b11b2ca8 的 Full44/44通过，新console已部署staging。以下仍是9f495cbc候选、副本演练和原始Full RED的历史记录。

候选源码已固化，生产库独立副本的 **schema31→42 升级、加密恢复、新进程采用与旧版回退共299项检查通过**。
第三项WebUI采用[PR #76](https://github.com/Ricardo121380/cpa-rust-gateway/pull/76)最新核对版本
`6a78e18977648719d9e620ea79140d8d90cb5e59`，保留本地修复并已构建部署包。
**当前仍不是可直接切流的版本：本轮Full在#70并发容量测试失败，根因UNKNOWN。** 单独诊断通过不能替代Full。

本轮未push、合并GitHub PR、发布release、更新生产/staging服务、修改Caddy、切流或调用外部Provider。
报告中的副本不是synthetic；原始生产数据库和六份凭据仅保存在目标主机私有目录，没有下载到开发机或写入本报告。

## 1. 固定来源与制品

工作树：`worktrees/cpar-parallel-70-71-integration-20261025`，分支`feature/parallel-70-71-integration`。
入口HEAD为`9c660d54ad08fa191acd1188cf19f530f44f292c`及继承CommandCode改动；先完整保全，再分别提交：

| 本地提交 | 内容 |
|---|---|
| `b0deaeb2aa44ba61554450225e7006a72be4a62d` | 固化此前CommandCode兼容实现、测试、ADR及实测记录；SSE末尾空行通过精确文件属性保留 |
| `bc30b5d856a470db5e8cf937c973f42100b9c843` | 应用PR #76从已集成`8055d1df`至最新`6a78e189`的WebUI增量 |
| **`9f495cbcbf0a3dcfdc2d8bc89c576a4532215287`** | 修正新版通知面板的错误状态显示；本轮冻结并构建的候选 |

冻结时tracked工作树干净；原有两项文件权限差异在全量source overlay中保留，没有用reset/clean/stash改写。
全量冻结7454个输入，清单SHA为`9c22ba2ee8c678d60372e801c5ba49b88e8f34507bf605ae248e5c27b2ef9676`。
构建子集757项，与此前CommandCode实测构建子集共有的756项在内容、权限和symlink上逐项相同；新增仅`.gitattributes`。
见[输入连续性回执](assets/production-candidate-20261104/build-input-continuity.json)。

| 绑定 | 固定值 |
|---|---|
| Cargo.lock SHA256 | `6d34f9454586e3e9d27f48cdcc9a44f82c548114248f8b0a5544e2dd473d64ae` |
| 原生目标 / Rust | `aarch64-unknown-linux-gnu` / `1.97.1` |
| Builder image ID | `sha256:71b7567cd4bc34efbc0bb6ef22bc47c1dda5d8dec1dbdbf77b656ab59f05773a` |
| **新gateway SHA256** | **`812368d6fc0ed333c107c3f46dc8d5e7a8ae94242d9bbe0966dc1d36fccd6188`** |
| CycloneDX SBOM SHA256 | `b2a9b9cdf12858cbab272e2495752efa46592e7afaa02a21876043820736be2b`；310个components |
| 演练operator SHA256 | `73db67879447b3ab2a68bf1863b9e314301012b7cacae607e5445d6d115697a1` |

通过仓库`scripts/build-release.sh`原生构建；构建容器无网络，2 CPU/6 GiB；source清单在构建前后验证。
新binary的revision、Rust、target嵌入标记各核对一次且匹配上述值。
制品绑定见[manifest](assets/production-candidate-20261104/native-manifest.json)。
这是目标主机的ARM64候选，双平台发布、可重复构建、远端CI和正式发布仍未执行。
以前的三客户端实测继续绑定其原binary `2f19e24f…`；输入连续性不等于对新binary重新运行过客户端。

## 2. 生产快照与资产边界

目标主机`new-vps`。原生产运行库为schema31；取样使用有界SQLite Online Backup和固定读事务，
不能把运行中的WAL主文件单独复制当作一致快照。

| 快照内容 | 核对结果 |
|---|---|
| control.sqlite3 | 5,992,448 bytes，schema31，53张表；quick_check和foreign_key_check通过 |
| 非空历史 | 38个配置版本、38条Client Key记录、41条上游凭据、2553条gateway event、728条账本记录 |
| 运行时凭据 | 六份；与持久化凭据逐一相同；legacy master-key模式，active version 1 |
| 管理员数据 | 单独保存admin-auth.sqlite3；它不在control DB加密备份内 |
| 回退程序 | 保存实际生产旧binary，SHA `0b516c319d901f5a544f0ca9e10bf0338601ba4dc40c92ea6921bb0706fbc54b` |
| 启动与路由信息 | 私有保存原systemd unit、实际argv及Caddyfile摘要 |

主机私有保存位置：`/home/ubuntu/cpar-production-prep-20261104/source31`。
六份凭据包括management-key、management-csrf、backup-key、client-key-pepper、grok-build-cache-key、master-key；
本报告仅列名称和数量，不包含值或其独立指纹。
见[不含秘密的快照回执](assets/production-candidate-20261104/capture.json)。

## 3. 升级、恢复与回退实际结果

全部实际阶段在专用容器执行：`--network=none`、UID995/GID986、只读rootfs、cap-drop ALL、
no-new-privileges、无发布端口。只挂载本轮独立副本、只读凭据副本和固定程序，不挂载生产状态或Docker socket。
4个stock服务进程均正常SIGTERM退出0，PID消失，数据/管理监听释放。

| 实际阶段 | 结果与证据边界 |
|---|---|
| 纯迁移31→42 | 53张旧表逐一比较原列的稳定类型编码、行数和含重复行的集合摘要；全部保留。migration bookkeeping新增32..42共11行，原1..31行连时间戳保留 |
| 新列默认 | updated_count=0；usage_evidence_json保留unknown provenance/input_accounting；selection_policy=legacy；两个affinity列=NULL；request_policy_json={}，六项全部验证 |
| 新表 | 新增7张业务表为空；0039首次引入AUTOINCREMENT，同时新建空sqlite_sequence；目标61张物理表，没有旧表删除 |
| 迁移后的stock采用 | 新binary独立进程启动成功；management正确key200、无/错key404，数据端管理路由404，无Client Key的models401；同PID保持活跃。运行后没有任何表变化 |
| 凭据恢复 | 使用同一candidate的SecretStore和既有AAD格式核对41条upstream_credentials，迁移及恢复后均可解密；明文仅短暂驻留本进程，未输出或持久化 |
| 加密备份 | 从另一份未迁移schema31副本生成v2加密artifact；使用candidate公开store库，明确不是stock backup CLI。生成后source仍完全为原schema31内容 |
| stock HTTP恢复 | 新空restore-host经受保护POST preflight读取source_schema31及compatible=true；POST restores返回202/complete，生成schema42 restore-target |
| 恢复保真 | restore-target再次通过全部旧列/旧行比较、默认值和完整性检查；另配保存的admin-auth与六份外部凭据，由一个新的stock进程采用成功 |
| 失败保护 | 修改artifact末字节后preflight400且没有目标；已有restore-target时再次恢复409，目标未被替换 |
| 错配回退负例 | 旧binary读取独立schema42副本退出1；原库内容未改，监听未留下 |
| 正确回退 | 旧binary加原schema31一致快照及匹配外部资产独立启动成功。配置、凭据、Client Key、gateway event及管理员数据保持；继续schema31 |
| 原始保全 | 只读source31快照与保存旧binary保持原摘要；实际生产仍schema31，未升级或重启 |

加密artifact为5,993,965 bytes，SHA `b03ef0e4ebd5db79c73eb6485244aaca9f3861f7ef6fe8c133f7b8bf1563f7ae`，仍只在服务器私有目录。
最终[299项回执](assets/production-candidate-20261104/rehearsal04.json)全部PASS。

旧binary回退运行默认后台任务，期间`credential_refresh_state`和`model_catalog_failures`两张运行观察表发生变化，
不把回退后的整库描述为逐字节未变；生产快照及上述核心数据保留检查通过。
容器无外部网络，不能把这些启动/鉴权结果视为Provider健康或真实推理资格。
没有现有Client Key明文，因此本轮验证的是hash记录和pepper保持、401边界；没有伪造新key代替“旧key仍可用”。
管理员数据库保留也不等于本轮用原密码完成了浏览器登录。schema31没有的后续C4/M4 evidence不在本次非空恢复证明中。

## 4. 采用最新PR WebUI

在已合入的`8055d1df`上应用PR新增的92文件增量，不以整个PR树覆盖共同后端。
保留独立CSP server、固定loopback管理代理、生成API types/request_policy、Vitest4.1.12安全修复和后端success_rate显示。
唯一三方冲突在Overview，按新版布局保留后端成功率，避免空数据显示100%。

类型检查、25项单测、2项独立服务测试、build、bundle/CSP/契约check均PASS。
构建机Node26.8.2；独立部署包只需Node内置模块，包内含固定四个静态文件、serve-csp.mjs、README及manifest。
包SHA为`031b8665f10c866390df2e5c7a5d4f3a256983b9bfce36f9624dca6394a68055`。
本轮未替换8790旧预览、未部署正式console，也没有为新版做浏览器整体体验或目标机Node22运行验收；
第三项部署时使用这份PR版本继续验收。README原有beUI组件授权确认项仍保留，构建通过不表示该项已解决。

### Standards

独立审查发现1项P2：新AttentionBell在availability首次503/网络失败/无生效配置时把空数据当成全部健康。
违反通用Q组件“never fabricated data”的错误状态约定。
未发现新增凭据持久化或代理边界破坏；0项有实际后果的smell。
在`9f495cbc`中复用Q的错误展示并纠正按钮标签；5项实际渲染回归先RED后GREEN。

### Spec

独立审查发现1项错误实现，与上述P2相同；需求遗漏0、额外行为0。
最新PR全部增量已采用，差异均是要求保留的本地补丁。
首次失败、503、无配置、缓存刷新失败和pending状态已回归验证。

审查汇总：Standards 1项、Spec 1项，均指向同一P2并已修正；未遗留该项发现。
这不替代Full或浏览器验收。

## 5. Full失败及保留的RED

本轮`9f495cbc`运行`scripts/check.sh full`，在Rust tests阶段退出101。
gateway单测349 PASS、1 FAIL、5 ignored；失败项：

`runtime::batch_c::grok::routing_affinity::issue70_public_http_concurrent_capacity_releases_every_lease`

错误为向本机临时端口的`/v1/responses`发送请求失败；现有错误封装只保留顶层send错误，根因未捕获。
没有修改测试超时、断言、并发语义或生产路由实现。
一次原源码的package定向诊断PASS；该调用生成的package测试binary与Full的workspace binary不同，
故连同“只测一项”的环境差异一并记录，不能解释原Full失败，不能升格为Full PASS。
见[Full执行表](assets/production-candidate-20261104/candidate-full.md)和[单次诊断](assets/production-candidate-20261104/issue70-single-diagnostic.json)。

Full停止后的独立检查另执行：serve envelope、agent多轮/stream回归、source policy、secret scanner test、crate boundaries及supply-chain，均通过。
文档增量另跑docs检查；这些结果只补充当前候选证据，不改写Full FAIL。

其他脚本准备RED也保留：

- 原exe保全拒绝`/proc/PID/exe` symlink；后续仅对选定exe显式resolve，秘密文件继续O_NOFOLLOW。
- SSE末尾空行触发staged whitespace；保留合法SSE终止帧，用单文件属性准确声明格式。
- native cache preimage权限检查失败；修正为sudo只读摘要。operator链接薄LTO库失败后使用匹配LTO参数单独完成，gateway未重建或改写。
- rehearsal01：离线WAL-mode快照在只读挂载需要immutable读取；rehearsal02：operator受private umask影响缺少UID995执行权限。
- rehearsal03：漏算0039自动创建的sqlite_sequence，53张旧表比较已通过后保护停止；补精确内部表预期并验证为空。
- rehearsal04从新的原始副本开始完整执行299项并通过，没有删除前述现场或放宽旧数据保真断言。

## 6. 生产保全与下一步

[最终保全检查](assets/production-candidate-20261104/preservation-final.json)12项PASS：生产PID499070、staging PID1126820、
原console PID838875和Caddy PID2048292均保持原身份；原生产binary/unit、Caddyfile和私有source31快照未改。
生产与staging unit当前仍disabled，正式console unit尚未安装。

后续顺序：

1. **先解释#70 Full并发发送失败。** 保留本轮RED，取得足够诊断后最小修复，再让共同候选完整门禁通过；不以重复重跑碰运气。
2. **第三项使用上述PR WebUI部署候选并验收。** 检查实际目标运行时、浏览器登录/会话退出、侧栏/命令面板、统计/错误状态、管理接口读写及已有CR边界。
3. **形成具体生产切换单。** 固定binary/console摘要、配置范围、停止接入与最终一致备份时点、旧31库/旧binary回退组合，再执行获准切换。
4. **处理已核实的部署配置差额。** 当前Caddy仍把该域名的`/admin`及`/admin-ui`转到18181，没有IP matcher；
   与runbook的管理面不公开要求不一致。应按确定的访问方式接入独立console并限制管理入口，同时设置正式服务开机启动。
   本轮未获准改这部分共享状态，因此保留原配置并记录待执行。
5. **切换后做限定客户端冒烟和持续观察。** 沿已通过的CommandCode Pi/Codex基础工具/Claude D2+(none)范围；Grok Build资格与默认Claude thinking问题独立处理，不混作本次所有使用的前置。

上述部署、客户端新流量和公开入口变更不包含在本轮已经执行的副本演练内。
