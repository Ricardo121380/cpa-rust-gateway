# #62 Codex 原生生命周期尾项：取得有效 EOF RED

日期：2026-10-30（Asia/Shanghai）。**取证目标完成，生命周期仍为 PARTIAL / NOT_FIXED。**
本轮实际运行2次 `codex-standard`，第2次取得首个有效同PID EOF RED后封存，未使用第3次额度。
失败PID77181的采样从stdin关闭后1.006571秒开始、2.521273秒返回，均早于原5秒deadline及首次清理信号。
现场定位到原生Codex的 `FileWatcherSubscriber::drop` 信号量等待，以及同PID的FSEvents注册RPC等待。
没有证明仓库driver缺陷；系统服务内部等待原因、完整跨线程因果链仍UNKNOWN，未作生命周期修复。
#62仍OPEN/PARTIAL/BLOCKED，#61前置、固定Build资格及 `cost_in_usd_ticks=NOT_ADMITTED` 保留。

## 起点、范围与受测身份

复用工作树 `worktrees/cpar-62-codex-pi-recheck-20261028`，分支 `feature/62-codex-pi-recheck-20261028`。
实际HEAD为 `bf1e368ba8e62626ef737af333b92f505e1649f1`，tree为
`90cfd6b14e8d964d3efb9265512b405236333149`；启动时dirty为空，没有交接HEAD之后的提交。
没有reset、重建、clean、stash、合入共同树或整体暂存。共同HEAD `08e5ed89c66965c5cdcdb1692ac533003ede72a6`
仅作定位，本次不改变共同树与共享状态文档。

| 对象 | 本轮受测身份；交付时保持 |
| --- | --- |
| `cpar62-cli.py` | SHA256 `2c633194130b4dfcee2f887b9caf8c390db245d77da3ca798aabbda301e98059` |
| Codex native 0.161.0 | SHA256 `12ac11d2c7eee27cfae34393986d7b7c9ed0dea537cb749831cdd7033893e6de` |
| gateway test binary | SHA256 `906e027c14fdfa1956a8f2ba2677b69075d2a6bd2344ca9814eb7e984ce521bf` |
| 最终私有观察器 | SHA256 `a062cbc9f26056f5a1bd8193ab01a31e11291274bb99b5f9be74670bfca8e6b3` |

本轮没有修改driver、专属测试、共享Rust运行链、协议、Provider、Cargo锁或客户端安装。
两个run的driver快照与交付文件字节相同，679项源码/构建输入的SHA256和mode在运行前后相同，
12,564项安装文件/链接记录均未变。旧三次标准场景受测SHA `95c79526…` 的PASS没有用于本轮结论。
本次首次在已修正时钟及清理预算边界的当前driver上取得原生CLI复验，结果是一PASS、一FAIL。

完整读取任务书、共同收敛报告、本树AGENTS、三份指定交接报告、preparation及#62实际CLI行为契约。
使用gh只读核对[#62](https://github.com/Ricardo121380/cpa-rust-gateway/issues/62)和
[#61](https://github.com/Ricardo121380/cpa-rust-gateway/issues/61)正文与native依赖：两票均OPEN，
#62仍blocked_by #61、blocking #66；#61仍由已关闭的#59/#60关联，并阻塞#62/#63。
正文updatedAt分别为2026-10-25T14:04:29Z和2026-10-24T14:12:59Z。没有远程写入。

## 新观察器与执行边界

私有新批次位于本树 `output/client-recheck/diagnostics/lifecycle-tail-20261029-517853a2/`。
批次准备始于10月29日，两次原生run发生于10月30日00:04–00:05 +0800。
旧 `eof-pending-20261029/capture.py` 的封存保护和旧目录均保持，旧批次逐文件SHA256、mode、链接复核一致。

使用preparation中的独立Cargo/TMPDIR及npm cache目录；其实际存在、非符号链接，目录mode为0700。
实际Cargo crate缓存为357个，已有独立test binary，不沿用preparation中历史 `EMPTY_NOT_DOWNLOADED` 描述。
仅给本lane子进程传环境：构建使用明确PATH、继承的HOME及lane变量，并设置 `CARGO_NET_OFFLINE=true`；
没有更改agent的HOME/CODEX_HOME。原生客户端仍由现有driver重新构造独立HOME/CODEX_HOME和合成测试key环境。
每轮先按相同环境离线执行原Cargo `--locked --no-run` 命令，核对所选binary哈希；
现有入口的实际构建/运行回执再次核对同一binary和driver身份。没有新增依赖或安装。

两次均使用原入口与新绝对临时目录：

```text
/usr/bin/python3 scripts/acceptance/cpar62-cli.py --case codex-standard \
  --require-codex-success --record-codex-lifecycle --output <本lane临时根下新目录>
```

每轮沿用动态自有端口、精确端口Seatbelt和 `NO_PROXY=127.0.0.1`。
公网IPv4、IPv6、另一个实际监听的本地端口、真实HOME读取及profile写入5项负探针均返回EPERM；
后续5个HTTP200及独立receiver记录证明自有入口可达。没有真实Provider或真实凭据使用。
原EOF5秒、RPC20秒、exec65秒、harness160秒及build300秒、真实工具和成功断言均不变。

最终观察器使用 `clock_gettime_ns(CLOCK_MONOTONIC)`，在EOF后约1秒启动1秒sample，
与driver独立运行，不发送native信号，不参与driver的等待或延长清理。
真实CLI之前用自有无害进程验证共享时钟、同PID sample、原deadline及8秒阻塞观察器：
最终两种条件的清理分别在5.001184秒和5.001346秒开始，阻塞观察器当时仍存活。
5.5秒仅用于无害调度容差检查，未进入真实CLI成功条件。

初版控制器审查发现停止标记晚于归档、并发计数不互斥，以及旧binary预检查与实际构建身份之间的间隙。
保留初版代码及验证后，在首次原生run之前增加flock、持久ACTIVE失败停止、归档前STOP，
收紧构建环境并增加同命令离线预构建核对。实际两次构建身份均匹配；
这不是对任意并发外部文件改写的原子防护，也不是生命周期修复。
两版各做2个无害场景；最终版重新通过同PID、窗口、阻塞和17项driver回归。

## 实际结果与有效现场

[脱敏结果和完整身份](assets/cpar-62-codex-lifecycle-tail-20261030/results.json)包含精确时钟、
sample/回执/归档清单哈希、门禁结果、源码绑定和资源回收。

| run | native PID → resume PID | 原生终态 | 严格门 |
| --- | --- | --- | --- |
| `lifecycle-tail-98d4ba1f` | 77020 → 77046 | 三回合completed，exit[0,0]；EOF分别4.371361秒、4.188997秒 | PASS，6/6 |
| `lifecycle-tail-a20bca41` | 77148 → 77181 | 三回合completed；首PID自然exit0，EOF3.602022秒；续接PID EOF timeout | FAIL，2/6；缺observations.json |

第1次具有5个公开HTTP200、5个独立接收及5组Request/Attempt/Usage/ledger，
两个相关真实工具结果、`result.txt=42\n`、三回合与同thread跨PID续接通过原严格门；费用仍UNKNOWN。
第2次同样有5个HTTP200、5个独立接收、三回合completed与实际文件42，
但EOF失败使harness未写出 `observations.json`，没有完成该次独立记账/工具oracle读回。
不能将原始接收数或前次PASS补成第2次的记账成功；其严格门实际2/6、总结果FAIL。
两轮各另有1个401鉴权负探针，不计入5个模型请求或称为外部请求。

共4份native sample：**1份有效RED、3份非失败现场、0份无效RED采样**。
四份sample均满足同PID、有效窗口、header和call graph条件；其中3个PID最终自然退出，不能当作失败现场。
没有thread/start超时。第2次结果写入 `STOP.json: first valid RED` 后停止，未启动第3次。
交付核验在禁止任何Popen的条件下调用停止检查，确认封存批次拒绝继续，不启动CLI。

失败PID77181以 `closed_mono_ns=3805958861315000` 为t₀：

| 事件 | 距stdin关闭 | 关键判据 |
| --- | --- | --- |
| sample调用 | 1.006571秒 | 目标存活，header为codex PID77181 |
| sample返回 | 2.521273秒 | exit0、有调用栈，目标仍存活 |
| 原deadline | 5.000000秒 | 没有重设或扩大 |
| eof_timeout记录 | 5.009654秒 | 同PID明确失败 |
| 首次cleanup_enter | 5.011382秒 | 晚于完整sample |
| 首次signal_send_begin | 5.011767秒 | SIGTERM，属于失败清理 |

sample调用至返回共1.514702秒，包含工具开销，不等于精确的栈采集时长。
采样返回距deadline尚有2.478727秒，不能推断剩余时间同一栈持续不动。
后续强制清理不记作自然成功，所有4个native PID均已回收。

## 归属：已定位外部退出路径，未证明唯一根因

本次PID77181的raw sample在私有 `run-2-lifecycle-tail-a20bca41/pending-77181.sample`：

- 第158–183行，一个tokio worker的820次栈观察经过 `FileWatcherSubscriber::drop`，随后未符号化Codex帧进入
  `_dispatch_semaphore_wait_slow → semaphore_wait_trap`。这里明确是subscriber Drop，**不是**已解析的
  `WatchRegistration::drop` 或 `ThreadState::clear_listener`，不能拿历史PID的符号补写当前栈。
- 第529–541行，同PID `notify-rs fsevents loop` 的820次观察为
  `FSEventStreamStart → register_with_server → f2d_register_rpc → mach_msg2_trap`。
- 第24–44行，main线程在join等待、codex-main在condvar等待；第495–506行另有app-server-shutdown线程sleep。
  没有join目标或semaphore身份，不能串成完整跨线程因果链。

固定Codex revision `979011409de0a60b52f179721948e65531d26144` 的缓存提供以下源码关系，
每份相关文件已按Git blob与缓存tree核对，notify8.2.0 crate SHA与固定Cargo.lock一致：

1. `codex-rs/file-watcher/src/lib.rs:339-342`：subscriber Drop同步调用remove_subscriber。
   `:518-553`持state写锁逐路径减少注册；有效watch mode变化才进入reconfigure。
2. 同文件`:556-598`在state锁和inner mutex作用域中调用notify unwatch。
   独立的WatchRegistration Drop入口在`:362-367`，不能将两个入口混为当前已观测符号。
3. notify `src/fsevent.rs:316-321`执行stop、remove_path、run；仍有路径时可能重启stream。
   `:329-346`中的runloop等待和join没有本地timeout。
4. notify `:457-495`在线程内先执行FSEventStreamStart，再发送runloop握手；调用方同步等待recv。
   这解释了注册RPC迟返如何阻塞同步重建，但未把当前样本的未符号化父帧证明为该recv。

这些是缓存源码内部的一致性证明，不是独立重建的native source-to-binary证明。
保存源码仍缺stdio EOF dispatcher与ThreadState定义，Apple服务端实现/锁/队列也不可见。

**处理归属**：当前可审查的后续工作对象是外部Codex watcher/notify退出路径及下层FSEvents等待，
没有证据支持改CPA-Rust driver或共享runtime。不能进一步声称已经证明Codex逻辑死锁、系统服务bug或唯一根因。
另三个自然退出PID也有相同核心watcher/FSEvents等待形状，因此栈形状本身不能判定FAIL，必须绑定当前PID的timeout。
本轮没有不采样的配对对照，sample对时长的影响未量化；不能声称采样无扰动。

## 可审查的下一步及未执行项

本轮授权内不修改外部客户端、替换安装、关闭watcher或更改系统配置。
下一证据需求是：补齐固定revision的EOF调度/ThreadState源码及符号映射，
在另行授权的独立诊断构建中记录subscriber标识、path数量、每次stop/start及握手起止，
建立当前缺失的等待依赖；需要系统归因时再安排有权限的服务端观察或第二台macOS对照。
诊断构建必须与原版隔离，不能作为Codex0.161.0原版CLI资格。

若证据支持外部客户端修复，候选审查范围是 `file-watcher` 的整体shutdown/subscriber回收与notify重建，
检查能否避免退出时逐路径重新注册，并保留其他仍活跃subscriber的监听语义及正常运行能力。
这只是处理方案，未实现、未验证；不能用延长本仓EOF期限、预先杀进程或删改客户端请求替代。

因为没有因果修复成立，**未运行默认严格七场景**；也未追加Codex失败/取消场景。
最新完整七场景仍为[前轮最终候选FAIL](cpar-62-cpa-reference-driver-fix-20261028.md)，
本轮窄场景PASS不覆盖它。[旧观察器批次](cpar-62-eof-pending-diagnostic-20261029.md)及全部历史RED原样保留。
没有Pi或Claude会话；现有入口仅按原规则执行隔离的Codex/Pi/Node版本身份检查。
没有产品运行链改动，未重跑产品Full，未将普通回归称为ignored真实客户端验收。

## 验证、保全与交付

最终观察器的共享时钟/同PID真实sample/阻塞场景通过，17项driver专属回归通过。
本轮只新增日期报告、脱敏assets及ignored私有观察器/证据。Docs、秘密扫描、空白和证据核对结果见
[交付检查](assets/cpar-62-codex-lifecycle-tail-20261030/checks.json)。

两份原始run均在参与进程退出后复制，逐文件SHA256/mode/链接与源目录核对；
未打开原始SQLite或改写历史报告。全部4个native PID、4个无害目标、8个观察器已回收；
自有端口64472和64519已无listener，独立Cargo/TMPDIR缓存与私有证据保留供复核。
没有push、PR、工单更新、远端CI、真实Provider、发布或部署，也没有修改共同状态文档。
