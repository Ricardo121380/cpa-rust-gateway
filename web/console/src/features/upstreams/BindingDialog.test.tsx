import { act } from "react";
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { beforeEach, afterEach, expect, it, vi } from "vitest";
import { useTransport } from "@/api/client";
import { store } from "@/api/session";
import { BindingDialog } from "./BindingDialog";

let root: ReturnType<typeof createRoot>, client: QueryClient;
let writes: Request[], fail: boolean;
const binding = { endpoint_id: "ep", upstream_id: "up", credential_id: "cr", enabled: true, priority: 0, weight: 1, concurrency: 1 };
const close = vi.fn();
beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  root = createRoot(document.createElement("div")); writes = []; fail = false; close.mockReset();
  store.setSession({ kind: "key", token: "mgmt_" + "a".repeat(32), csrf: null });
  store.setConfig({ active: "live", working: "draft", workingStatus: "draft", revision: "rev-7", loaded: true });
  useTransport(async (input) => {
    const request = input as Request;
    if (request.method === "GET") return Response.json([{ id: "draft", status: "draft", revision: "rev-9", created_at_ms: 1 }]);
    writes.push(request.clone());
    return fail ? Response.json({ error: { code: "management_revision_conflict" } }, { status: 409 })
      : new Response(request.method === "DELETE" ? null : JSON.stringify(binding), { status: request.method === "DELETE" ? 204 : 200, headers: { "Content-Type": "application/json", ETag: '"rev-8"' } });
  });
});
afterEach(async () => { await act(() => root.unmount()); client.clear(); store.signOut(); useTransport(fetch); vi.unstubAllGlobals(); });
async function open(remove = false) {
  await act(() => root.render(<QueryClientProvider client={client}><BindingDialog binding={binding} remove={remove} onClose={close} /></QueryClientProvider>));
}
async function submit() { await act(() => document.querySelector("form")!.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true }))); }
async function fill(id: string, value: string) {
  const input = document.getElementById(id)!;
  await act(() => { Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(input, value); input.dispatchEvent(new Event("input", { bubbles: true })); });
}
it("edits all scheduling fields on the exact pair with a conditional draft revision", async () => {
  await open(); await fill("binding-priority", "4"); await fill("binding-weight", "3"); await fill("binding-concurrency", "2");
  await act(() => (document.querySelector('[aria-label="启用绑定"]') as HTMLButtonElement).click());
  await submit(); await vi.waitFor(() => expect(close).toHaveBeenCalledOnce());
  expect(writes).toHaveLength(1);
  expect(writes[0].method).toBe("PATCH");
  expect(new URL(writes[0].url).pathname).toBe("/admin/endpoints/ep/credential-bindings/cr");
  expect(writes[0].headers.get("X-Config-Version")).toBe("draft");
  expect(writes[0].headers.get("If-Match")).toBe('"rev-7"');
  expect(await writes[0].json()).toEqual({ credential_id: "cr", enabled: false, priority: 4, weight: 3, concurrency: 2 });
});
it("waits for explicit unlink confirmation and preserves the account explanation", async () => {
  await open(true);
  expect(document.body.textContent).toContain("账号凭据、其他绑定、请求和账单历史保留");
  expect(writes).toHaveLength(0);
  await submit(); await vi.waitFor(() => expect(writes).toHaveLength(1));
  expect(writes[0].method).toBe("DELETE");
  expect(await writes[0].text()).toBe("");
});
it("refreshes after conflict without replaying the edit or closing its form", async () => {
  fail = true; await open(); await submit();
  await vi.waitFor(() => expect(store.get().config.revision).toBe("rev-9"));
  expect(writes).toHaveLength(1); expect(close).not.toHaveBeenCalled();
  expect(document.querySelector('[role="alert"]')).not.toBeNull();
});
it("does not apply a form opened on another configuration version", async () => {
  await open(); store.setConfig({ working: "another", revision: "rev-3" });
  await submit(); await vi.waitFor(() => expect(document.querySelector('[role="alert"]')).not.toBeNull());
  expect(writes).toHaveLength(0); expect(close).not.toHaveBeenCalled();
});
it("keeps the opening revision when a read refreshes global context", async () => {
  await open(); await fill("binding-concurrency", "2"); store.setConfig({ revision: "rev-8" });
  fail = true; await submit(); await vi.waitFor(() => expect(writes).toHaveLength(1));
  expect(writes[0].headers.get("If-Match")).toBe('"rev-7"'); expect(close).not.toHaveBeenCalled();
});
it("keeps the upstream form and inputs through its own fork and failed PATCH", async () => {
  const { Upstreams } = await import("./Upstreams");
  const host = document.createElement("div"); document.body.append(host);
  await act(() => root.unmount()); root = createRoot(host);
  store.setConfig({ working: "live", workingStatus: "active", revision: "rev-7" });
  let patches = 0;
  useTransport(async (input) => {
    const req = input as Request, path = new URL(req.url).pathname;
    const versions = [{ id: "live", status: "active", revision: "rev-7", created_at_ms: 1 }, { id: "forked", status: "draft", revision: "rev-0", created_at_ms: 2 }];
    if (req.method === "POST" && path.endsWith("/fork")) return Response.json(versions[1]);
    if (req.method === "PATCH") {
      writes.push(req.clone()); patches++;
      return patches === 1 ? Response.json({ error: { code: "management_unavailable" } }, { status: 503 }) : Response.json(binding, { headers: { ETag: '"rev-1"' } });
    }
    if (path === "/admin/config-versions") return Response.json(versions);
    if (path === "/admin/upstreams") return Response.json([{ id: "up", name: "Gemini", kind: "gemini-api", enabled: true, tags: [] }]);
    if (path === "/admin/endpoints") return Response.json({ items: [{ id: "ep", upstream_id: "up", enabled: true, models_path: null }] });
    if (path.endsWith("/credential-bindings")) return Response.json([binding]);
    throw new Error(`unexpected ${path}`);
  });
  await act(() => root.render(<QueryClientProvider client={client}><Upstreams /></QueryClientProvider>));
  await vi.waitFor(() => expect(document.querySelector('[aria-label="cr 编辑绑定"]')).not.toBeNull());
  await act(() => (document.querySelector('[aria-label="cr 编辑绑定"]') as HTMLButtonElement).click());
  await fill("binding-weight", "5"); await submit();
  await vi.waitFor(() => expect(document.querySelector('[role="alert"]')).not.toBeNull());
  expect(store.get().config.working).toBe("forked");
  expect((document.getElementById("binding-weight") as HTMLInputElement).value).toBe("5");
  expect(writes).toHaveLength(1);
  await submit(); await vi.waitFor(() => expect(document.getElementById("binding-weight")).toBeNull());
  expect(writes).toHaveLength(2);
  expect(writes.every((r) => r.headers.get("X-Config-Version") === "forked" && r.headers.get("If-Match") === '"rev-0"')).toBe(true);
  await act(() => root.unmount()); host.remove(); root = createRoot(document.createElement("div"));
});
