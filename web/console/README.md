# CPAR console (`web/console`)

An independent management console built against `docs/openapi/management-v1.json`.
The Rust gateway and console have separate builds. The console serves `/admin-ui/`
and proxies `/admin` to the gateway's loopback management listener.

## Run

```bash
npm ci --ignore-scripts --no-audit --no-fund
npm run build
CONSOLE_GATEWAY=http://127.0.0.1:18181 npm start
```

Open `http://127.0.0.1:8790/admin-ui/`. The gateway must already be running with
`--management-listen 127.0.0.1:18181` and its default browser origin. Both listeners
remain on loopback. For a remote host, tunnel console port 8790 over SSH to the
same local port. The server accepts the console's own browser Origin before
translating it to the management listener's origin. It preserves authentication,
CSRF, configuration-version and revision headers, and streams responses directly.
`CONSOLE_GATEWAY` accepts an HTTP loopback origin. Alternate configured management
browser origins require a corresponding proxy configuration.

The [systemd template](../../deploy/systemd/cpa-rust-console.service) runs the built
bundle with Node.js. It expects `dist/` and `scripts/serve-csp.mjs` under
`/opt/cpa-rust-gateway/console/`, and the existing `cpa-gateway` account.

For frontend development:

```bash
CONSOLE_GATEWAY=http://127.0.0.1:18181 npm run dev
npm run dev:mock      # isolated in-memory demo
```

Initialize an administrator with `gateway admin-login init --state-dir <absolute-dir>
--password-file <new-private-file>`. Log in with that account or a management key and
its CSRF token. The first administrator login forces a password change, which revokes
every session. Credentials stay in the current page's memory.

## Gates

```bash
npm run typecheck && npm test && npm run test:server && npm run build && npm run check
```

`scripts/check.mjs` enforces the console's bundle and CSP constraints:

- `dist/` is exactly `index.html`, `assets/index.css`, `assets/main.js`, `assets/vendor.js`;
- nothing violates the management CSP (`script-src 'self'; style-src 'self'`): no inline
  `<script>`/`<style>`, no injected style elements, no external origins or fonts;
- no browser storage; no raw `fetch` outside `src/api/client.ts`;
- `src/api/schema.d.ts` and `src/api/ops.gen.ts` match the contract (`npm run gen:types`).

## Structure

- `src/api/` — typed client (`openapi-fetch`), header rules generated from the contract
  (`X-Management-Key`, CSRF, `X-Config-Version`, `If-Match`), in-memory session, mock transport.
- `src/app/` — shell, hash router, theme and toasts. Use the Versions page to select, fork,
  validate or publish a configuration. The global header has no version selector.
- `src/features/<area>/` — overview, requests, usage and billing, accounts, onboarding,
  upstreams, routing, access, versions, runtime, audit and backup, system.

Design language: a warm neutral palette in light and dark, neutral cards (color is reserved for data
and status), one type scale (Tailwind plus `text-2xs` for dense metadata), four radii
(`md` controls, `lg` inner blocks, `xl` cards, `full` pills). Components are shadcn/ui on Radix
(`components.json`), Lucide icons, Motion for the few transitions, Recharts through shadcn `chart`,
TanStack Query for server state and Zustand for the small client stores (session, theme, toasts,
route; memory only). Two beUI pieces remain because nothing equivalent meets the CSP: the toast
stack (sonner injects `<style>`) and `NumberTicker`. Transitions.dev CSS supplies the onboarding
page slide. The beUI components' license should be confirmed before release.

After backend contract changes, run `npm run gen:types` before type checking and
commit the generated schema and operation headers together.

## Known backend observations

Filed as change requests, worked around on the frontend:

- `docs/change-requests/CR-CONSOLE-REQUESTS-CONCURRENCY-001.md` — concurrent request-ledger reads
  intermittently return 500.
- `docs/change-requests/CR-CONSOLE-VALIDATE-RESULT-001.md` — validation reports an invalid graph
  as 409 without reasons instead of `Validation{valid:false}`.

Existing endpoint/credential bindings support editing enabled, priority, weight and concurrency,
and explicit unlinking through draft PATCH/DELETE. Unlinking preserves credentials/history and
removes the binding-specific egress profile. A form pins its source revision and survives its own
active-to-draft fork; a conflict requires reopening against refreshed data. New bindings can be
created through the management API; publication still validates routes and capacity.

## Supplier onboarding and quota history

The onboarding page reads `/admin/channel-presets` from the backend. A single conditional
`POST /admin/channel-presets/{preset_id}/connections` creates a complete draft graph.
Manual model selection explicitly uses the existing unlisted-model admission; it does not
create fake discovery evidence or qualify provider capabilities. Creation never publishes
or issues client keys. OpenCode and TypeSafe entries remain unavailable pending their adapters.

Account details display live quota and paginated seven-day observation history. Kimi uses the
same `live_quota` shape while preserving legacy metadata; managed quota reads and caches are
configuration/credential-revision scoped. Unknown periods remain unknown. See
[accepted scope](../../docs/support/provider-expansion-plan.md) for remaining work.

The Gemini API Key preset uses the native `google/generate-content` adapter. Its local and real
Provider qualification boundaries are in [the second batch report](../../docs/reports/bindings-gemini-20261105.md).
