# #62 FSEvents 与 thread/start 根因续查

日期：2026-10-28（Asia/Shanghai）。**结果 PARTIAL / NOT_FIXED。**
已区分出平台 FSEvents RPC 延迟与客户端串行重建 stream 的放大机制；Seatbelt 和 Codex 都不是
下层超时的必要条件。系统服务内部的具体等待原因、原 PID60275 的唯一阻塞点仍 UNKNOWN。
没有修改验收 driver、产品源码、全局客户端或系统配置，没有将任何单次完成写成修复。

后继[CPA对照与driver修复](cpar-62-cpa-reference-driver-fix-20261028.md)已处理端口隔离和loopback代理路由，
但最终候选再次发生EOF5秒RED；不改变本报告的FSEvents未修复及原thread/start根因UNKNOWN结论。

2026-10-29的[有界EOF取证](cpar-62-eof-pending-diagnostic-20261029.md)未复现超时，且发现并修正
观察器跨进程时钟错误；没有取得新的原生pending栈，仍不改变上述根因边界。

## 对象、方法与时间窗口

实际 root 为 `/Volumes/Asgard/Agentprojects/CPA-Rust/worktrees/cpar-62-codex-pi-recheck-20261028`，
branch 为 `feature/62-codex-pi-recheck-20261028`，开始 HEAD 为
`c6fcca22c3670933be8d7337a41b712156f40795`，dirty 为空。
679项源码/脚本/构建输入仍与 `7ef730558a13b7454634c6d898a6c907baf34444` 的 SHA256/mode 相同。
实际 native 仍为 Codex0.161.0，SHA256为
`12ac11d2c7eee27cfae34393986d7b7c9ed0dea537cb749831cdd7033893e6de`。
C 探针使用 Apple clang21.0.0、macOS SDK27.0；其代码、二进制、profile和执行顺序在执行前留存哈希。

共26次小型 C 探针、4次无 turn 的真实 native 探针。所有实验数据位于 preparation.json 指定的
lane TMPDIR 新目录，完成后复制到本树私有 `output/client-recheck/diagnostics/fsevents-factors/`。
C 探针没有网络或账号逻辑，只处理自己的空目录；弱规则/无 Seatbelt 对照只用于 C，从未用于真实客户端。
实际 Codex 继续使用独立 HOME/CODEX_HOME、合成测试 key 和完整文件隔离，网络进一步限定到自有端口。

判据不能互换：单注册 C 探针仍为5秒；新建的多路径序列用注册20秒、注销5秒，类比已有RPC/EOF阶段。
序列中的单次 Start若超过5秒，另列为单调用RED，不能因20秒序列完成而改称单次探针PASS。
真实 Codex 的20秒RPC、5秒自然退出和原有清理时限均未放宽。
[因素结果](assets/cpar-62-codex-pi-reverification-20261028/fsevents-factor-results.json)保留阶段结果、
单调用越限、原始日志清单哈希；本次不重跑默认七场景或产品Full，也不改变此前run.json的实际返回值。

## Seatbelt：不是下层延迟的必要条件

第一组采用相同二进制、相同空目录和反转顺序，6种条件各2次；Start耗时如下，单位秒：

| C子进程条件 | 第一次 | 第二次 |
|---|---:|---:|
| 原完整规则 | 0.132 | 0.504 |
| 无Seatbelt | 2.712 | 0.840 |
| 仅network规则 | 4.495 | 0.249 |
| 仅file-read拒绝规则 | 1.104 | 0.083 |
| 仅file-write限制 | 1.420 | 0.724 |
| Seatbelt allow-default | 1.868 | 3.984 |

12次均在这组5秒窗口内退出；无Seatbelt的PID12571样本直接命中
`FSEventStreamStart → register_with_server → f2d_register_rpc → mach_msg2_trap`。
因此系统调用本身的秒级延迟不要求存在Seatbelt。小样本不能证明各规则对性能毫无影响，
更不能用本组暂时无超时覆盖前轮RED。

## 客户端监听器：同步重启放大延迟，未验证修复

固定Codex revision `979011409de0a60b52f179721948e65531d26144` 的Cargo.lock锁定
notify8.2.0和fsevent-sys4.1.0；下载的notify crate SHA256与锁文件一致：
`4d3d07927151ff8575b7087f245456e549fea62edf0ec4e565a5ee50c8402bc3`。
其`src/fsevent.rs:307-323`显示每次watch/unwatch均stop、改变路径集合、run；
`:329-349`等待旧runloop停止，`:465-495`先等待FSEventStreamStart，再把runloop发送给阻塞的调用方。
Codex的[file-watcher注册/注销](https://github.com/openai/codex/blob/979011409de0a60b52f179721948e65531d26144/codex-rs/file-watcher/src/lib.rs#L430)
逐路径同步调用这些方法，并在期间持有自己的state/inner锁。

8次C序列对照保持最终3个空目录，比较逐项注册/注销与单批stream；先后顺序再反转。
它只模拟重启次数及原生API等待：flags采用notify的FileEvents|NoDefer、latency0；
没有复制notify的worker/channel、事件处理、runloop等待和purge调用，不冒充实际notify或Codex执行。

| 运行 | 注册阶段 | 注销阶段 | 必须保留的判定 |
|---|---|---|---|
| incremental/full，PID14698 | 超过20秒 | 未进入 | 阶段RED；其中一次Start已用6.928秒，单调用也越5秒 |
| batch/full，PID14769 | 7.048秒完成 | 2.069秒 | 仅在20秒阶段内完成；Start7.024秒仍是单调用5秒RED |
| batch/none，PID14782 | 3.399秒 | 0.374秒 | 阶段完成，无修复推论 |
| incremental/none，PID14787 | 1.756秒 | 超过5秒 | **无Seatbelt仍有注销阶段RED** |
| incremental/none，PID14793 | 2.172秒 | 0.056秒 | 与前一RED并存，不覆盖它 |
| batch/none，PID14796 | 0.087秒 | 0.0003秒 | 阶段完成，无修复推论 |
| batch/full，PID14797 | 0.441秒 | 0.0002秒 | 阶段完成，无修复推论 |
| incremental/full，PID14798 | 4.233秒 | 3.876秒 | 阶段完成，无修复推论 |

PID14698早期样本既有register RPC，也有`FSEventStreamStop → f2d_unregister_rpc`；
20秒前最后日志是第二次Start完成，其后的stop/invalidate/release组合没有返回到日志点。
没有临近20秒的样本，故不指定最终具体停顿函数。
PID14787的注销阶段样本明确处于重新注册剩余目录时的`f2d_register_rpc`。
这证明延迟及注销超时可以在无Codex、无Seatbelt时出现。

再用2次逐阶段打印的C探针区分Stop/Invalidate/Release，没有扩大阶段窗口。
无Seatbelt的PID15345注销总计4.354秒，其中两次Stop分别约1.050和1.331秒，
两次Start约1.596和0.374秒；Invalidate/Release均为亚毫秒。
因此不能把全部等待笼统归为Start，停止旧stream的服务RPC也能贡献可观测时间。
这些观察支持“串行重启累计延迟”机制，但未证明批处理可修复真实客户端，也没有改写客户端能力。

## 系统服务：可关联add-client，内部等待仍不可见

非提权`sample fseventsd`因权限不足exit255；没有sudo、重启、重配置或干预系统服务。
只读统一日志返回165条，事件窗口为15:44:06–16:03:09 +0800：
114条`Resolve user group list`活动、51条`fsevent_add_client: no bundle id available for pid …` Error。
其中31条可绑定到本次restart/细分阶段探针PID；首组15:34的12次规则对照不在此日志窗口内。
该窗口也不覆盖原PID60275。

这些日志没有RPC成对起止、排队长度、锁拥有者或资源等待时长，不能从Error等级、用户组活动、
CPU占用或其他客户端活动推断服务内部根因。同一bundle ID Error既出现在7.048秒注册，
也出现在0.087秒注册的探针上。

最后4次对照只将**字节完全相同**的C二进制放入新临时app bundle，加Info.plist；
未重签名、未注册LaunchServices，也未改客户端。bare→bundle→bundle→bare顺序中，
裸程序各出现1条bundle ID Error，bundle内程序均未出现；Start分别约0.168、0.958、0.863、0.155秒。
可确认包装影响该日志，不能据此说错误就是延迟原因，更不能称为修复。

## 原thread/start：重新划定证据边界

原RED PID60275的97条日志可确认：服务端收到thread/start后约57ms，shell snapshot生成成功；
约20.009秒时driver开始超时清理。没有对应的pending阶段sample。
本次将这些时间与固定源码核对，见[启动证据](assets/cpar-62-codex-pi-reverification-20261028/fsevents-startup-evidence.json)。

- [shell snapshot独立spawn](https://github.com/openai/codex/blob/979011409de0a60b52f179721948e65531d26144/codex-rs/core/src/environment_selection.rs#L373)
  并继承span。因此它的成功日志不是主session初始化的完成屏障。
- [持久化/state/auth futures的join](https://github.com/openai/codex/blob/979011409de0a60b52f179721948e65531d26144/codex-rs/core/src/session/session.rs#L1204)
  在后续environment snapshot之前；持久化句柄就绪不等于DB线程行或rollout已经物化。
- [插件/技能warmup](https://github.com/openai/codex/blob/979011409de0a60b52f179721948e65531d26144/codex-rs/core/src/session/session.rs#L1478)
  也在初始化等待路径。原来的插件后台日志不能直接证明它阻塞了该请求。
- [app-server listener注册](https://github.com/openai/codex/blob/979011409de0a60b52f179721948e65531d26144/codex-rs/app-server/src/request_processors/thread_lifecycle.rs#L232)
  等待skills watcher，且调用顺序在RPC响应之前；可解释新样本的注册等待，但不能代替旧PID现场。
- [源码明确说明fresh thread可在首个turn前没有rollout](https://github.com/openai/codex/blob/979011409de0a60b52f179721948e65531d26144/codex-rs/app-server/src/request_processors/thread_processor.rs#L1718)。
  原目录没有sessions/、state表没有thread行，不能单独定位为持久化卡死。

4次新的真实Codex无turn对照按ephemeral=false/true/true/false执行：

| PID | ephemeral | thread/start耗时 | EOF至自然exit0 |
|---:|---|---:|---:|
| 14997 | false | 1.897秒 | 1.560秒 |
| 15045 | true | 7.100秒 | 3.268秒 |
| 15083 | true | 3.705秒 | 0.820秒 |
| 15121 | false | 1.546秒 | 0.711秒 |

它们均没有Provider请求，也没有重现20秒原生启动超时。ephemeral模式仍有秒级等待，
所以持久化模式不是长等待的必要条件；本组不证明永久修复，也不能排除原PID的其他初始化等待。

## 新发现的隔离边界

旧规则允许`localhost:*`；原RED日志确有到ChatGPT featured-plugin元数据端点的HTTP401记录。
只读`scutil --proxy`确认本机HTTP/HTTPS/SOCKS代理均启用并指向127.0.0.1:7897。
没有连接该代理、读取代理凭据/PAC URL或改变其配置。结合规则可确认：旧直接IPv4/IPv6拒绝探针
**不足以证明间接外发也被阻断**。代理路径与该401相容，但没有历史连接抓包可证明确切路由；
插件元数据401本身不等同为真实推理Provider请求。

本次4个真实Codex profile仅允许本次自有监听端口；每次额外验证另一个本地端口EPERM、自有端口可达，
同时保留外网、真实HOME读取及外部写入拒绝。实际base_url接收数全为0。
此收紧只应用于诊断子进程；没有把需要多个动态端口的正式共享harness擅自改掉。
此前七场景PASS保留其实际功能与记账结果，不能继续用它作为“完整间接外发隔离已证明”的依据。
[来源与边界](assets/cpar-62-codex-pi-reverification-20261028/fsevents-source-and-boundaries.json)保留此差异。

## 证据保全与交付

所有旧RED、26次C观察、4次native观察、编译/源码身份、profile、线程sample及有限系统日志均保留在私有output。
归档核验发现原RED副本4个SQLite SHM缓存与原manifest不同；DB、WAL及其他文件均匹配。
原/tmp仍有4个匹配原哈希的SHM，已另存`preserved-original-shm/`，没有覆盖现有副本。
后续SQLite检查均先复制DB/WAL/SHM到新的工作目录，原始证据不再直接打开。
原始系统日志可能含无关路径，未提交；提交摘要只含本次PID关联、固定格式、计数和哈希。

本次仅更新独立报告、原报告的范围注记及专属JSON；适用检查和审查见
[检查记录](assets/cpar-62-codex-pi-reverification-20261028/fsevents-quality-review.json)。
没有产品/验收源码改动，不因文案或诊断记录重跑Full；未push、改GitHub、真实Provider请求、真实凭据使用或发布。
#61前置、#62整票OPEN/PARTIAL/BLOCKED、费用NOT_ADMITTED全部保留。

剩余两个缺口有明确边界：原PID60275没有当时的pending栈，不能由后来的进程倒推唯一根因；
当前系统日志没有服务内部的队列/锁证据，而直接服务采样无权限。
本次没有支持“driver已修复”或“系统服务已恢复可靠性”的证据。
