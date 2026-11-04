# CommandCode 接入与实际客户端测试

日期：2026-11-03，Asia/Shanghai。

**CommandCode 已接入现有独立 ARM64 staging，三个限定客户端配置均通过实际工具、续轮、错误 Key 和活进程取消测试。**
使用用户刚提供给 Only-my-Pi 的新测试 Key，通过现有 account-import 加密存储；没有使用旧 dsh Key。
Claude 的可用配置须显式选择 `(none)`；默认带 thinking 的历史桥接仍有失败，不能把两种配置合并为全范围通过。
本次不是 Grok Build 验收，也没有生产切流或 GitHub 写入。

## 当前连接

| 项目 | 已采用的值 |
|---|---|
| 上游 Base URL | `https://api.commandcode.ai/provider/v1` |
| 上游协议 / 实际模型 | `openai/responses` / `deepseek/deepseek-v4.1-flash` |
| CPAR 活跃配置 | `commandcode-20261103`；原活跃版本保留，可回滚 |
| Endpoint / Account | `commandcode-responses` / `commandcode-account` |
| CPAR 数据面 | 目标主机 `127.0.0.1:19180`；现有 SSH master 已增加本机同端口转发 |
| 管理面 / 控制台 | 目标主机 `127.0.0.1:19181` / `127.0.0.1:8790`；原控制台转发保留 |
| 调度范围 | 独立权限组、每客户端独立 Client Key，仅授权新 Route；`max_attempts=1`、并发1 |
| 自动后台请求 | Provider 后台任务仍关闭；模型发现未启用 |

客户端应使用 CPAR Client Key。上游测试 Key 只由 CPAR 保存，不能拿它代替 CPAR 客户端凭据。
本机可用的三枚客户端凭据保存在工作区外的私有文件：
`/Volumes/Asgard/Agentprojects/CPA-Rust/maintenance/2026-11-03-commandcode-clients/client-credentials/client-keys.json`，
目录0700、文件0600。目标主机另有 root 私有的
`/var/lib/cpa-rust-gateway-staging/operator/commandcode-client-keys.json`。
文档、工单、日志和仓库附件均不包含 Key 值。

## 受测源码与制品

| 绑定 | 身份 |
|---|---|
| 工作树 | `worktrees/cpar-parallel-70-71-integration-20261025`，`feature/parallel-70-71-integration` |
| 源码基点 | `9c660d54ad08fa191acd1188cf19f530f44f292c` **加本轮 overlay**；不能描述为纯9c源码 |
| 冻结完整输入清单 SHA256 | `333120df4bc879174854830b464d5ba90eaf397f02d7c568706ad78e3b3430a7` |
| 构建输入清单 | 756个输入、10个overlay文件；SHA256 `da6bac9865b4653b3c27bf4e98ab21c3ab6d5c5fff77c77fcccf4e1f00fc7f3d` |
| Cargo.lock SHA256 | `6d34f9454586e3e9d27f48cdcc9a44f82c548114248f8b0a5544e2dd473d64ae`；本轮未改依赖 |
| 构建环境 | Rust1.97.1，native `aarch64-unknown-linux-gnu`；原固定 builder，network=none，2 CPU / 6 GiB |
| Linux binary SHA256 | `2f19e24fa2b3603fa82bec30c173256a72de12281a6cb1013b4e59c33071f5c9` |
| SBOM SHA256 | `3e721d82fa4699e3ad1c9e82eb9bf4d9566c5a728fa1b2791ab12e94bbb70436` |
| 实际 staging 进程 | PID1126820，active，NRestarts0；运行文件哈希与该binary一致；schema42 |

[构建清单与制品哈希](assets/commandcode-clients-20261103/artifact-manifest.json)、
[逐文件构建输入](assets/commandcode-clients-20261103/build-input-manifest.json)、
[overlay](assets/commandcode-clients-20261103/overlay.json)和
[安装回执](assets/commandcode-clients-20261103/upgrade-result.json)共同定位受测输入。
子集 binding 中继承的 Git/permission 计数按完整冻结源理解；构建实际文件以逐文件清单和overlay为准。
后续报告/状态文案不新增执行资格；构建输入须保持逐文件一致。

## 修复内容与边界

固定行为参考仍为 CPA v8.0.40 的 `d946c4fba6fc9a5cfbca1f3d85184d62ad2fb683`，
核对现有 `openai_compat_executor.go` 及对应 Responses 请求/响应转换入口。
本轮未复制新的 Go 代码，也没有把普通 endpoint 伪装为 Grok。

1. CommandCode 的一类 output_text SSE 使用 `summary_index`。CPAR 在文本 delta/done 和文本 part
   added/done 上接纳这个明确别名；双索引、错误身份、内容确认冲突与非法终态仍拒绝。
   真实 wire 脱敏 fixture 先复现 frame16 失败，再验证 JSON 与1/7/31字节分片结果相同。
2. 普通 Responses 的 Canonical 路由可复用已有 C4/M4 加密本地记录。只有持久确认后才发起 Attempt；
   私有 metadata 不外发。M3 keep-all、原生 Anthropic、Passthrough 和不兼容混合候选保持独立限制。
3. 普通 HTTP Responses 接纳已验证的消息 ID、有界无ID reasoning summary及 result ID。
   保留原生存在性和历史顺序；opaque encrypted reasoning 仍拒绝，namespace/search及Build生产资格没有被放开。
   Generic canonical builder 也拒绝未被本地消费的 `client_metadata`。

决定及限定后继关系见[ADR-0137](../adr/ADR-0137-ordinary-responses-client-compatibility.md)。
公开 HTTP 回归同时检查原样历史、加密记录读回、foreign-owner拒绝以及缺少确认/错误模式的零发送。
独立只读静态检查未发现本轮私有字段泄露或Build误授；其范围是初始增量及直接调用点，
之后的M3收紧与历史负例更新由主会话检查并通过最终Full，不宣称全仓安全审计。

## 实际客户端结果

| 客户端及配置 | 工具与后续问答 | 实际请求 / Usage | 取消 | 无效 Key |
|---|---|---:|---|---|
| 原版 Pi0.84.3，Node26.8.2，Responses | 三个提示完成；read/bash真实执行；`41 → 42\n` | 6次成功 / 6条 | 原生abort、stopReason=aborted、同PID存活、durable cancelled、租约0 | HTTP401；Request/Attempt/Usage均0 |
| Codex0.161.0，基础工具配置 | 三个turn completed；真实命令和续轮；新PID磁盘恢复；两个进程退出0；文件42 | 6次成功 / 6条 | turn/interrupt确认、turn interrupted、同PID存活、durable cancelled、租约0 | HTTP401；Request/Attempt/Usage均0 |
| Claude Code2.1.302，D2 + `(none)` | Read/Bash/Read及后续问答完成；三次result的is_error=false；退出0；文件42 | 6次成功 / 6条 | native control_response成功、aborted_streaming、同PID存活、durable cancelled、租约0 | HTTP401且is_error=true；Request/Attempt/Usage均0 |

[Pi详细证据](assets/commandcode-clients-20261103/pi.json)、
[Codex详细证据](assets/commandcode-clients-20261103/codex.json)、
[Claude详细证据](assets/commandcode-clients-20261103/claude.json)包含后端Request/Attempt/Usage、
实际PID、原生取消确认和清理前的存活记录；完整原始客户端输出留在私有维护目录，并记录哈希。
[安装身份](assets/commandcode-clients-20261103/client-identities.json)和
[驱动来源及适配](assets/commandcode-clients-20261103/driver-provenance.json)记录实际程序与配置。

Pi 的143是测试结束后的清理信号，不是取消证据。Claude主动中断返回exit1与aborted_streaming是预期终止，
不套用正常场景的exit0要求。取消时未取得完整Usage，保持未知，不填零账单。
本轮错误场景是本地认证401，不宣称已在真实上游注入429/5xx或完成所有断网重试测试。

## 可复用配置与已知限制

| 客户端 | CPAR Base URL | 模型与控制 |
|---|---|---|
| Pi | `http://127.0.0.1:19180/v1` | `api=openai-responses`，`deepseek/deepseek-v4.1-flash` |
| Codex | `http://127.0.0.1:19180/v1` | `wire_api=responses`；同一模型；`web_search="disabled"`、`features.multi_agent=false`；本轮重试为0 |
| Claude | `http://127.0.0.1:19180` | `deepseek/deepseek-v4.1-flash(none)`；D2四变量见下 |

Claude本轮同时设置：`DISABLE_PROMPT_CACHING=1`、`CLAUDE_CODE_DISABLE_THINKING=1`、
`CLAUDE_CODE_MAX_RETRIES=0`、`CLAUDE_CODE_DISABLE_NONSTREAMING_FALLBACK=1`。
模型及三个默认模型选择均使用同一 `(none)` 名称。
这是既有#69模型控制，显式要求上游不生成thinking；实测六次reasoning_tokens均为0，
客户端输出也没有thinking block。没有在网关删除已返回的thinking或改写工具历史。

**原默认Claude D2配置仍失败。** 不带 `(none)` 时，首个Read工具及答复成功，上游随后返回无签名thinking；
Claude将它带到下一轮，现有Messages→Responses不能无损表示该历史，出现本地400、零新增Attempt。
首轮失败与本轮限制保留，不能称为原始Claude全范围兼容。后续若需要带thinking的Claude，
应单独完成这段历史转换及其归属/签名边界；本次可用的D2配置不以该扩展为前置。
Codex通过的是本轮基础工具与隔离目录，不能据此宣布历史Build配置的watcher/EOF问题已修复。

## 验证、失败记录与运行收尾

- 最终[Full回执](assets/commandcode-clients-20261103/full-report.md)：**44/44 PASS**，
  Rust **1759 passed / 0 failed / 23 ignored**，包含Clippy、依赖政策及RustSec审计。
  最初codec RED、共同Rust负例旧范围失败及默认Claude D2失败均保留；没有靠增大超时、去掉历史或删除失败记录通过。
- ARM64构建前后756项输入校验通过，保留SBOM和原d07二进制。构建目录owner检查失败后只修新目录归属；
  安装预检先纠正schema读取方式。首次切换因新release目录0700触发203/EXEC，已回滚；
  之后只修该目录0755，并增加服务账号test-x检查。未改全局Git信任或服务沙箱。
- 首次Pi取消已记录durable cancelled与零租约，但观察脚本误要求非空error_code，未完成存活屏障。
  RequestFinished.error_code本可为空；修正这个检查后另起新case，三个客户端均完成完整屏障。
- 总计30次上游HTTP尝试：27次经CPAR，3次直接诊断（其中一次urllib路径Cloudflare403）。
  初始24是内部预算估计，按实际每客户端6次请求修订为32后收尾；没有用户给定的金额上限被替换。
  不据请求数推断所有尝试均执行或计费。[汇总](assets/commandcode-clients-20261103/summary.json)保留范围。
- 备份保留已配置CommandCode的非空SQLite及全部对应外部凭据，目录仅root可读。控制库quick_check=ok，schema42；
  当前C4有7条、M4有11条加密记录，均有ciphertext。
- 生产仍为PID499070、NRestarts0，binary SHA `0b516c31…fbc54b`，启动身份未变；console active。
  参见[最终主机检查](assets/commandcode-clients-20261103/host-closeout.json)。只修改staging网关，没有生产切流。
- 检查本轮源码、公开附件和维护日志，未发现实际Key；上游Key临时副本及测试客户端重复凭据已清除。
  只保留上述私有Client Key文件供用户连接。没有修改Only-my-Pi配置或安装中的三个客户端。

staging与现有SSH转发可继续用于这些已验证配置。正式公网启用仍应按实际部署目标执行已有的备份、恢复和切流流程；
Grok Build首版及#61–#67资格维持原状态，不借用CommandCode结果关闭。
