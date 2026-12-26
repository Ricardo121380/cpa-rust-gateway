import { act } from "react";
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { useTransport } from "@/api/client";
import { store } from "@/api/session";
import { PresetConnectionDialog } from "./PresetConnectionDialog";

let root: ReturnType<typeof createRoot>;
let client: QueryClient;
let writes: { req: Request; body: Record<string, unknown> }[];
let failure = false;
let stale = false;
const presets = [
  { id: "a", name: "Supplier A", note: "From backend", unavailable_reason: null, endpoints: [{ id: "chat", base_url: "https://example.test/prefix", inference_path: "/chat", adapter_id: "openai-compatible.chat-completions", api_format: "openai/chat-completions", models_path: null }] },
  { id: "b", name: "Supplier B", note: "Second", unavailable_reason: null, endpoints: [{ id: "messages", base_url: "https://other.test", inference_path: "/v1/messages", adapter_id: "anthropic-compatible.messages", api_format: "anthropic/messages", models_path: null }] },
  { id: "unsupported", name: "Future supplier", note: "", unavailable_reason: "needs adapter", endpoints: [] },
];
beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  root = createRoot(document.createElement("div")); writes = []; failure = false; stale = false;
  store.setSession({ kind: "key", token: "mgmt_" + "a".repeat(32), csrf: null });
  store.setConfig({ active: "live", working: "draft", workingStatus: "draft", revision: "rev-7", loaded: true });
  useTransport(async (r) => {
    const req = r as Request; const url = new URL(req.url);
    if (req.method !== "GET") {
      writes.push({ req, body: await req.json() });
      if (stale && writes.length === 1) return Response.json({ error: { code: "management_revision_conflict" } }, { status: 409 });
      return failure ? Response.json({ error: { code: "channel_preset_conflict", message: "Duplicate model" } }, { status: 409 })
        : Response.json({ upstream_id: "up", endpoint_id: "ep", credential_id: "cr", public_model_id: "m", route_id: "r", access_group_id: "g" }, { status: 201, headers: { ETag: '"rev-8"' } });
    }
    if (url.pathname === "/admin/channel-presets") return Response.json(presets);
    if (url.pathname === "/admin/access-groups") return Response.json([{ id: "g", name: "Existing users", status: "active", limits: {} }]);
    if (url.pathname === "/admin/config-versions") return Response.json([{ id: "draft", status: "draft", revision: "rev-9", created_at_ms: 1 }]);
    throw new Error(url.pathname);
  });
});
afterEach(async () => { await act(() => root.unmount()); client.clear(); store.signOut(); useTransport(fetch); vi.unstubAllGlobals(); });
async function open() {
  await act(() => root.render(<QueryClientProvider client={client}><PresetConnectionDialog onClose={() => {}} /></QueryClientProvider>));
  await vi.waitFor(async () => { await act(() => Promise.resolve()); expect(document.querySelector("#preset-supplier")).not.toBeNull(); });
}
async function fill(id: string, value: string) {
  const el = document.getElementById(id) as HTMLInputElement | HTMLSelectElement;
  await act(() => {
    const proto = el instanceof HTMLSelectElement ? HTMLSelectElement.prototype : HTMLInputElement.prototype;
    Object.getOwnPropertyDescriptor(proto, "value")!.set!.call(el, value);
    el.dispatchEvent(new Event(el instanceof HTMLSelectElement ? "change" : "input", { bubbles: true }));
  });
}
async function submit() {
  await act(() => document.querySelector("form")!.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true })));
  await vi.waitFor(() => expect(writes).toHaveLength(1));
}

it("uses backend paths and clears supplier credentials when switching plans", async () => {
  await open(); await fill("preset-supplier", "a");
  expect(document.body.textContent).toContain("https://example.test/prefix/chat");
  expect((document.querySelector('option[value="unsupported"]') as HTMLOptionElement).disabled).toBe(true);
  await fill("preset-key", "synthetic-secret"); await fill("preset-model", "model-a");
  await fill("preset-supplier", "b");
  expect((document.getElementById("preset-key") as HTMLInputElement).value).toBe("");
  expect((document.getElementById("preset-model") as HTMLInputElement).value).toBe("");
  expect(document.body.textContent).toContain("https://other.test/v1/messages");
});

it("writes once with the reviewed draft identity and leaves publication and key issuance explicit", async () => {
  await open(); await fill("preset-supplier", "a"); await fill("preset-key", "synthetic-secret"); await fill("preset-model", "m-a"); await fill("preset-group", "g");
  await submit();
  expect(writes[0].req.headers.get("X-Config-Version")).toBe("draft");
  expect(writes[0].req.headers.get("If-Match")?.replaceAll('"', "")).toBe("rev-7");
  expect(writes[0].body).toMatchObject({ endpoint: "chat", api_key: "synthetic-secret", upstream_model: "m-a", public_model_name: "m-a", access_group_id: "g" });
  await vi.waitFor(async () => { await act(() => Promise.resolve()); expect(document.body.textContent).toContain("渠道已加入草稿"); });
  expect(document.getElementById("preset-key")).toBeNull();
  expect(document.body.textContent).not.toContain("synthetic-secret");
  expect(writes.map((w) => new URL(w.req.url).pathname)).toEqual(["/admin/channel-presets/a/connections"]);
});

it("keeps a failed connection in the form without a success or automatic retry", async () => {
  failure = true;
  await open(); await fill("preset-supplier", "a"); await fill("preset-key", "synthetic-secret"); await fill("preset-model", "m-a");
  await submit();
  await vi.waitFor(async () => { await act(() => Promise.resolve()); expect(document.querySelector('[role="alert"]')).not.toBeNull(); });
  expect(document.body.textContent).not.toContain("渠道已加入草稿");
  expect(writes).toHaveLength(1);
});

it("refreshes a stale revision and waits for an explicit retry with the preserved form", async () => {
  stale = true;
  await open(); await fill("preset-supplier", "a"); await fill("preset-key", "synthetic-secret"); await fill("preset-model", "m-a");
  await submit();
  await vi.waitFor(async () => { await act(() => Promise.resolve()); expect(document.body.textContent).toContain("已读取最新版本"); });
  expect(writes).toHaveLength(1);
  expect((document.getElementById("preset-key") as HTMLInputElement).value).toBe("synthetic-secret");
  await act(() => document.querySelector("form")!.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true })));
  await vi.waitFor(() => expect(writes).toHaveLength(2));
  expect(writes[1].req.headers.get("If-Match")?.replaceAll('"', "")).toBe("rev-9");
});
