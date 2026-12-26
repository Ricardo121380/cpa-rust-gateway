import { act } from "react";
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { useTransport } from "@/api/client";
import { store } from "@/api/session";
import { PublishDialog } from "./PublishDialog";

const active = { id: "live", revision: "rev-1", created_at_ms: 1, description: "", status: "active" } as const;
const draft = { ...active, id: "draft", revision: "rev-2", status: "draft" } as const;
const button = (label: string) => Array.from(document.querySelectorAll("button")).find((b) => b.textContent === label);
let client: QueryClient;
let root: ReturnType<typeof createRoot>;
let published: Request[];
let baseline: (Omit<typeof active, "id"> & { id: string }) | null;
let diff: (url: URL) => Response;
const page = (key: string, cursor: string | null, target = draft.revision as string) => Response.json({
  base: baseline, target: { id: draft.id, revision: target },
  items: [{ resource_kind: "upstream", resource_key: key, change: "added", changed_fields: [] }],
  next_cursor: cursor,
});

beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  root = createRoot(document.createElement("div"));
  published = [];
  baseline = active;
  useTransport(async (input) => {
    const req = input as Request;
    const url = new URL(req.url);
    if (url.pathname.endsWith("/audit-events")) return Response.json([{ id: 4, action: "config_rolled_back" }, { id: 7, action: "config_validated" }]);
    if (url.pathname.endsWith("/diff")) return diff(url);
    if (url.pathname.endsWith("/validate")) return Response.json({ valid: true, error_codes: [] });
    if (url.pathname.endsWith("/publish")) { published.push(req); return Response.json({ active_config_version_id: draft.id }); }
    if (url.pathname.endsWith("/config-versions")) return Response.json(baseline ? [baseline, draft] : [draft]);
    throw new Error(url.pathname);
  });
});
afterEach(async () => {
  await act(() => root.unmount());
  client.clear();
  store.signOut();
  useTransport(fetch);
  vi.unstubAllGlobals();
});
async function open() {
  store.setConfig({ active: baseline?.id ?? null, working: draft.id, revision: draft.revision, workingStatus: "draft", loaded: true });
  await act(() => root.render(<QueryClientProvider client={client}><PublishDialog version={draft} onClose={() => {}} /></QueryClientProvider>));
  await vi.waitFor(async () => {
    await act(() => Promise.resolve());
    expect(document.body.textContent).toContain("通过");
  });
}

it("requires the last diff page before publishing the reviewed revision", async () => {
  diff = (url) => url.searchParams.get("cursor") === "next" ? page("last-change", null) : page("first-change", "next");
  await open();
  expect(button("发布")?.disabled).toBe(true);
  await act(() => button("加载更多变更")!.click());
  await vi.waitFor(async () => { await act(() => Promise.resolve()); expect(document.body.textContent).toContain("last-change"); });
  await act(() => button("发布")!.click());
  expect(published.map((req) => req.headers.get("If-Match"))).toEqual(['"rev-2"']);
  expect(published[0].headers.get("X-Expected-Active-Version")).toBe(JSON.stringify(active.id));
});

it("shows a failed comparison and keeps publishing disabled", async () => {
  diff = () => Response.json({ error: { code: "unavailable" } }, { status: 503 });
  await open();
  expect(document.body.textContent).not.toContain("没有变更");
  expect(button("发布")?.disabled).toBe(true);
});

it("does not publish a different revision than the one compared", async () => {
  diff = () => page("stale-change", null, "rev-1");
  await open();
  expect(button("发布")?.disabled).toBe(true);
});

it("allows first publication after validation without a baseline", async () => {
  baseline = null;
  diff = () => { throw new Error("unexpected diff"); };
  await open();
  expect(button("发布")?.disabled).toBe(false);
  await act(() => button("发布")!.click());
  expect(published).toHaveLength(1);
  expect(published[0].headers.get("X-Expected-Active-Version")).toBe("null");
});

it("uses the lifecycle precondition for a baseline ID that cannot fit in an HTTP header", async () => {
  baseline = { ...active, id: "线上".repeat(64) };
  diff = () => page("changed", null);
  await open();
  await act(() => button("发布")!.click());
  expect(published).toHaveLength(1);
  expect(published[0].headers.get("X-Expected-Lifecycle-Event")).toBe("4");
});
