# #65 恢复证据差额核对

日期：2026-10-29（Asia/Shanghai）。**核对完成；#65仍OPEN / PARTIAL，前置#63保持。**
本报告逐项核对原六项AC，不新建恢复标准，不执行新恢复矩阵，不修改既有勾选或历史证据。
当前共同合并提交为 `b93d161084ecb242a0523a306353480cc5105c3d`，详见[共同来源](client-baseline-convergence-20261029.md)。

## 证据集合及复用范围

| 集合 | 原受测身份 | 已覆盖范围 |
|---|---|---|
| A：[旧#65真实进程](cpar-65-process-recovery-20261020.md)，823项、13个serve PID | 验证源码 `7dfe34ab3ff177dd7cb3fb211a80be169bffd811`；产品 `5f3c2b4035dca3aa20a74bb086afab1295b19c7d` 加16份overlay；gateway/reader SHA256 `8ec06f330f099f4111c74e15c149cda9155c03d640985ed930ac55e37d7a076f` | schema35→36；失败NativeUsage、MessagesSummary、旧UNKNOWN、真实重启/轮换/缺错key/交换密文/过期/receipt/replay及备份后新进程采用。仅作为原范围证据，不冒称当前schema42重跑。 |
| B：[wave3共同恢复](wave3-integration-20261025.md)，225项、10个进程 | `e06ac169fb8217b00530d9f4e70cfefdd594a513`；stock gateway/reader SHA256 `5a41b79488c39e23c84eb163c43d8084eef9c6db5546897090fe444466b3a3af` | schema39→42；非空规则/header/亲和/价格/大历史；三类诊断证据同库恢复并由新进程采用，逐类授权读回。不是A的全套轮换/swap矩阵。 |
| C：[当前M4恢复](cpar-64-claude-d2-reverification-20261028.md)，524项、8个serve PID、107次reader | `6af461929f28849adf3c83c96847f8d6a17d7e79`；gateway/reader SHA256 `30e3063791f41a4356024419bb66621593d4fb0dc2f7b88fa4335288cc9a82b5` | schema37→42；C4 v1/M4 v2同库，原始JSON/来源/精确Attempt，轮换/缺错key/过期/replay与恢复后新进程。不能据此声称完整NativeUsage/summary专属恢复矩阵也被执行。 |

**823、225、524不相加为共同验收计数。** 它们属于不同源码、schema、状态和断言集合。
本次合并没有改动生产恢复链、迁移或共享 #65/wave3 driver；467个Rust/Cargo/toolchain输入与C受测实现一致。
[来源比较](assets/client-baseline-convergence-20261029/source-comparison.json)只支持按范围引用既有证据，不改变其原二进制和运行身份。

## 六项原AC逐项映射

“已覆盖”均指下表列出的受控范围，并非本次重跑或工单关闭。原AC文字由当日GitHub快照保留，票面六项仍未勾选。

| 原序及验收要求 | 已有覆盖 | 剩余差额与判断 |
|---|---|---|
| 1：新Responses元数据、Messages摘要、旧未知、非空状态下的真实重启及升级恢复 | A有失败NativeUsage/summary/UNKNOWN；B将三namespace纳入schema42恢复；C增加C4/M4双版本和当前迁移 | **PARTIAL/BLOCKED**：成功Responses额外元数据仍由#61限定为NOT_ADMITTED。失败NativeUsage不能改名为成功元数据。 |
| 2：授权及公开入口、exact owner/Request/Attempt、精度完整性、真实进程 | A完整独立原文oracle；B恢复后usage/summary/metadata保留及外属UNKNOWN；C正确Attempt读回、错误Attempt/外属拒绝，实际新PID | **已覆盖各受控范围**；当前没有独立新增的业务缺口。获准的新证据类型仍需对应读回验收。 |
| 3：轮换后读旧写新，缺key/交换/过期/异主不可越界 | A的两类诊断证据具完整key1→key2及负例；C覆盖M4的轮换、缺错key、过期和不可复活 | **已覆盖各受控范围**；B没有重跑A整套轮换/swap。不能宣称这些负例已在同一schema42集合全部重跑。 |
| 4：账号、停用、模型权限、自定义连接/路由、Usage/账本/旧历史保留，unknown不补造 | A完整业务行语义比较；B旧列升级投影、schema42全表恢复、新规则/header/亲和/价格；C原列/行/密文保持，仅接纳迁移定义的两项新增默认值 | **已覆盖各受控范围**；无已核实独立新增缺口。不将合成容量lineage称为真实客户端历史。 |
| 5：明确schema/reader、一致恢复，非binary-only回退，保留新历史及失败材料 | A真实35→36与旧reader拒新schema；B 39→42与结构身份拒绝；C真实37→42、旧reader边界、恢复后新进程，不替换活动库 | **已覆盖明确列举的版本路线**；不外推任意版本组合。schema34仍只是旧契约/存储夹具。 |
| 6：隔离合成状态，不操作生产库或真实Provider，source/binary/reader/范围说明 | A/B/C均有固定身份、私有合成状态、独立接收与实际进程记录 | **已覆盖各受控范围**；真实Provider、发布或部署不是本次额外增加的关闭条件。 |

旧票评论对AC1的PARTIAL及AC2–6的受限PASS与此映射一致；当前新增的是B/C已存在的证据覆盖，不是新运行结果。

## 混合同库证据的准确边界

[B的原进程矩阵](wave3-integration-20261025-evidence/process.json)：

- `public_calls` 包含 ordinary 200、usage 502、summary 200。usage来自未准入字段的失败诊断。
- `snapshots.restored-serving`：`native_usage_evidence`为1行、`messages_summary_evidence`为2行、`request_metadata_evidence`为1行。
- `reads` 包含恢复后上述三类retained及foreign UNKNOWN；不仅检查表非空。
- `captures` 的metadata版本为v2，`restoration.replacement=false`，由新的serving进程采用。

[C的M4矩阵](assets/cpar-64-claude-d2-reverification-20261028/m4-results.json)中，`captures`有3项v1和5项v2，
`restored_by_new_process=true`、`restore_replacement=false`。其524条checks与driver的 `verify_reads` 面向metadata，不能由此推出NativeUsage/summary专属读回已完成。

因此，**schema42三namespace同库恢复已经验证**；“三namespace加C4/M4双版本全部在同一次恢复中逐类读回”在本次核对的A/B/C中没有完整单次记录。
后者只是一项限定的组合证据差额，不自动成为新增强制关闭条件，也不等于全仓不存在其他证据。

## 最小后续工作

1. **本轮已完成：** 将A/B/C与六项AC、当前合并来源对应；保留历史RED和未知值，不修改生产恢复代码。
2. **依赖#61：** 新一手依据和成功字段准入成立后，对实际新增证据执行真实重启/轮换/恢复后新进程授权读回；沿用现有reader与独立完整原文oracle。
3. **仅在实际增量要求时：** 若更改了多namespace共享恢复链，或明确需要单次全组合证明，再补失败NativeUsage、summary、C4 v1、M4 v2、旧UNKNOWN同库的最小实际恢复场景。无需重跑全部823/225/524来代替差额判断。
4. **最终候选：** #66固定源码、binary、reader和制品时，记录直接执行与严格同源复用的范围；现有报告不能自动授予新制品资格。

#65原生前置#63、#63前置#61继续保留。本次不关闭工单、不解除依赖、不启动真实Provider或#67。
