# #62 当前共同候选 Codex/Pi 本地受控复验

日期：2026-10-28（Asia/Shanghai）。**最新一次完整默认验收FAIL：Codex自然退出再次超过5秒。**
[CPA对照与driver修复续报](cpar-62-cpa-reference-driver-fix-20261028.md)记录精确端口/loopback直连修复、
中间七场景PASS与最终RED；原有启动/退出可靠性问题尚未修复。

2026-10-29的[有界EOF取证](cpar-62-eof-pending-diagnostic-20261029.md)运行3次codex-standard，
均通过严格门和跨PID resume，但未复现超时；观察器时钟错误导致未取得native sample。
时钟修正仅完成无害进程验证，未增加第4次CLI。本轮没有新的七场景结果，既有RED与NOT_FIXED状态保留。

以下为历史续轮单次默认七场景及严格成功门PASS_LOCAL_CONTROLLED的原始记录。
跨 PID resume 已在这次完整运行中真实完成。#61 前置保留，#62 整票仍 OPEN/PARTIAL/BLOCKED；
本地受控结果不代表 stock/固定 Build、真实 Provider、首版 READY 或费用准入。

后续[根因续查](cpar-62-fsevents-root-cause-20261028.md)确认：历史`localhost:*`规则与系统本地代理重叠，
直接外网拒绝探针不能证明间接外发被阻断；原日志存在featured-plugin元数据HTTP401。
以下历史七场景PASS保留其功能/记账判据，**不作为完整间接外发隔离证明**；
该元数据事件本身不等于真实推理Provider请求。当时的新诊断只允许自有loopback端口；后继driver修复见上方续报，历史结果不重标。

## 续轮：最小隔离定位与未改动候选的完整复验

本次从 `f348fd102e281afb22fd5fd0531c3500c409f914` 继续，实际 root/branch 与任务书一致，dirty 为空。
没有新增 driver、测试或产品源码修改。源码/脚本/构建输入679项与 `7ef730558a13b7454634c6d898a6c907baf34444`
逐文件 SHA256/mode 一致；gateway binary、driver、Cargo.lock 和原生 Codex 哈希均与首轮相同。
[续轮身份](assets/cpar-62-codex-pi-reverification-20261028/lifecycle-client-identities.json)绑定本次 HEAD/tree、
实际版本及加载依赖；12564项安装条目与首轮相同且本次运行前后不变。

继续定位使用7次无 turn 的独立 Codex 最小启动实验，以及4次下层 C/FSEvents 调用。
每次使用 lane TMPDIR 内的新目录、独立 HOME/CODEX_HOME 和相同外发/读写限制；Codex 的20秒 RPC、
5秒自然退出时限均未改变。无 turn 的7次本地接收端请求数全部为0，外发/真实 HOME/外部写入探针全部通过。
没有真实 Provider、账号配置或真实凭据参与。

| 最小实验 | 观察 | 结论边界 |
|---|---|---|
| 仅 initialize/initialized 后 EOF | 自然退出约0.038秒 | 单纯 stdio EOF 并非每次都阻塞 |
| 加一个持久 thread/start，无 turn，基线两次 | 启动10.921秒/9.722秒；退出3.846秒/超过5秒 | 无工具、无推理也能复现退出 RED |
| 预建私有技能目录的两次对照 | 启动2.111秒/5.022秒；退出3.918秒/超过5秒 | 补目录不是已证实修复，不进入正式 driver |
| 原基线加只读启动采样 | 一次启动12.590秒、退出超过5秒；随后一次2.193秒、退出0.658秒 | 原生生命周期存在波动；不把自行恢复算修复 |
| C 探针只注册自己的空目录，保持同一 Seatbelt 规则 | 前三次 FSEventStreamStart 超过5秒，后一次0.048447秒返回 | 延迟可在无 Codex/Python RPC/网关时独立发生；未查明服务端深层原因 |

新样本 `minimal-thread-startup-sample-893953c8` 在 thread/start 等待期间显示
`FileWatcherSubscriber::register_paths → … → semaphore_wait_trap`，同时 FSEvents 线程处于
`FSEventStreamStart → register_with_server → f2d_register_rpc`。
其退出 RED 与早先样本同样包含 `FileWatcherSubscriber::drop` 等待。
固定源码的注册/注销在同步锁内调用 notify watch/unwatch，与这些停点一致。
安装 native 中确有 revision 字符串 `979011409de0a60b52f179721948e65531d26144`；
源码快照及哈希保留，但这不是独立重建的 source-to-binary 证明。

**已定位到原生文件监听器/FSEvents 同步注册的延迟路径；完整根因仍为 UNKNOWN。**
新最小场景没有重现原先那一次20秒 thread/start 超时，所以不能断言那次超时已经证明同因；
也没有锁拥有者闭环证据，不能称为永久死锁。没有证据支持 driver 内的因果修复，
因此没有加等待、重试、强制退出后报成功、关闭能力或修改全局客户端/系统配置。
[隔离诊断摘要](assets/cpar-62-codex-pi-reverification-20261028/lifecycle-isolation.json)保留全部新 RED、
每次自然退出与清理后退出的区别、样本及私有原始材料清单哈希。
诊断 probe.py 是最终快照；最初5次执行时尚无可选启动采样线程，未补称其执行前已有源码哈希。

在未改动的最小基线再次完成自然退出后，执行**一次**默认七场景（无 `--case`）加
`--require-codex-success`。运行名 `lifecycle-recheck-4f7ad9c4`，外层与 harness 均 exit0，
耗时62.091秒，七场景全部完成，严格成功门6/6 PASS，未缺失回执。
这次 PASS 与前述 RED 并列保存，不清除或覆盖它们。

| 本次场景 | 结果 | 关键观察 |
|---|---|---|
| Pi standard | PASS_LOCAL_CONTROLLED | read→bash 两个相关工具、结果42、后续问答；3个 stop 回合，5个公开200/独立receiver/Attempt/Usage/ledger |
| Pi failure | PASS_LOCAL_CONTROLLED | error；1个独立receiver/Attempt/Usage/ledger，已知input20/output7 |
| Pi cancel | PASS_LOCAL_CONTROLLED | PID91478同PID中abort，peer close=1、lease=0；释放观察上界15ms，Usage/ledger=0、费用UNKNOWN |
| Codex unqualified | PASS_REJECTION | 原装配400负探针；独立receiver/Attempt/Usage/ledger=0，不是正向兼容 |
| Codex standard | PASS_LOCAL_CONTROLLED | PID91511→91540；两个进程自然exit0，3个completed回合、真实跨PID磁盘resume、5个公开200及对应独立记账 |
| Codex failure | PASS_LOCAL_CONTROLLED | PID91569正常exit0、failed；独立receiver/Attempt/Usage/ledger各1 |
| Codex cancel | PASS_LOCAL_CONTROLLED | PID91600同PID中interrupt，peer close=1、lease=0；释放观察上界6ms，最终自然exit0，费用UNKNOWN |

Codex 原生 exec_command 返回的工具 session id 为43334；write_stdin使用该实际id输入`1\n`，
确认工具exit0、`result.txt`字节为`42\n`。session id不冒充工具OS PID。
两个 app-server PID恢复同一 thread `01a1812d-5d30-7913-80ef-d70848a2054e`，恢复后公开请求携带
两个先前工具及完整结果，Rust tool_loop oracle记录`disk_resume=true`、`pass=true`。
5个公开请求均有独立receiver/Request/Attempt/Usage source/ledger对应和逐项C4 presence/readback断言；
仍区分HTTP EOF与完整SSE语义终态。两个取消测得的一秒内释放只是诊断样本，不建立产品SLA。

本次 Pi 三个场景各捕获1336个有效ESM URL，均绑定文件哈希；Pi AI0.84.3与OpenAI Node6.40.0
均由本次加载集合确认。首轮cancel的1个不完整URL仍在原记录中保持UNKNOWN。
本次完整结果见[续轮验收](assets/cpar-62-codex-pi-reverification-20261028/lifecycle-recheck.json)，
字段范围见[续轮字段](assets/cpar-62-codex-pi-reverification-20261028/lifecycle-field-observations.json)。
namespace子工具、hosted search和真正并行批次仍NOT_CALLED；网关stored/compact/WS仍未做实际CLI资格验证。
#61 native companion仍UNKNOWN/BLOCKED_BY_61，cost_in_usd_ticks仍NOT_ADMITTED。

本次增量只有本报告和专属脱敏JSON。所有首轮私有原始run保留；新最小实验复制到
`output/client-recheck/diagnostics/minimal-lifecycle/runs/`，新完整run的529个文件复制到
`output/client-recheck/raw/lifecycle-recheck-4f7ad9c4/`，并逐成员生成SHA256清单。
源文件策略、文档门禁与独立规范/规格审查记录在
[续轮检查](assets/cpar-62-codex-pi-reverification-20261028/lifecycle-quality-review.json)。
规范审查0项问题；规格探子已核范围0项问题，但最后校验脚本语法错误使两项数据核查未完成；
主代理逐项补完了全部14条字段投影和独立receiver ordinal/response_id对应，全部通过，未补称独立审查完整完成。
本次没有产品运行链变化，Full不重跑，也不把旧Full重新绑定到本次结果。
未push、修改GitHub状态、部署、发布或更改另一会话共享源码。

## 首轮历史记录（保留原始 FAIL/BLOCKED）

以下为续轮之前的五次实际runner记录：首轮默认七场景失败，两次正常场景停于EOF退出，
另一次停于thread/start；当时跨PID resume未执行。以下首轮断言不替代上方续轮新结果。

### 基线、修改与验证身份

实际工作树为 `worktrees/cpar-62-codex-pi-recheck-20261028`，分支
`feature/62-codex-pi-recheck-20261028`；开始时 HEAD 为
`8b1b6d3397ec718f9c1066f4f4e76f1e2b186640`，dirty 为空。
未重建、reset、clean、stash 或整体暂存，也没有修改另一会话工作区。

唯一代码增量提交为 `7ef730558a13b7454634c6d898a6c907baf34444`，tree 为
`b39bcadb0f9e5489d540bd940dd7a4bf964f7d73`：

- `scripts/acceptance/cpar62-cli.py` 给清空继承变量后的 harness 环境补上规范化的 TMPDIR，
  与已有 Seatbelt 写入根一致；客户端自身已有的 case/tmp 隔离不变。
- `scripts/acceptance/test_cpar62_cli.py` 新增 mock 环境回归，原实现实际 FAIL（TMPDIR=None），
  修复后包括既有 C4 判据共4项 PASS。此项是 Python harness 回归，不冒充真实客户端执行。

没有产品 Rust、共享 cli.rs/http.rs/oracles.rs、Provider、协议、迁移、Cargo.lock、
工具链、cpar65 公共驱动或全局状态文档变更。尚无复现证据要求修改这些共享文件，故未发起共享变更。

五次实际 runner 调用使用同一受测 HEAD、driver、manifest/lock 和 gateway test binary；
679项源码/脚本/构建输入在运行后逐文件 SHA256/mode 一致。
完整列表私存，摘要见 [candidate-binding](assets/cpar-62-codex-pi-reverification-20261028/candidate-binding.json)。

| 对象 | SHA256 |
|---|---|
| gateway test binary | `906e027c14fdfa1956a8f2ba2677b69075d2a6bd2344ca9814eb7e984ce521bf` |
| driver | `083675cf7cfe88ab7420da90d579f68f99c1e436cb831417570a0c5e497198b5` |
| Cargo.lock | `3b0c82a72bea2fba0b9de42ff4fa6083d08b42fb2a7ba1a33d007807079de445` |
| 实际 Codex native | `12ac11d2c7eee27cfae34393986d7b7c9ed0dea537cb749831cdd7033893e6de` |

编译使用固定 Rust/Cargo 1.97.1、本树 preparation.json 中的专属 CARGO_HOME、target、TMPDIR、
jobs=2。`cargo fetch --locked` exit0；冷缓存预构建 exit0，171.406秒。
driver 的300秒构建、160秒 harness、20秒 RPC 和5秒正常退出窗口均未扩大。
不是 release binary、OCI、独立可重复构建、远端 CI 或固定服务验证。

### 真实客户端与隔离

[运行身份](assets/cpar-62-codex-pi-reverification-20261028/client-identities.json) 来自 Seatbelt 内的实际版本执行：

| 入口 | 实际结果 |
|---|---|
| `/opt/homebrew/bin/codex` 与 native app-server binary | 两者均 `codex-cli 0.161.0` |
| `/opt/homebrew/bin/pi` → 原版 `@earendil-works/pi-coding-agent/dist/cli.js` | `0.84.3`，此入口执行推理 |
| Pi package 声明 `dist/bundle/cli.js` | Node执行版本探针 `0.84.3`，未替代实际 shell 入口 |
| `/opt/homebrew/bin/node` → Cellar/node/26.8.2/bin/node | `v26.8.2` |

Pi standard/failure 的 ESM 记录各1336个URL，均可绑定实际文件哈希；cancel捕获1177条，
其中1176条可绑定，另1条为不完整路径，未解析项保持UNKNOWN。已绑定文件哈希及未解析条目私存，
不把整个取消场景的加载记录声明为完整。
standard/failure 实际加载的私有 Pi AI 为0.84.3、OpenAI Node为6.40.0；
取消场景未观察到相同 OpenAI Node 模块集合，不把前两场景的加载结果推广给它。
只辨识 only-my-pi 链接，未执行其 CLI 或以 SDK 代替 CLI。
12564项安装文件/链接在五次 runner 各自前后均一致，没有更新全局安装。

独立启动前预检及各实际场景重复证明：非loopback IPv4/IPv6、真实用户目录读取、
临时区外普通写入均被 EPERM 拒绝。外层 Seatbelt 和原PTY设备例外保持。
客户端只获 runner 生成的独立 HOME/config/session/state/tmp/work 和合成凭据。
未更改当前 agent 的 HOME/CODEX_HOME，未读取真实账号配置，未请求真实 Provider。
版本探针的临时 HOME 引发 Codex PATH helper alias refusal warning，版本 exit0；警告哈希保留，
未把此 warning 推断为此次退出超时原因。

### 实际验收矩阵

[actual-results](assets/cpar-62-codex-pi-reverification-20261028/actual-results.json) 包含逐请求
Request/Attempt/独立receiver/response/Usage source/ledger/C4关系；原始请求和完整C4仅在私有output。

| 场景 | 首轮结果 | 实际证据 |
|---|---|---|
| Pi standard | PASS_LOCAL_CONTROLLED | 三个stop回合，ready→read(41)→bash加一/写入/读回42→回答→后续问答；5个公开200、独立接收/Attempt/Usage/ledger各5 |
| Pi failure | PASS_LOCAL_CONTROLLED | 一个独立接收/Attempt，唯一失败终态，Usage/ledger各1、已知20/7；客户端error界面零计数的既有限制保持 |
| Pi cancel | PASS_LOCAL_CONTROLLED | PID58009收到delta后abort，在同PID存活期间peer close=1、lease=0；Usage/ledger=0；释放观察上界12ms |
| Codex unqualified | PASS_REJECTION | 原装配400/ClientRequestError；独立receiver/Attempt/Usage/ledger均0，不算兼容通过 |
| Codex standard | FAIL / PARTIAL | 首轮PID58104已完成两工具和两个completed回合，实际4个200及receiver/Attempt/Usage/ledger各4；EOF退出超时，没有第5个resume请求和正式完整observations |
| Codex failure（单场景） | PASS_LOCAL_CONTROLLED | PID65395、正常exit0；failed且willRetry=false，无工具执行或重发；receiver/Attempt/Usage/ledger各1 |
| Codex cancel（单场景） | PASS_LOCAL_CONTROLLED | PID65563、interrupted，正常exit0；同PID存活期间peer close=1/lease=0；观察上界12ms，Usage/ledger=0 |

默认七场景调用 `qualification-d76eb82f` 在 Codex standard 失败后中止。
随后只对未执行的 Codex failure/cancel 独立取证，没有把分散场景拼称默认整套PASS。
两个独立调用未启用 `--require-codex-success`，其缺少standard回执所致的成功gate FAIL保留；
它们只证明各自对应的失败/取消判据。

Pi standard 另有background400负探针，故durable Request/Finished各6；其真实CLI请求仍是5。
401鉴权负探针与正常请求分列，不产生上游增量。
每个可观测成功/失败Usage均为Measured/Inclusive、input20/output7，并以真实ID关联唯一账本。
取消没有终态Usage不等于零成本，费用为UNKNOWN；成功native companion仍UNKNOWN/BLOCKED_BY_61。
两项一秒取消诊断均为true，只是首轮采样，不是产品SLA。

### 原始 RED 与定位边界

| 运行目录后缀 | 目的 | 结果 |
|---|---|---|
| `qualification-d76eb82f` | 首次默认七场景，严格Codex成功门 | 外层exit1、harness101；首个app-server关闭stdin后5秒未退出 |
| `codex-diagnostic-e587f9b3` | 保持代码/参数，准备在第二个completed后采样 | 外层exit1；initialize后thread/start在20秒内未返回，没有进入预定采样点 |
| `codex-stack-5d881866` | 按启动和completed阶段进行只读sample/lsof采样 | 外层exit1；再次复现EOF后5秒退出超时，取得启动及收尾线程栈 |

首轮Codex真实native工具 session id为3089。exec_command读到seed41；write_stdin使用该session id
输入`1\n`；commandExecution确认completed、exitCode0，结果文件原字节为`42\n`。
这个session标识不是已独立核验的工具OS PID。两个turn均有idle/completed；RPC共69行，
无需要driver回复的server request、无额外第五个受控请求、无thread/resume。
因此可以记录工具与同PID问答观察，但完整tool_loop oracle因driver失败未执行，不能改称通过。
HTTP EOF与完整SSE语义终态按原契约分开，没有补写空行或把未观测EOF改为true。

采样的native PID63183在已完成回合后的770个采样点中，相关worker栈包含
`FileWatcherSubscriber::drop → … → _dispatch_semaphore_wait_slow → semaphore_wait_trap`。
固定Codex revision `979011409de0a60b52f179721948e65531d26144` 的file-watcher源码
说明该Drop进入remove_subscriber/reconfigure_watch，移除已有监听时调用watcher.unwatch；
源码30357字节、SHA256 `3c48d5a5e44087a08967d7078d6802c5c928f85819b4b6db9e97b7034827f0fc`。
这支持将收尾停顿定位到原生文件监听器路径；尚未证明具体FSEvents/OS锁原因，也没有证明
thread/start超时与它同因。当前机器负载较高只作环境观察，不作根因判定。

没有扩大时间窗口、增加隐藏等待、强制终止后伪造exit0、关闭能力或更改原客户端安装。
超时后的SIGTERM/SIGKILL是原driver清理，不算正常退出或成功续接。
当前证据不足以提出有因果依据的网关或driver退出逻辑修复；继续推进需要独立定位固定客户端
文件监听器/OS生命周期问题，或另行明确客户端/环境调整范围。该问题解决后仍须重跑默认七场景和严格gate。

诊断详情及私有日志哈希见 [diagnostic-findings](assets/cpar-62-codex-pi-reverification-20261028/diagnostic-findings.json)。
当前[官方app-server文档](https://learn.chatgpt.com/docs/app-server)用于核对RPC生命周期；
没有提供本固定0.161.0退出超时的修复保证，当前文档不替代上述固定二进制和实际采样。

### 字段、同源性与未覆盖内容

[字段摘要](assets/cpar-62-codex-pi-reverification-20261028/field-observations.json)保留逐请求presence与计数。
已发送Codex请求中的namespace、web_search(false)、parallel=true、summary-only、C4、非assistant IDs
按当前受控装配处理；C4在本地精确加密读回、不转发，foreign owner/wrong Attempt的既有断言保持。
首轮标准场景的4条correspondence已由Rust生成并核对，但缺完整standard成功回执。

namespace子工具、hosted search均NOT_CALLED；parallel=true不是同响应并行批次执行证明。
Pi仅验证同PID显式历史；Codex跨PID resume被本次退出问题阻断。
实际CLI未调用网关previous_response_id、compact或WS；严格lineage和独立资格保持，
不把#69控制或#70普通亲和的已有实现、历史合成测试解释为首轮这些能力的实际CLI验证。
C1–C6及历史RED未改写，也没有撤销stock/固定Build默认拒绝。

### 检查、审查与证据保全

已完成：TMPDIR RED/GREEN（4项）、固定工具链锁定依赖和目标预构建、OS隔离预检、
默认严格runner与上述定向场景、源码策略、契约测试引用、增量whitespace及679输入稳定性。
文档门禁7/7与暂存秘密扫描通过。独立Standards为PASS（0 hard/0 judgement）；
Spec保留上述正常退出及resume缺口，未发现新增源码行为缺陷或越界；审查发现的1项P3报告精度问题
（Pi cancel的1177条捕获只有1176条可绑定）已更正并由主代理读回。完整结果记录于
[quality-review](assets/cpar-62-codex-pi-reverification-20261028/quality-review.json)。

本次只改driver及专属Python测试，无产品运行链变化，按准备报告不为形式重跑Full。
Full为NOT_RUN，旧44/44不重绑到本次结果；浏览器验收不适用后端driver修改。

完整五次run、安装清单、raw ESM、RPC/session/C4、诊断采样、构建日志与实际test binary位于：
`/Volumes/Asgard/Agentprojects/CPA-Rust/worktrees/cpar-62-codex-pi-recheck-20261028/output/client-recheck/`。
每次run目录全新；原临时目录保留，并复制到该lane私有raw下，以逐成员哈希绑定。
fixture临时SQLite随Rust fixture清理，完整数据库副本不在本次交付内；不把JSON导出称为数据库恢复证据。
Git仅交付本报告和白名单摘要/哈希，不提交完整C4、合成凭据配置、原始capture或数据库。

### 复现与整票状态

以下使用既有专属环境，新output必须不存在。预构建在runner前完成；执行失败不自动重试。

```python
from pathlib import Path
import json, os, subprocess, uuid
repo = Path('/Volumes/Asgard/Agentprojects/CPA-Rust/worktrees/cpar-62-codex-pi-recheck-20261028')
prep = json.loads((repo / 'output/client-recheck/preparation.json').read_text())
env = os.environ.copy()
env.update(prep['build_environment'])
subprocess.run(['cargo', 'test', '--locked', '-p', 'gateway', '--bin', 'gateway',
    'actual_cli_public_build_qualification', '--no-run'], cwd=repo, env=env, check=True)
output = Path(prep['future_output_parent']) / ('recheck-' + uuid.uuid4().hex)
subprocess.run(['/usr/bin/python3', 'scripts/acceptance/cpar62-cli.py',
    '--require-codex-success', '--output', str(output)], cwd=repo, env=env, check=True)
```

[GitHub只读回执](assets/cpar-62-codex-pi-reverification-20261028/github-readback.json)确认#61/#62仍OPEN，
#62原生blocked-by=#61。首轮没有push、PR、GitHub状态/依赖变更、真实Provider、真实凭据、部署或发布。
**首轮切片未PASS；#62整票OPEN/PARTIAL/BLOCKED，首版未READY，cost_in_usd_ticks仍NOT_ADMITTED。**
