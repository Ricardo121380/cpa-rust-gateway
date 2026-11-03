# Grok Build 首版最小目标与准入差额

核对日期：2026-11-02（Asia/Shanghai）。本页把 #58/#61/#63 的既有首版目标与当前实现分开，
**没有新增字段准入，也不表示首版正式支持已经完成**。固定目标保持
`https://cli-chat-proxy.grok.com/v1/responses`、production profile `1.0.50`、schema42。
当前实现及本轮证据见 [#61/#63 核对记录](../reports/cpar-61-63-production-20261102.md)。

## 必需交互与实际输入

三个客户端均须覆盖回答、串行的两次关联工具循环、工具结果后的回答、后续问答、失败与取消。
公共 Responses/Messages 的 JSON 与 SSE 分别验证；实际客户端的 SSE 结果不代替 JSON 资格。
字面模型关系、工具完整参数/结果、已知 Usage、唯一终态和成功前持久化确认继续为必要条件。

| 客户端与既有版本 | 已保存的必需请求形状 | 首版不能省略的内容 | 未自动增加的实际调用义务 |
|---|---|---|---|
| Codex 0.161.0 / Responses | `reasoning.summary=auto`、`include=[reasoning.encrypted_content]`、`parallel_tool_calls=true`、`tool_choice=auto`、`client_metadata`；function、namespace、`web_search`（`external_web_access=false`）声明；非 assistant message IDs；续轮中的 reasoning/tool-result 身份 | 正常请求本来携带的声明、控制与历史身份不能为通过而删改；C4 仅按现有契约在本地加密消费，不取得路由/owner 权限 | namespace 子工具执行、hosted search 执行、同一响应真正并行工具批次；声明存在不证明这些调用已验收 |
| 原版 Pi 0.84.3 / Responses | `reasoning={effort:medium,summary:auto}`、同上 `include`；read/bash/edit/write function 声明；显式可见工具历史 | reasoning 意图、函数声明、ID/名称/完整参数/结果及历史顺序 | only-my-pi、网关 stored/compact/WS、真正并行工具 |
| Claude Code 2.1.302 D2 / Messages | 完整四变量；`output_config.effort=high`、`metadata.user_id`、标准 text/tool_use/tool_result 历史；实际 D2 未调用 count_tokens/context_management | 合法 effort 按 ADR-0126/0130 转换；M4 完整加密留存；只回放收到的可见历史 | 原始 Claude M1/M2/M5 全功能；未实际调用的计数和 M3 不改称实际客户端通过 |

来源是当前树中保存的[实际 Codex/Pi 字段观察](../reports/assets/cpar-62-codex-pi-reverification-20261028/lifecycle-field-observations.json)
和[当前 D2 请求/读回结论](../reports/cpar-64-claude-d2-reverification-20261028.md)，不是从客户端名字猜测字段。
Codex 的必需字段存在尚未取得生产资格的分支；把测试资格全部打开只证明受控实现，不能完成正式接入。
#62 的 driver、观察器、退出预算与 EOF 诊断继续由原会话负责，本页不更新其进度。

Claude D2 四项同时生效，不能恢复历史 effort 预拒绝来制造协商请求：

```text
DISABLE_PROMPT_CACHING=1
CLAUDE_CODE_DISABLE_THINKING=1
CLAUDE_CODE_MAX_RETRIES=0
CLAUDE_CODE_DISABLE_NONSTREAMING_FALLBACK=1
```

## 响应字段与存储边界

| 信息 | 当前责任与边界 | 正式支持的剩余条件 |
|---|---|---|
| `id/model/status`、item/part 身份、顺序、回答、工具、错误/终态 | decoder/生命周期与 projector 消费的语义；不是可分离元数据 | 保持现有校验；真实模型别名没有获得新证明 |
| Responses reasoning summary | 继续交付原生 summary；缺失 body 不补造 | 不继承 Messages 的展示例外 |
| Messages summary | 仅实际 Build + Messages + CanonicalBridge；独立完整 AEAD 留存与授权 reader，JSON 成功/message_stop 前确认；缺失与显式空 body 分别保存 | 固定 Build 接受「不回传隐藏 summary 的可见历史续轮」的适用证明仍缺；本地工具闭环和数据库保存不替代此证明 |
| 已知 input/output/cache/reasoning counters 及 total 核对 | 标准 Usage 与 exact Attempt/source/ledger 继续保持；缺失不补零 | 不因元数据分离改变口径 |
| `usage.cost_in_usd_ticks` | **NOT_ADMITTED**；草案为 PROPOSED；失败诊断可按 BC-OBS-006 完整留存，不产生新的成功正例或结算金额 | 缺固定 endpoint/profile 下 JSON/SSE 的共同字段契约及其可分离依据 |
| `num_sources_used`、`num_server_side_tools_used`、匿名 Usage object、未映射 root/item/part 字段 | 分别保持未准入；没有通配或测试专用成功字段 | 每项自己的适用语义、形状和标准语义关系，不能继承 cost 或 summary 的结论 |

常规请求映射继续参考 CPA v8.0.40 / `d946c4fba6fc9a5cfbca1f3d85184d62ad2fb683`，
并按 ADR-0125/0126/0130 的明确后继关系解释。CPA 的转换实现不能提供 Build 服务端字段资格。
Passthrough 与显式 LosslessBridge 原契约保持；标准支持不宣称整包原生信息交付。

## 仍缺的两类服务证明

1. #61 AC1/2/7/9/11：至少一个实际额外字段的正式适用契约。对 cost 候选，需要分别覆盖 JSON
   `$.usage.cost_in_usd_ticks`、SSE `$.response.usage.cost_in_usd_ticks` 的容器/事件阶段、类型边界、
   missing/null/zero、单位及每请求/累计口径，以及与回答、summary、工具关联、标准 Usage 和模型身份的关系。
   只有客户端提取代码、公共 `api.x.ai` 文档或单个样本不足以准入。取得依据后仍须实现并验证成功前完整确认与投影。
2. #63 J1/J4/J7/S1/S2/S3：固定服务对标准可见历史续轮的规则。需要说明完整 text/function-call/result 历史中
   可以不回传隐藏 summary 的条件，以及是否依赖 native ID、ciphertext 或服务端续接；须明确目标/profile 适用关系。
   不能由 Grok CLI 的磁盘 session/resume 文档推出这种服务行为。

Codex 必需声明/历史的生产资格也须逐项成立；已有 codec、测试能力与本地 continuation 不构成服务证明。
stored/compact/WS、真实别名和上述未实际执行的高级能力不因此升级为首发新门槛。
收到新材料后只推进实际差额；不要求用户再次批准已经选择保持未批准的 cost 草案。
