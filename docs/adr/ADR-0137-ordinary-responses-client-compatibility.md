# ADR-0137: Ordinary Responses client compatibility

| Field | Value |
| --- | --- |
| Status | Accepted |
| Date | 2026-11-03 |
| Task / Matrix / Contract references | User-requested CommandCode integration and actual client tests; ADR-0116/0118/0120/0121/0125; BC-PROTOCOL-010/014/015 |

## Context

The user requested CommandCode's ordinary Responses endpoint in CPAR staging, using their
new Only-my-Pi test key, followed by actual Codex, Pi and Claude tests. The first Pi stream failed
on an output-text index alias. Codex and Claude were rejected locally because existing request
diagnostic consumption and some already implemented native history were restricted to Build.
Those restrictions describe the earlier Build qualification scope; they do not establish that
ordinary OpenAI-compatible Responses has the same activation requirements.

The behavior reference remains CPA v8.0.40, `d946c4fba6fc9a5cfbca1f3d85184d62ad2fb683`,
`internal/runtime/executor/openai_compat_executor.go` and the corresponding Responses translators.
CPA's native request handling motivates preserving client identities and history. CPAR retains
its separately established local diagnostic recipient and authentication boundaries.

## Decision

Extend the existing C4/M4 local receipt to routes whose matching candidates all use either actual
Build or ordinary `openai-compatible.responses`, a Responses target and a Canonical projection.
Messages requires CanonicalBridge; Codex permits Canonical/CanonicalBridge. The authenticated
HTTP source, closed field shapes, exact raw value, encryption, owner/source binding, TTL and
durable confirmation before any Attempt remain unchanged. CPAR remains the final recipient;
neither field is forwarded. Native Anthropic metadata retains its separate native path. Empty,
incompatible or passthrough recipient sets reject; no configuration flag bypasses confirmation.

Ordinary HTTP Responses Canonical/CanonicalBridge accepts already validated non-assistant message
IDs and the bounded history of BC-PROTOCOL-014. Preserve absent reasoning ID, present/null summary
companions and function-result ID; invent no identities and remove no history. Opaque encrypted
reasoning continues to require its owning adapter and cannot enter generic encoding. Namespaces
and hosted search retain their independent admission restrictions. Ordinary parallel function
calls continue to depend on their existing effective capability checks. Build activation and
its default production rejections are unchanged.

For upstream SSE, normalize `summary_index` to `content_index` only on output_text delta/done and
output_text content-part added/done when the native content index is absent. Both names reject.
Reasoning schemas, item/output identity, nonnegative index, text confirmations, terminal status,
Usage validation and all size bounds remain enforced. This handles the captured CommandCode wire
without suppressing errors or fabricating a successful terminal.

## Consequences

No schema, key format, account lifecycle or event/ledger format changes. The CommandCode actual
client result is a separate profile; it confers no Grok Build, hosted-search, multimodal or whole
ticket qualification. The Codex basic-tools profile disables optional web search and multi-agent
declarations using its own isolated configuration. Claude remains D2 with its four explicit
controls. Unknown or cancelled Usage and price remain unknown when not reported by the Provider.

## Alternatives considered

- Forward client diagnostics as generic root options: changes the established final recipient.
- Mark Build qualified or alias CommandCode as Grok: confuses adapter identity and service evidence.
- Delete IDs/history or rewrite tool declarations at the gateway: changes client semantics.
- Accept arbitrary SSE fields or terminal-only success: loses consistency and failure detection.

## Validation and rollback

Retain initial actual-client failures and the captured-wire regression. Verify fragmented SSE
and conflicting aliases, ordinary public HTTP receiver/history fidelity, encrypted local readback
and foreign-owner denial, missing confirmation and incompatible modes with zero sends, then the
actual isolated clients against one bound Linux staging binary. Run the affected and shared gates.
Rollback uses the prior staging binary and coherent state/keys; the production instance is
outside this change. Exact results, limitations and artifacts belong in the task report.
