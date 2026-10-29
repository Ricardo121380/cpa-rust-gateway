# #62 CPA 对照与受控 driver 隔离修复

日期：2026-10-28（Asia/Shanghai）。**结果 PARTIAL；最终候选默认验收 FAIL。**
已修复并验证 driver 的任意 loopback 端口放行、受控 HTTP 端点继承系统代理、超时输出丢失及新增启动转交的清理竞态。
原有 Codex 启动/退出超时没有修复：两次后继运行均在自然退出5秒门槛失败，不能用中间一次七场景 PASS 覆盖。
#61 前置保留；#62 整票仍 OPEN/PARTIAL/BLOCKED，费用 NOT_ADMITTED。

## 起点与修改归属

实际 root 为 `worktrees/cpar-62-codex-pi-recheck-20261028`，分支为
`feature/62-codex-pi-recheck-20261028`，开始 HEAD `87df5775a2d4eb18656f2c2a048348ba3eb414b1`，dirty为空。
只修改本票的 `scripts/acceptance/cpar62-cli.py`、`test_cpar62_cli.py` 和专属报告/证据。
共享 Rust runtime、协议、Provider、capture/accounting helper、Cargo锁和全局配置均未修改。
所有构建/正式运行使用 preparation.json 指定的独立环境；每轮保留新目录，不覆盖旧运行。

## CPA 有哪些相似问题，哪些不适用

对照固定 CPA v8.0.40 / `d946c4fba6fc9a5cfbca1f3d85184d62ad2fb683`，不是浮动 main。
检索6类问题/提交查询，精读4条记录；这一范围内没有找到直接修复 native Codex FSEvents 或 thread/start 的方案，
不能据有限检索宣称整个上游不存在同类问题。[固定来源与状态读回](assets/cpar-62-codex-pi-reverification-20261028/cpa-reference-comparison.json)。

| CPA 材料 | 核实结论 | 本票处理 |
|---|---|---|
| [watcher](https://github.com/router-for-me/CLIProxyAPI/blob/d946c4fba6fc9a5cfbca1f3d85184d62ad2fb683/internal/watcher/watcher.go#L124) | fsnotify v1.9.0；macOS后端是kqueue，监听配置/认证文件 | 和 Codex 的 notify/FSEvents 不同，不能直接移植事件去抖来修注册等待 |
| [#4358](https://github.com/router-for-me/CLIProxyAPI/pull/4358) | OPEN、未合并；处理网关 watcher 初始化失败并建议可禁用 | 不关闭 Codex watcher，不降低受测客户端能力 |
| [#6097](https://github.com/router-for-me/CLIProxyAPI/pull/6097) | OPEN、未合并；涉及服务 shutdown deadline 的起算时间 | 固定参考的 service_lifecycle.go 已在 deferred closure 内创建 deadline；本票EOF计时也从关闭stdin开始，无同一错误证据 |
| [#6534](https://github.com/router-for-me/CLIProxyAPI/issues/6534) | CLOSED / not_planned；上游HTTP/2连接静默失效后的SSE活性问题 | 不是零HTTP请求时的本机启动问题，不修改网关流超时 |
| [#7031](https://github.com/router-for-me/CLIProxyAPI/pull/7031) | CLOSED、未合并；代理不可用时是否允许回退的提案 | 仅借鉴代理选择必须明确的边界，不把未合并提案当已发布修复 |

真正适用的设计参考是 CPA 的 [NewDirectTransport](https://github.com/router-for-me/CLIProxyAPI/blob/d946c4fba6fc9a5cfbca1f3d85184d62ad2fb683/sdk/proxyutil/proxy.go#L102)：
显式 direct 会将 transport.Proxy 置空，空配置则代表 inherit。本票不移植Go代码；对应地，在重建的客户端env中
只设置 `NO_PROXY=127.0.0.1`，使自有HTTP endpoint直接连接。任何其他目的地仍由OS围栏拒绝。

## 先复现，再修 driver

全部原始记录/源码快照/采样/副本清单保存在本树私有
`output/client-recheck/diagnostics/exact-port-driver/`；脱敏结果见
[exact-port-results.json](assets/cpar-62-codex-pi-reverification-20261028/exact-port-results.json)。

1. **任意本地端口放行。** `egress-minimal-9dd3b78b` 创建两个自有空listener。
   原wildcard规则两个都可连接；单层exact-port只允许指定端口，另一个返回EPERM；
   把exact profile嵌入旧outer时exit71，`sandbox_apply: Operation not permitted`。
   没有连接真实系统代理或任何外部端点。
2. **启动关系调整。** Rust harness保留原outer Seatbelt，可信顶层runner通过私有文件请求启动controller；
   controller为原版CLI及其工具施加一次exact-port Seatbelt。请求只含固定case、目录、base和合成key，不接收任意命令。
   profile和启动控制文件在case可写目录之外。第二Codex PID继续使用同一profile。
   Pi可选TCP observer仍是可信controller中的诊断relay，不能称它继承了native围栏。
3. **每个case启动前验证。** 公网IPv4/IPv6、另一个实际监听的本地端口、真实HOME读取、profile写入均要求EPERM；
   真实自有端点的可达性由后续HTTP/receiver证据确认，避免探针抢占单连接诊断relay。
   版本检查使用deny-all网络profile。Seatbelt只接受`*`或`localhost`地址语法；尝试literal IPv4时exit65、
   客户端未启动，该RED单独保留。正式规则是`localhost:<case-port>`，不是全端口放行。
4. **网络路由RED。** 首轮 `exact-port-recheck-cd7b31ea` 的Pi三场景通过，随后Codex unqualified超过65秒；
   该case ingress/receiver均0。独立 `exact-exec-minimal-7f5f8435` 同样超时，native已发turn.started、
   反复报告连接失败；3/17/50秒sample已保存，没有据此将这次等待归为FSEvents。
5. **仅改变子进程NO_PROXY的两次对照。** 新独立目录中的 `exact-exec-no-proxy-646793ae`、`666d611a`
   分别约6.396秒、10.042秒结束，均仅有一个 `/v1/responses` 请求到自有固定400端点。
   这是负例路由到达证据，不是工具能力PASS。结合本机已有代理配置，可定位受控endpoint的代理选择问题；
   未采集历史连接路由，不能由此倒推原featured-plugin 401具体经由哪个socket。
6. **超时取证修复。** unqualified分支现在保存`communicate()`超时携带的部分stdout/stderr，仍exit1并抛错。
   没有把网络失败转换成预期400，没有扩大65秒时限。
7. **审查发现并复现清理竞态。** 两个独立进程组各等待5秒，controller可能先杀worker。
   无调度延迟对照未遗留native；加入明确记录的200ms worker清理调度延迟后，忽略SIGTERM的无害native确实存活，
   探针随后只清理自己的残留组。修复后相同延迟对照约0.258秒完成，worker exit143、native已被回收。
   worker收到supervisor终止时对native组立即强杀，仅用于失败清理；正常EOF自然退出5秒判据不变。
   后继审查又指出“已在清理中才收SIGTERM”的时序：`cleanup-probe-bad53e5b`复现native遗留，
   随后只清理自己的残留组；补上清理被SystemExit打断时先强杀并wait再传播退出后，
   `cleanup-probe-19d538b8`同条件约0.009秒回收native，worker仍exit143。两种时序分别纳入回归。

首次专项测试的cwd落在被禁止读取的仓库内，产生PermissionError，已保留RED后改为实际case work目录。
最终10项专项回归全部通过，包含真实Seatbelt子进程继承、profile不可写、启动失败日志/退出码传递、
65秒超时部分输出，以及忽略SIGTERM的独立native组清理；没有用真实CLI冒充单元测试。

## 正式验收结果：中间 PASS 和最终 RED 分开

| 运行 | driver身份 | 实际结果 |
|---|---|---|
| exact-port-recheck-cd7b31ea | 精确端口、未加NO_PROXY | FAIL；Pi三场景完成，Codex unqualified零HTTP并超过65秒；其后case未执行 |
| exact-port-direct-recheck-ce5e81a9 | `6e008ef677e74a0f57a0ae199833b2f86827d84ead2060a7b06de25abade840c` | 默认七场景PASS，严格门6/6；Codex PID37264→37297、三轮completed、自然exit[0,0]、真实跨PID resume |
| exact-port-final-1af861bf | `9e0f20a87bd3a479f0de22a938b23f1f6188b97608ba196166d863cf2685ab8d` | FAIL；Codex PID38534完成两轮后EOF超过5秒，无resume；严格门FAIL |
| exact-port-closeout-19feac45 | `bc35870119bb182fcc2dd2e707cd6f756b92bb5cc87deb8629848f5eaaf9af3d` | **最终交付候选FAIL**；补齐第二种清理竞态后的必要重验；PID54925仍在两轮后EOF超过5秒，无resume，严格门FAIL |

中间PASS的Codex标准路径5个独立接收/Attempt/Usage/ledger、实际exec_command及write_stdin和result.txt均通过原严格oracle。
Pi标准路径5个模型请求，另有原负例探针Request；失败各有一条已知20/7用量，取消仍无Usage/ledger并保留UNKNOWN费用。
两个客户端的失败与同PID取消均在中间完整运行验证，不由这些结果替最终版本补上未执行的case。

最终候选的逐项状态：

| 场景 | 最终候选 |
|---|---|
| Pi standard | PASS；三轮stop、两个相关工具、后续问答；5个模型请求/Usage/ledger，另有负例探针 |
| Pi failure | PASS；预期error、已知用量 |
| Pi cancel | PASS；同PID保持存活，取消释放上界19ms，Usage/ledger为0 |
| Codex unqualified | PASS作为原预期400负例；native exit1，无upstream，不是兼容成功 |
| Codex standard | FAIL；两轮completed、4个接收、result.txt=`42\n`；EOF5秒超时，无第二PID |
| Codex failure / cancel | NOT_RUN；前一case失败使原harness停止 |

最终RED没有pending阶段的新sample，不将它仅凭错误文本进一步指定为某个FSEvents函数。
此前[FSEvents报告](cpar-62-fsevents-root-cause-20261028.md)的结论继续有效：无Seatbelt/无Codex的C序列也有超时，
客户端逐路径同步重建会累积等待；系统服务内部原因和原PID60275唯一卡点仍UNKNOWN。
本轮修复不作用于该监听器，不声称系统可靠性恢复。`1af861bf`之后仅因审查复现了第二种清理竞态，
在修复及定向回归后重跑一次绑定交付源码；`19feac45`再次RED后停止，不为寻找绿色重复运行。

## 同源性、检查与范围

实际客户端仍为Codex0.161.0、原版Pi0.84.3、Node26.8.2，12564项安装记录在正式运行前后未变。
中间PASS与`1af861bf`的三个Pi case各1336个加载URL均能与冻结安装哈希对应。
最终`19feac45`中Pi standard仍为1336个完整URL；failure/cancel各截获1177个URL并各有一个截断路径，
其加载完备性保持UNKNOWN。首轮网络RED的Pi cancel为867个URL、一个截断路径，同样保留UNKNOWN；
不以安装未变或其他运行的完整加载记录替代当前case证据。

最终运行前冻结677项apps/crates/scripts及构建输入，执行后逐项SHA256/mode一致；另核对
`.cargo/config.toml`与`tools/quality-tool-versions.env`未变。与原679项记录对比仅本票driver和测试变化。
受测gateway binary SHA256仍为`906e027c14fdfa1956a8f2ba2677b69075d2a6bd2344ca9814eb7e984ce521bf`；
Codex native仍为`12ac11d2c7eee27cfae34393986d7b7c9ed0dea537cb749831cdd7033893e6de`。
所有新运行已逐文件哈希并复制到私有output；SQLite只在新工作副本打开，旧DB/WAL/SHM不再直接读取。

RPC20秒、自然退出5秒、exec65秒、harness160秒、构建300秒保持；没有放宽任何成功或记账断言。
规范/规格审查均完成，清理竞态的两种时序由上述RED/GREEN和新增回归闭合；后继核验与适用检查见
[检查记录](assets/cpar-62-codex-pi-reverification-20261028/exact-port-quality-review.json)。
没有产品Rust运行链变更，因此不借历史Full也不为driver修改重跑产品Full。
本轮未请求真实Provider、使用真实凭据、修改全局客户端/系统配置、push或修改GitHub状态。
