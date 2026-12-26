# ADR-0139: Native Gemini API and credential binding lifecycle

| Field | Value |
| --- | --- |
| Status | Accepted |
| Date | 2026-11-05 |
| Task / Matrix / Contract references | User-selected EXP-03/08; ADR-0003/0005/0014/0037/0125/0127/0138; [scope](../support/provider-expansion-plan.md) |

## Context

The user requested binding editing/unlinking and native Gemini API Key support as the next batch.
CPA reference is frozen at 62c58a7480f3544d8cf08e7f3aadb1a1192a8949, specifically its Gemini
executor and Chat/Responses/Messages translators. Native wire details are also checked against
Google's [v1beta schema](https://generativelanguage.googleapis.com/$discovery/rest?version=v1beta).
This is a new upstream protocol; calling an OpenAI-compatible URL does not implement it.

## Decision

- Add `provider-gemini`, depending only on existing core/upstream/JSON/URL libraries. It owns
  URL composition, native request/response conversion, bounded SSE, count and catalog decoding.
  Runtime owns HTTP, credentials, egress, leases, cancellation, retries and event persistence.
- Add `google/generate-content` / `gemini.generate-content` to the closed registry. The existing
  three public protocols use CanonicalBridge; no new public Google ingress or generic plugin API.
  Only explicitly supported text/tool controls cross the bridge. Unsupported structured output,
  signed reasoning history, media and unknown nested content remain explicit failures.
- Use `x-goog-api-key`; keys never enter query strings. Use the configured models prefix with
  validated model/action segments for generateContent, streamGenerateContent?alt=sse and countTokens.
  Existing DNS/egress admission applies to every actual URL. The preset creates an ordinary sealed
  bearer credential; OAuth, Vertex, Gemini CLI and Antigravity are separate work.
- Preserve tool correlation and native signed function parts. An in-memory replay cache is scoped
  to runtime generation/endpoint, client key, credential ID/revision and upstream model, with one
  hour TTL, 128 entries and 64 KiB per part. Replay requires matching name and arguments. No cache
  identity grants authorization. Absent parts use CPA's documented bypass marker; this is not
  signature synthesis, persistent continuity, or a claim of acceptance by every Google model.
- Keep mid-conversation system/developer instructions in place using CPA's system-reminder
  conversion. Order parallel results by their original calls when native IDs are absent.
- Treat native usage fields as cumulative snapshots; merge individual counters before deriving
  inclusive input/output, cached and reasoning tokens. Missing fields stay unknown. Read trailing
  usage before a successful terminal; truncated bodies never become successful responses.
- Use the native count envelope `generateContentRequest` with resolved model, system, contents and
  function declarations. This intentionally corrects the pinned CPA count path's omission of tools
  and unsupported top-level systemInstruction. Count provenance is provider-reported; no inference,
  synthetic Usage or billing entry is produced.
- Native model discovery is bounded (100 pages, 10,000 models, 2 MiB/page, 30 seconds), rejects repeated
  cursors and retains only generateContent models. Existing durable catalog success/failure policy
  remains responsible for publication and freshness.
- PATCH/DELETE the exact endpoint+credential binding in a draft, under If-Match and the existing
  audited transaction. Edit enabled/priority/weight/concurrency only. Delete cascades the binding's
  dedicated compatible-egress profile; credentials, other bindings, routes and histories remain.
  Publication keeps existing route/capacity validation and administrative standby semantics:
  an empty pool may be published, but contributes no hard-eligible runtime capacity.
  No schema change or new migration.
- The editor retains its original revision and fields across background reads and its own automatic
  draft fork. Failed saves keep input; explicit conflict resolution requires reopening against the
  refreshed graph. Unlinking requires the existing explicit confirmation dialog.

## Consequences

A new provider is selectable through the backend preset catalog and existing onboarding UI.
Normal routing/permissions/account observations/counting continue through existing owners.
JsonSchema in CPAR's capability table denotes tool schema support; it does not promise the distinct
public response_format structured-output control. Reasoning effort mapping is coarse and remains
model-dependent; this batch does not import CPA's complete per-model thinking registry.

## Alternatives considered

A compatible OpenAI preset cannot provide native wire behavior. Copying the Go transport or adding
an authorization framework would duplicate Rust owners. Deleting accounts with bindings would
violate resource identity and retained history. Refreshing only the editor's revision would silently
overwrite concurrent scheduling changes. A partial native count body would undercount tool input.

## Validation and rollback

Cover three public formats, JSON/SSE, two tool rounds, native count without Usage, header/URL identity,
SSE splits, native usage merging, malformed/truncated/blocked content, catalog pagination, safe HTTP
failures and cancellation capacity. Cover binding authentication, revision, audit rollback, dedicated
profile cleanup and retained account/route graph, plus active-to-draft editor failure recovery.
Run Full and the independent console checks, then Ego Lite against an isolated actual gateway.
[Implementation evidence](../reports/bindings-gemini-20261105.md) separates local synthetic-provider
qualification from real Google account/client and production deployment, which are not inferred.
Rollback uses the prior binary with a compatible non-Gemini active configuration; old binaries cannot
load a new Gemini endpoint. No database downgrade is needed; inherited work must be preserved.
