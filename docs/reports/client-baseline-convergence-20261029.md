# 客户端复验共同基线收敛与状态核对

日期：2026-10-29（Asia/Shanghai）。结果：**本地集成完成；客户端资格仍分项记录。**
本轮完成共同基线收敛、状态整理和 #65 恢复差额核对，没有执行实际客户端、恢复进程矩阵、Full、真实 Provider 或发布。
#62 的 Codex EOF 尾项继续 PARTIAL / NOT_FIXED，#64 D2 的既有受控 PASS 保留原受测身份。

## 共同来源与本轮改动

| 对象 | 身份 |
|---|---|
| 本地共同分支 | `feature/parallel-70-71-integration` |
| 合并前共同 HEAD | `8b1b6d3397ec718f9c1066f4f4e76f1e2b186640` |
| #62 来源 HEAD | `bf1e368ba8e62626ef737af333b92f505e1649f1` |
| #64 来源 HEAD | `dee9b37a2daa87db28661d4473d47282c73c3368` |
| 合并提交 | `b93d161084ecb242a0523a306353480cc5105c3d` |
| 合并 tree | `64203723a6583a61f26856966d3c3d44c8a171bf` |
| Cargo.lock SHA256 | `3b0c82a72bea2fba0b9de42ff4fa6083d08b42fb2a7ba1a33d007807079de445` |

复用原共同工作树；三父合并保留共同起点和两条来源父链。两路分别27、16个变更路径，交集为空；合并后43个路径逐一与所属来源相同，未手工重写原代码或证据。
非文档增量共6文件：Codex/Pi driver及其测试、Claude driver、M4 recovery driver及其测试、一个 D2 Rust oracle。
Rust oracle 仅由 `runtime.rs` 的 `#[cfg(test)] mod batch_c` 引入；生产模块、依赖和迁移没有本轮增量。

[来源比较](assets/client-baseline-convergence-20261029/source-comparison.json)确认：合并候选的467个Rust/Cargo/toolchain配置输入与 #64 受测实现 `6af461929f28849adf3c83c96847f8d6a17d7e79` 相同。
相对 wave3 受测 `e06ac169`，apps/crates/manifest/lock/toolchain/config 中仅上述测试 oracle 不同；共享 #65/wave3 recovery driver 和设备 shim 未变化。
这提供了复用既有结果时的源码依据，不将旧 binary、客户端运行或恢复回执改绑为本次合并执行。

## 当前客户端结果

| 切片 | 已有结果与限制 |
|---|---|
| Codex 0.161.0 | [10月29日诊断](cpar-62-eof-pending-diagnostic-20261029.md)：三次 `codex-standard` 均完成真实两工具、后续问答、跨PID resume和自然退出；但未复现此前EOF超时。受测观察器存在时钟问题，未取得有效pending栈。观察器已修正并经无害进程验证，最终driver未再跑真实CLI；整体仍 PARTIAL / NOT_FIXED。 |
| Codex/Pi 完整七场景 | [10月28日最终记录](cpar-62-cpa-reference-driver-fix-20261028.md)：最后一次完整运行FAIL，Codex standard首PID自然退出超时，后续Codex failure/cancel未运行；中间PASS和后来的窄场景PASS不能覆盖这个RED。 |
| Pi 0.84.3 | 原版Pi正常工具/问答、失败和取消切片已有PASS；only-my-pi未执行。保留相应driver、Node、原版CLI和运行身份，不等于合并后重新验证。 |
| Claude Code 2.1.302 D2 | [当前D2复验](cpar-64-claude-d2-reverification-20261028.md)：正常5次Request/Attempt/独立接收/Usage/ledger，失败1次，取消1次且Usage/ledger为0；真实Read/Bash、后续问答、同PID取消、summary/M4授权读回均通过。当前合法effort不再先拒绝400。实际未调用count_tokens及context_management，分别保留 NOT_CALLED。 |

#64受测源码是 `6af46192`；后继至 `dee9b37a` 只新增报告/证据。其M4恢复524项属于单独实际进程切片。
#62最终driver SHA256为 `2c633194130b4dfcee2f887b9caf8c390db245d77da3ca798aabbda301e98059`；三次窄场景使用 `95c795265712f1b2dcd8ef28c7c2c398d5082e151d5622af6eb425d9d7e40f47`，不得混用身份。
两条来源工作树和私有运行材料保留；尤其 #62 的私有 capture.py 不属于Git合并内容。

## 本轮实际验证

[检查回执](assets/client-baseline-convergence-20261029/checks.json)及同目录日志记录共同树的执行：

- Codex/Pi driver回归17/17；只使用合成材料和无害子进程。
- Claude driver/recovery回归6/6；不启动实际Claude。
- D2 oracle Rust格式检查通过；合并暂存差异空白检查通过。
- 状态文档与证据整理后执行 `scripts/check.sh docs`，7/7通过；[文档检查记录](assets/client-baseline-convergence-20261029/docs-check-report.md)与原日志保持。

本轮没有产品运行链、schema、依赖或构建规则修改，故不重复Full或实际恢复矩阵。
普通Rust测试不会自动执行ignored D2 oracle；本轮不宣称新编译、执行oracle或新三客户端联合资格。
历史Full44/44继续属于 `e06ac169`，#66最终候选的适用门禁另行完成。

## #65 与后续顺序

[六项原AC恢复差额](cpar-65-recovery-delta-20261029.md)保留每份证据的schema、二进制和状态范围。
现有schema42已经有失败NativeUsage、MessagesSummary、M4同库恢复；C4/M4双版本恢复另有524项证据。
主要业务缺口仍是 #61 尚未准入的成功Responses额外元数据，不把“已有局部验证”写成“从未实现”，也不把不同矩阵相加为新验收。

下一步分别处理：#62有界有效现场与归属定位；#61有新一手依据时补成功字段资格；按实际增量补 #65；最终收敛 #66 同源制品。
三namespace加C4/M4双版本的全部同库组合在本次核对的矩阵中未形成单次完整记录，但它不是本轮新增的关闭条件；只有实际改动或所需交付范围要求时补这一个差额。

## 本地与远端状态

2026-10-29用gh重新读取 #58、#61–#67 正文/评论/元数据及blocked-by：均OPEN，#62→#61、#63→#61、#64/#65→#63、#66→#62/#64/#65、#67→#66保持。
#62/#64远端正文仍是10月25日状态，本轮只准备本地更新稿；没有push、PR、工单写入/关闭或依赖修改。
共同分支本轮提交仅在本地，develop/main未推进。已接受的Claude D2四变量和原始M1/M2/M5后续义务保持。
固定Build、成功费用字段、真实Provider、CI、release/OCI与部署各自保留原有边界，首版仍未READY。

独立只读核验发现一处历史关闭动作误写为“本轮”，已明确为10月25日；其余指定的资格、来源及提示词边界无新增问题。该核验不代替动态验收。
本地完整保全快照、GitHub快照、状态稿和独立 #62 提示词位于容器 `maintenance/2026-10-29-client-baseline-convergence/`。
