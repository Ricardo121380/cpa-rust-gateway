# ADR-0138: Backend channel presets and atomic onboarding

| Field | Value |
| --- | --- |
| Status | Accepted |
| Date | 2026-11-05 |
| Task / Matrix / Contract references | User-selected EXP-01/02/04; ADR-0003/0006/0069/0072/0124; [accepted scope](../support/provider-expansion-plan.md) |

## Context

The user approved supplier presets and complete onboarding. Chaining existing resource APIs
in a browser can leave a partial connection. Brand/plan and protocol are separate:
Kimi Coding API keys cannot enter its OAuth importer; TypeSafe/System One is not Messages.
Reference facts are pinned to CPA 62c58a7480f3544d8cf08e7f3aadb1a1192a8949 and
sub2api 8e92c892b47f3f934f18ce63da4c4dcb75f0b6bd. No sub2api implementation is copied.

## Decision

- Keep recipes in gateway-control; expose them through the protected API. The console has
  no duplicate URL table. Recipes do not prove model entitlement or Provider qualification.
- Reuse the three generic adapters. One command explicitly selects one protocol and manually
  names one upstream/public model. No implicit protocol fallback or plugin framework.
- In one existing SQLite transaction create egress policy, upstream, endpoint, sealed credential,
  exact binding, model, route, candidate, optional new access group and grant. One revision
  increment and one audit event; a failure at any point rolls back everything.
- Preserve authentication, CSRF, draft/If-Match, AEAD version/credential/upstream binding and
  secret-free responses/audit. Require an active selected group; report collisions as conflicts.
- Use fixed HTTPS URLs, exact-host egress and deny redirects. Include models_path only where
  the reference explicitly identifies the catalog endpoint.
- Manually supplied models explicitly use the existing allow_unlisted_model=true candidate
  switch (ADR-0006). Do not fabricate discovery evidence or enable extra semantic capabilities.
- Creation does not publish, issue client keys or call providers. Reuse validate/diff/publish;
  after stale revision, refresh context and groups, retain form data and require manual retry.
- OpenCode Go/Zen and TypeSafe remain unavailable until their session/model selection or
  System One implementations exist. They remain approved work.
- Convert existing Kimi metadata into live_quota without removing legacy fields. Quota queries
  and caches use the same configuration/credential identity. History is sampled observation,
  not inferred consumption or balance.

## Consequences

No schema, dependency or credential format changes. Ten selectable supplier/plan recipes
are not ten new adapters. Manual setup works without live discovery; selectable discovery,
connection testing and OAuth-flow completion remain tracked work. Production is unchanged.

## Alternatives considered

Browser-only constants duplicate configuration; sequential writes leave partial graphs;
generic TypeSafe/OpenCode entries conceal missing wire behavior; fake catalog records replace
evidence with assumptions; automatic publication bypasses review.

## Validation and rollback

Test every enabled recipe through stored graph creation and RouteCompiler admission, correct
AAD decryption, revision/audit count, conflicts/stale/active rejection and existing-group grants.
Test HTTP auth and a forced final-grant failure; verify complete rollback. Test form secret
lifetime, revision recovery, quota cache identity and history pagination. Run shared gates and
an isolated real gateway/browser workflow. Real Provider/client qualification stays separate.
Removing the new entry point requires no migration; created graphs use existing resources.
