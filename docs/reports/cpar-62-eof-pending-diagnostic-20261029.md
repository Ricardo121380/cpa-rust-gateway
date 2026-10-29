# #62 Codex EOF 等待阶段的有界取证

日期：2026-10-29（Asia/Shanghai）。**结果 PARTIAL / NOT_FIXED。**
按预先约定最多运行3次 `codex-standard`；三次严格门均6/6、均完成跨PID resume，
没有复现EOF或thread/start超时。但外部观察器存在跨进程时钟起点错误，未取得原生客户端pending EOF栈。
该诊断错误已独立复现并修正，用无害子进程验证；修正后没有启动第4次真实CLI。
历史EOF RED、原PID60275 thread/start RED均保留，不能由三次窄场景PASS宣布修复。
最新完整七场景仍是[2026-10-28最终候选FAIL](cpar-62-cpa-reference-driver-fix-20261028.md)。
#61前置保留，#62仍OPEN/PARTIAL/BLOCKED，费用NOT_ADMITTED。

## 受控范围与起点

实际root：`/Volumes/Asgard/Agentprojects/CPA-Rust/worktrees/cpar-62-codex-pi-recheck-20261028`；
branch：`feature/62-codex-pi-recheck-20261028`；开始HEAD：
`28bf95619293b6ab693678ec353714272a93bf70`，tree：`f09005ae93090ae6b6c2510c9ea4cc5e4378fb27`，dirty为空。
只修改本票driver、专属测试和报告，不修改共享Rust运行链、协议、Provider、Cargo锁、客户端安装或全局配置。
使用preparation.json的独立Cargo/TMPDIR环境；每次run为新目录，原始材料不覆盖。

新增可选 `--record-codex-lifecycle` 记录native PID、RPC开始/返回、stdin close、自然退出、
EOF deadline、首次清理及清理信号前后时间。记录文件放case目录之外，原生进程无权写入。
外部观察器在EOF后1秒尝试启动1秒sample；driver不等待sample，不通过采样延后清理。
不启用记录时仍为原 `stdin.close(); wait(timeout=5)`；启用时记录耗时从相同5秒预算扣除。
RPC20秒、exec65秒、harness160秒、build300秒和全部成功断言保持。

三次实际命令均为：

```text
/usr/bin/python3 scripts/acceptance/cpar62-cli.py --case codex-standard \
  --require-codex-success --record-codex-lifecycle --output <lane/tmp/runs/新目录>
```

原版CLI仍使用精确自有端口Seatbelt、独立HOME/CODEX_HOME与合成测试key。
每次外网IPv4/IPv6、其他实际监听的本地端口、真实HOME读取、profile写入均通过EPERM拒绝探针。
没有真实Provider、真实凭据、全局配置改动、push或GitHub状态变更。

## 三次原生运行：通过的是窄场景，不是根因修复

| run | native PID → resume PID | thread/start / resume秒 | EOF秒（首PID / 次PID） | 实际判据 |
|---|---|---|---|---|
| `eof-pending-e8417116` | 5733 → 5773 | 7.650691 / 7.636915 | 1.882860 / 3.255068 | 严格门6/6，3个completed，exit[0,0] |
| `eof-pending-e892217f` | 5840 → 5870 | 3.007375 / 1.883584 | 0.864523 / 0.713197 | 严格门6/6，3个completed，exit[0,0] |
| `eof-pending-e2a494ec` | 5942 → 5970 | 1.404338 / 1.610310 | 1.551067 / 0.232522 | 严格门6/6，3个completed，exit[0,0] |

时长使用同一worker内的单调时钟差值，未跨进程相减，仍然有效。RPC数字包含driver送出与接收开销。
每轮均有5个公开HTTP200/独立receiver/Request/Attempt/Usage/ledger，两个真实工具结果、`42\n`文件，
三个回合及同一thread的新PID续接。每条已知用量20/7，费用资格没有因此提升。
六个native PID均已回收。Pi只执行隔离版本身份检查，本轮没有Pi会话、Codex失败或取消场景；
未重跑默认七场景，因为还没有超时根因修复可验证。

## 观察器RED：Python跨进程时钟起点不一致

实际使用的 `/usr/bin/python3` 在本机将 `time.monotonic_ns()` 按进程重设起点。
首版观察器直接比较父进程的now与worker记录的deadline，错误地跳过了采样。
三次run没有任何native sample；不能说“采样没有看到阻塞”，只能说“目标栈未取得”。

独立父子进程探针保留了RED：父时钟区间263064250–316710000ns，子读数14126375ns，
不在父区间内。首版capture脚本和三份受测driver快照原样保留；已有回执没有回写成修正后的身份。
改为显式 `clock_gettime_ns(CLOCK_MONOTONIC)` 后，跨进程共享起点由回归验证。
事件增加clock标识，以免把两个版本的时间基准混用。

修正后的验证只使用自有无害Python进程，不使用Codex/Pi或Provider：

| 验证 | 结果 |
|---|---|
| 同PID真实sample | PID6277，采样调用至返回全部落在EOF与原5秒deadline之间；header PID对应；退出观察超时后5.000716秒进入清理 |
| 观察器故意阻塞8秒 | PID6282，driver在5.007763秒进入清理，观察器当时仍活着；目标已回收，随后仅终止自有观察器 |
| 专属回归初验 | 15项通过；覆盖跨进程时钟、落盘耗时扣预算、默认5秒、两个PID记录、记录失败仍发送清理信号，以及既有进程组清理竞态 |

验证脚本的5.5秒调度容差只判断无害进程的清理是否被观察器阻塞，未进入真实CLI成功判据。
原5秒EOF超时在两次无害实验中都确实触发。该验证证明观察器机制，不证明原生超时修复。
本批达到3次原生运行上限后停止；修正时钟后的driver没有真实CLI复验，不能借前版PASS补成最终源码PASS。

规范审查随后发现两个边界问题：记录本身耗尽5秒后，`wait(0)`仍可能接受已经结束的进程；
清理起点记录位于信号保护的try之外，记录时收到终止信号可能漏回收目标。
主线程先加入定向回归，得到17项中这2项FAIL的RED并保留源码/日志，再作最小修正：
剩余预算非正立即抛出原TimeoutExpired，清理记录移入原try保护。最终17项全部通过。
最终源码还重复验证了无害进程的真实sample与阻塞observer两种时序，原始初验保留；没有增加原生CLI运行。
规格审查没有发现新增缺陷；上述两处规范审查发现由主线程复现、修正和验证，没有声称修正后另做一次独立完整审查。

## 固定源码提供的定位线索

复核本地已保存的Codex revision `979011409de0a60b52f179721948e65531d26144` 与notify8.2.0源码。
相关Rust文件逐一匹配固定tree的Git blob；notify crate SHA256与固定Cargo.lock一致。
这些是固定源码证据，不是独立重建的native source-to-binary证明。

- `thread_start_task` 在返回RPC前await listener注册；`SkillsWatcher::register_thread_config` 使用已有subscriber。
- `WatchRegistration::drop` 同步调用`unregister_paths`。有效模式改变时，持锁调用notify的unwatch。
- notify的`unwatch_inner`执行`stop → remove_path → run`；只要仍有路径，就重新注册FSEvents流。
- 新流线程先调用`FSEventStreamStart`，再发送runloop握手；调用方同步等待该握手。因此退出时也可能出现注册RPC等待。

历史其他PID的sample存在`ThreadState::clear_listener → WatchRegistration::drop`等待，
同时另一个notify线程处于`FSEventStreamStart → register_with_server → f2d_register_rpc`。
这些只支持既有的监听器延迟路径，不代表本轮6个PID或原PID60275的现场。
现有快照仍缺stdio EOF到各shutdown方法的完整顺序与部分ThreadState实现，不补猜完整析构链。
没有当前RED栈支持修改CPA-Rust runtime或通过driver绕开监听器；本轮没有作此类修复。

## 同源性、存证与后续门槛

三次受测driver SHA256：`95c795265712f1b2dcd8ef28c7c2c398d5082e151d5622af6eb425d9d7e40f47`。
时钟修正初验driver：`4461d064514c225193adba5382d9a6a3528a41aa0616ae0c06f0af77d7c5dc22`；
审查边界修正后的交付driver：`2c633194130b4dfcee2f887b9caf8c390db245d77da3ca798aabbda301e98059`。
Codex实际0.161.0/native SHA256：`12ac11d2c7eee27cfae34393986d7b7c9ed0dea537cb749831cdd7033893e6de`；
gateway binary SHA256：`906e027c14fdfa1956a8f2ba2677b69075d2a6bd2344ca9814eb7e984ce521bf`。
原版Pi0.84.3（shell和declared bin分别检查）、Node26.8.2身份未变。
三轮分别冻结679项源码/构建输入，运行前后SHA256/mode一致；12564项安装记录未变。

[脱敏结果与身份](assets/cpar-62-codex-pi-reverification-20261028/eof-pending-results.json)保留每轮严格门、
时间、隔离、源码/客户端身份、时钟RED、修正验证和原始清单哈希。
私有原始RPC、日志、源快照及完整run副本位于本树
`output/client-recheck/diagnostics/eof-pending-20261029/`；复制后逐文件哈希验证，不打开任何原始SQLite。

适用检查：最终17项driver回归通过，`scripts/check.sh docs`七项通过，暂存diff空白检查和证据元数据核对通过。
本轮没有产品Rust运行链变更，没有重跑产品Full，也不借历史Full作为新证据。

下一轮必须使用修正后的观察器，仍先取得同PID、EOF已关闭且清理信号尚未发出的有效RED栈；
再按栈决定driver、Codex watcher或系统FSEvents哪一层拥有问题。
如果仍无法复现，保留NOT_FIXED，考虑独立固定revision诊断构建或第二台macOS的受控对照；
任何修改版客户端都不能作为原版CLI资格。
在有因果证据的最小修复及定向回归成立前，不启动默认七场景来证明可靠性。
