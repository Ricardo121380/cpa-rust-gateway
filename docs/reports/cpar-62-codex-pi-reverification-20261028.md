# #62 当前共同候选 Codex/Pi 本地受控复验

日期：2026-10-28（Asia/Shanghai）。**切片结果 FAIL / BLOCKED，不能标 PASS。**
Pi 三场景、Codex 未资格拒绝以及独立运行的 Codex 失败/取消场景通过；
Codex 正常场景两次在首个 app-server 的 EOF 后退出阶段超时，另一次在 thread/start 超时。
跨 PID resume 未执行，默认七场景整套没有通过。原始 RED、完整日志与私有回执均保留。

## 基线、修改与验证身份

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

## 真实客户端与隔离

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

## 实际验收矩阵

[actual-results](assets/cpar-62-codex-pi-reverification-20261028/actual-results.json) 包含逐请求
Request/Attempt/独立receiver/response/Usage source/ledger/C4关系；原始请求和完整C4仅在私有output。

| 场景 | 本轮结果 | 实际证据 |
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
两项一秒取消诊断均为true，只是本轮采样，不是产品SLA。

## 原始 RED 与定位边界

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

## 字段、同源性与未覆盖内容

[字段摘要](assets/cpar-62-codex-pi-reverification-20261028/field-observations.json)保留逐请求presence与计数。
已发送Codex请求中的namespace、web_search(false)、parallel=true、summary-only、C4、非assistant IDs
按当前受控装配处理；C4在本地精确加密读回、不转发，foreign owner/wrong Attempt的既有断言保持。
首轮标准场景的4条correspondence已由Rust生成并核对，但缺完整standard成功回执。

namespace子工具、hosted search均NOT_CALLED；parallel=true不是同响应并行批次执行证明。
Pi仅验证同PID显式历史；Codex跨PID resume被本次退出问题阻断。
实际CLI未调用网关previous_response_id、compact或WS；严格lineage和独立资格保持，
不把#69控制或#70普通亲和的已有实现、历史合成测试解释为本轮这些能力的实际CLI验证。
C1–C6及历史RED未改写，也没有撤销stock/固定Build默认拒绝。

## 检查、审查与证据保全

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

## 复现与整票状态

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
#62原生blocked-by=#61。本轮没有push、PR、GitHub状态/依赖变更、真实Provider、真实凭据、部署或发布。
**本轮切片未PASS；#62整票OPEN/PARTIAL/BLOCKED，首版未READY，cost_in_usd_ticks仍NOT_ADMITTED。**
