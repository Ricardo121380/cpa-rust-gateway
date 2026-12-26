import { act } from "react";
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { expect, it, vi } from "vitest";
import { store } from "@/api/session";
import { useTransport } from "@/api/client";
import type { S } from "@/api/hooks";
import { useQuota } from "./quota";
import { QuotaHistory } from "./QuotaHistory";

const account = { id: "same-id", native: false, managed: { credential: { revision: 1 } } } as S<"UnifiedAccountItem">;
it("pins managed quota requests and caches to their configuration version", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const qc = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  const host = document.createElement("div"); const root = createRoot(host);
  const seen: (string | null)[] = [];
  useTransport(async (r) => { const version = (r as Request).headers.get("X-Config-Version"); seen.push(version); return Response.json({ live_quota: { source: version, windows: [] } }); });
  store.setConfig({ working: "draft-a", loaded: true });
  function Probe() { const q = useQuota(account); return <span>{q.data?.obs?.source ?? "pending"}</span>; }
  try {
    await act(() => root.render(<QueryClientProvider client={qc}><Probe /></QueryClientProvider>));
    await vi.waitFor(async () => { await act(() => Promise.resolve()); expect(host.textContent).toBe("draft-a"); });
    await act(() => store.setConfig({ working: "draft-b" }));
    expect(host.textContent).not.toBe("draft-a");
    await vi.waitFor(async () => { await act(() => Promise.resolve()); expect(host.textContent).toBe("draft-b"); });
    expect(seen).toEqual(["draft-a", "draft-b"]);
  } finally { await act(() => root.unmount()); qc.clear(); store.signOut(); useTransport(fetch); vi.unstubAllGlobals(); }
});

it("keeps history filters fixed across pages and displays unknown observations without inventing usage", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const qc = new QueryClient(); const host = document.createElement("div"); const root = createRoot(host);
  const seen: URLSearchParams[] = [];
  useTransport(async (r) => {
    const q = new URL((r as Request).url).searchParams; seen.push(q);
    const next = q.get("after_id") === "11";
    return Response.json({ has_more: !next, next_after_id: next ? null : 11, entries: [{ id: next ? 12 : 11, observed_at_ms: 1000, window: "daily", used_percent: null, confidence: "unknown", status: "failed", completeness: "unknown", stale: true, provider: "kimi", source: "rest", gap_before: [1, 2], reset_at_ms: null }] });
  });
  store.setConfig({ working: "draft", loaded: true });
  try {
    await act(() => root.render(<QueryClientProvider client={qc}><QuotaHistory account={account} /></QueryClientProvider>));
    await vi.waitFor(async () => { await act(() => Promise.resolve()); expect(host.textContent).toContain("用量未知"); });
    const more = Array.from(host.querySelectorAll("button")).find((b) => b.textContent === "加载更多记录")!;
    await act(() => more.click());
    await vi.waitFor(() => expect(seen).toHaveLength(2));
    expect(seen[0].get("config_version_id")).toBe("draft");
    expect(seen[0].get("account_kind")).toBe("credential");
    expect(seen[0].get("account_id")).toBe("same-id");
    expect(seen[1].get("from_ms")).toBe(seen[0].get("from_ms"));
    expect(seen[1].get("to_ms")).toBe(seen[0].get("to_ms"));
    expect(host.textContent).not.toContain("已用 0%");
  } finally { await act(() => root.unmount()); qc.clear(); store.signOut(); useTransport(fetch); vi.unstubAllGlobals(); }
});
