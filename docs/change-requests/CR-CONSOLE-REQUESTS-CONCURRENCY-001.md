# Concurrent request-ledger reads return 500

Status: fixed in code `19ebdd40` and verified on the independent ARM64 staging gateway (2026-11-04). Production rollout is pending.

The observations and hypothesis below describe the original incident. The confirmed cause, fix and
new source/binary/browser evidence are recorded in the final section and the
[management read concurrency report](../reports/management-read-concurrency-20261104.md).

## Observation

A freshly initialized gateway (`develop` at the `feature/management-console` base, debug build,
`gateway serve` with one management worker, empty state directory) answers concurrent reads of
`GET /admin/requests` and `GET /admin/requests/summary` with:

```
500 {"error":{"code":"management_internal_error","message":"Management operation failed"}}
```

The same requests succeed when sent one at a time. Reproduction with a session token `T`:

```bash
now=$(($(date +%s)*1000)); f=$((now-86400000))
for i in $(seq 1 6); do
  curl -s -w " %{http_code}\n" "http://127.0.0.1:18181/admin/requests/summary?from_ms=$f&to_ms=$now&bucket_ms=600000" \
    -H "X-Management-Key: $T" &
done; wait
```

Typically 2–5 of 6 return 500; with 24 parallel pairs about three quarters fail. The gateway logs
nothing for these failures. A management overview page legitimately issues two summaries and one
list at once, so a normal page load hits this.

## Original hypothesis

The SQLite busy/locked explanation below was an unconfirmed hypothesis. The later diagnosis found
read-capacity rejection before the store closure ran; SQLite contention was not established as the cause.

`crates/gateway-http-actix/src/management_resources/request_history.rs` maps every store error
other than `InvalidPersistedGatewayEvent` and `ConfigVersionRevisionConflict` to
`internal_error()`. A transient store condition under concurrency (presumably SQLite busy/locked on
the operations reader) is therefore reported as a permanent server fault.

## Requested change

Either serialize/queue these reads, or report a transient store condition as
`503 management_operations_busy` instead of 500 — the code `ManagementOperationsError::ReadCapacityExceeded`
already produces in `management_resources.rs` — ideally with `Retry-After`, and log the underlying
store error class. If that code becomes part of the answer, please also name it in
`docs/openapi/management-v1.json` so clients can tell "busy, retry" from "not enabled" (both are 503).

## Frontend meanwhile

`web/console` retries 500s and `management_operations_busy` twice with backoff and shows a retry
action when they persist. It treats other 503s as "not enabled in this deployment". It does not hide
or fabricate data.

## 2026-11-04 staging recheck before the backend fix

Still open. PR #76's console on the existing ARM64 staging gateway reproduced concurrent GET 500s
for the failed-request list and account inventory. Keeping the overview mounted confirmed a 500
followed by 200 for the exact same request query; the bounded retry began about 1.70 seconds later.
Leaving a page before a retry completed is not counted as a recovered query. No backend root cause
or status mapping was changed. See the [Full and WebUI report](../reports/issue70-full-webui-20261104.md)
for source, host identity and browser evidence.

## 2026-11-04 confirmed cause and fix

The shared operational read semaphore admits four blocking jobs. Its outer
`ReadCapacityExceeded` error was flattened to generic 500 by request list/summary, unified account
inventory and Client Key activity handlers. These now use the existing management error mapper:
`503 management_operations_busy`, `Retry-After: 1`, `Cache-Control: no-store`.
Inner store failures retain their existing classification. Capacity remains four and the permit
stays with the blocking job even if its caller future is cancelled.

With the stock gateway and no configured Provider, twelve simultaneous reads changed from
4×200 + 8×500 to 4×200 + 8×503; serial controls before/after were 200. The exact new ARM64 binary
independently produced 4×200 + 8×503 and recovered. Two regressions cover four protected GET routes
and cancelled-future permit lifetime. Full is 44/44 PASS, Rust 1761/0/23, source `19ebdd40`.

The new binary (`53723188…f690d`) is running on independent staging. PR #76's unchanged runtime
completed twelve-page browser rechecks and draft/edit/validate/publish/rollback. All 114 recorded
management requests succeeded, with no 500; normal browser loads did not trigger 503 this round,
so overloaded browser retry activation is not claimed. Active `commandcode-20261103 / rev-14`
was restored. Original REDs and the earlier browser 500s remain preserved; production was not changed.
See the [fixed-source report and receipts](../reports/management-read-concurrency-20261104.md).
