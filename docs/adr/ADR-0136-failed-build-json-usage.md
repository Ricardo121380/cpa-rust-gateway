# ADR-0136: Received Usage on failed Build JSON responses

| Field | Value |
|---|---|
| Status | Accepted |
| Date | 2026-11-02 (Asia/Shanghai) |
| Task / Matrix / Contract references | #61 AC5/13, #63 J6/J7/S5; ADR-0109/0111/0112/0114; BC-PROVIDER-003, BC-OBS-006 |

## Context

The public Responses JSON regression receives HTTP200 with a valid native `status=failed` and
known Usage. The adapter's success-only finite-response decoder returns an error before an
event source exists, so no received Usage reaches the observer. The same failed SSE snapshot
already emits validated Usage followed by a safe failure. The public regression records zero
Usage instead of one before this change. This is independent of extra-field success admission.

The ordinary CPA reference remains v8.0.40, `d946c4fba6fc9a5cfbca1f3d85184d62ad2fb683`:
`XAIExecutor.Execute` in `internal/runtime/executor/xai_executor_execute.go` collects native
Usage before translation and publishes observed detail on translation failure. CPA uses an
upstream SSE-to-finite path here; it does not supply a failed-JSON server schema or CPAR's
private evidence policy. CPAR reuses its existing failed-SSE validator and observer rather than
copying CPA's permissive normalization or inventing another compatibility layer.

## Decision

Separate the adapter's validated finite event sequence from the success-only `CanonicalResponse`
result. The public success-only decoder still rejects failed responses. For actual execution,
strictly parse and bound the received JSON/content encoding, validate root, native response/model
identity and failed status, then use the same failed-snapshot handler as SSE: ResponseStart,
optional validated Usage, safe StreamError. Never emit the failed snapshot's output as completed
answer/tool items or a ResponseEnd. Invalid Usage, duplicate JSON, identity and root conflicts
remain unavailable rather than being repaired or turned into zero.

The existing public observer attaches the actual Attempt and confirms any rejected complete
Usage companion through the same bounded writer/AEAD/reader. Raw source is `build_json`;
the exact Usage object is retained only under BC-OBS-006's existing failed diagnostic contract.
The Request remains Failed. A started HTTP200 source is distinct from successful client delivery,
as on SSE; no transparent retry, alternative candidate or additional upstream read is introduced.

No response metadata is newly admitted for success. `cost_in_usd_ticks` stays NOT_ADMITTED,
native costs stay outside settlement, unknown costs stay UNKNOWN, and Messages summary retains
its independent qualification/confirmation contract. Profile1.0.50, model alias proof set,
production capabilities, request-field gates, reload policy and schema42 are unchanged.

## Consequences

Responses and Messages JSON can account for already received validated counters on this failure
shape without claiming the failed response succeeded. Extra Usage can be authenticated and read
back by the existing operator reader; missing/null Usage creates no Usage or ledger row. Invalid
native identity prevents unvalidated Usage attribution. This does not resolve #61 AC7 or fixed
Build visible-history continuation under #63, and does not qualify a real Provider or client.

## Alternatives considered

- Keep the success-only decoder in the adapter: loses received failure Usage before observation.
- Return failed JSON as a successful CanonicalResponse: contradicts its success invariant.
- Add another raw capture/writer or relax extra-field projection: duplicates existing mechanisms
  and would incorrectly grant success metadata qualification.

## Validation and rollback

Public Responses/Messages JSON regressions use the production compiler/factory and Build adapter
with an independent loopback receiver. Verify one send, failed delivery, exact counters/Attempt,
complete encrypted readback, foreign owner UNKNOWN and one unpriced ledger identity; regress
missing/null/invalid Usage and root/model conflicts. Existing SSE failure, Messages summary,
tool-cycle, recording-fault and cancellation tests apply to the unchanged shared observer.
Bind Full and separate Standards/Spec review to the final source and keep the original RED.
The stock non-test build and process probe must independently establish production inclusion.

Rollback is this isolated decoder/adapter increment; it restores the demonstrated lost-Usage
defect, not a qualified metadata allowance. There is no migration, key/TTL/payload revision,
production configuration change, deployment, real inference authorization or binary-only restore.
