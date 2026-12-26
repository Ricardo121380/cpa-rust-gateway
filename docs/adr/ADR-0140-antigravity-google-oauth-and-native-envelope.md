# ADR-0140: Antigravity Google OAuth and native Cloud Code envelope

| Field | Value |
| --- | --- |
| Status | Accepted |
| Date | 2026-11-05 |
| References | EXP-09 authorization/native slice; ADR-0099/0138/0139 |

The user selected Antigravity Google authorization and native access after Gemini API support.
The wire/auth reference is CLIProxyAPI `585f97deac9aa57c700301221fb1a7085e1827cc` (MIT), frozen
separately from the earlier Gemini reference. This implements the native channel, not a Gemini Key preset.

## Decision

Keep the Google wire family in `provider-gemini::antigravity`. Reuse canonical text/tool conversion,
SSE/usage decoding, runtime leases, egress admission, count/catalog workers and durable OAuth refresh.
Register `antigravity.generate-content` under the existing `google/generate-content` wire format.
The HTTP management adapter may use the provider-owned credential parser; core/control/router gain
no provider dependency. Existing serde/sha2/zeroize primitives are added only to the Google provider.
No new crate, database schema, daemon, plugin layer, or public Google API is introduced.

Google authorization reuses the revision/actor/version/owner-bound PKCE session, one-use code claim,
encrypted credential persistence and secret-free operation receipt. Add S256 PKCE to CPA's installed-app
flow, retaining its public client registration and loopback redirect. The embedded installed-app
registration parameter is public upstream application metadata, not a user's password or confidential
OAuth client secret: Google's [native OAuth documentation](https://developers.google.com/identity/protocols/oauth2/native-app)
explicitly describes this distinction. User access/refresh tokens remain zeroized and encrypted;
no tokens or callbacks appear in logs, receipts or browser storage. Personal token input is never
sent to a model or a development service.

Exchange, authenticated user-info and Cloud Code project discovery use fixed HTTPS origins, no
ambient proxy and no redirects, 64 KiB responses, at most 15 seconds/request and 40 seconds for the
exchange chain. Missing project uses the returned default/current entitlement or documented free tier;
onboarding polls at most five times. No fabricated project or paid subscription purchase.
Google must return a stable account ID, email, refresh token and observed project before persistence.
Reauthorization preserves observed account binding and disabled status. Refresh retains project/account,
accepts an omitted replacement refresh token, and reuses durable claims/CAS/backoff/revocation handling.

Native calls use a selected account's Bearer token and stored project, fixed Hub 2.29.0 identity,
HTTP/1.1 keep-alive, and account-isolated bounded connection pools. No fallback between consumer and
enterprise hosts. The action prefix is `/v1internal`; models remain JSON fields. Session IDs are
stable hashes scoped by client/account plus first user input. This is not general scheduler affinity
or persistent conversation lineage; those remain EXP-09/12 follow-up work.

Inference always consumes native SSE, including when a public client requests JSON. Unwrap each
`response`, preserve signed tool parts in the existing bounded account/client/model cache, and read
trailing usage. Native tool output with actual semantic events and measured usage may complete on
clean EOF without finishReason (as the current CPA reference does); empty streams, transport errors,
cancellation and inline/bare JSON errors never synthesize success. Ordinary Gemini's terminal policy
is unchanged. Tool-result roles and schema locations are adapted without rewriting argument values.
This slice does not promise signed Claude thinking replay, structured output or media.

Native count uses `{request: ...}` and no routing/session fields, produces provider-reported counts
without Usage/billing. Model discovery posts the observed project and parses the bounded model map;
missing/null catalog remains unknown, empty object is authoritative empty.

The console prepares the native target, opens Google authorization, accepts a complete callback URL,
reads the receipt, then atomically adds binding/model/route/group grant to the draft. Reuse an enabled
existing binding without changing scheduling settings; refuse a disabled binding. Use explicit
If-Match at every stage. One-use code submission is never retried automatically. Config/session
changes clear callback state and stop writes. Publication and Key issuance remain explicit existing flows.

## Validation and limits

Cover Google credential parsing/refresh, OAuth state/replay/identity/receipt, atomic model configuration,
three public protocols with JSON/SSE and two tool rounds, count without Usage, catalog, failures,
cancellation and scoped connection reuse. Run Full, console checks and Ego Lite against isolated
management resources. Synthetic exchange/HTTP fixtures cannot qualify a real Google account or a
production deployment. Account quota display and general scheduler affinity remain separate pending
items in EXP-09/12, rather than being inferred from authorization or a successful model request.

Rollback selects a previously supported active configuration before using the prior binary. Existing
credentials/configurations and inherited changes remain intact; no migration or production mutation.
