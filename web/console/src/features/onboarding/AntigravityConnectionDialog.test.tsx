import { act } from "react";
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { useTransport } from "@/api/client";
import { store } from "@/api/session";
import { AntigravityConnectionDialog } from "./AntigravityConnectionDialog";
let root: ReturnType<typeof createRoot>;
let client: QueryClient;
let writes: { request: Request; body: Record<string, unknown> }[];
let receiptState: string;
let uncertain: boolean;
let cancelFails: boolean;
let closed: ReturnType<typeof vi.fn<() => void>>;
beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  root = createRoot(document.createElement("div")); writes = []; receiptState = "completed"; uncertain = false; cancelFails = false; closed = vi.fn();
  store.setSession({ kind: "key", token: "mgmt_" + "g".repeat(32), csrf: null });
  store.setConfig({ active: "live", working: "draft", workingStatus: "draft", revision: "rev-0", loaded: true });
  useTransport(async (raw) => {
    const request = raw as Request; const path = new URL(request.url).pathname;
    if (request.method === "GET") {
      if (path === "/admin/access-groups") return Response.json([{ id: "users", name: "Existing users", status: "active", limits: {} }]);
      if (path === "/admin/account-authorization/receipt") return Response.json({ session_id: "receipt", channel: "antigravity", config_version: "draft", upstream_id: "antigravity", credential_id: "google-saved", started_revision: "rev-3", revision: "rev-4", state: receiptState, expires_at_ms: Date.now() + 600000 });
      throw new Error(path);
    }
    const text = await request.text(); const body = text ? JSON.parse(text) : {};
    writes.push({ request, body });
    if (path.endsWith("prepare-target")) return Response.json({ upstream_id: "antigravity", endpoint_id: "antigravity-native", prepared: true }, { headers: { ETag: '"rev-3"' } });
    if (path.endsWith("/start")) return Response.json({ state: "pending", session_id: "receipt", authorization_url: "https://accounts.google.com/o/oauth2/v2/auth?state=state", expires_at_ms: Date.now() + 600000 });
    if (path.endsWith("/cancel")) return new Response(null, { status: cancelFails ? 409 : 204 });
    if (path.endsWith("/callback")) {
      if (uncertain) throw new TypeError("synthetic response loss");
      return Response.json({ id: "google-saved" }, { status: 201, headers: { ETag: '"rev-4"' } });
    }
    if (path.endsWith("/connections")) return Response.json({ upstream_id: "antigravity", endpoint_id: "antigravity-native", credential_id: "google-saved", public_model_id: "model", route_id: "route", access_group_id: "users" }, { status: 201, headers: { ETag: '"rev-5"' } });
    throw new Error(path);
  });
});
afterEach(async () => { await act(() => root.unmount()); client.clear(); store.signOut(); useTransport(fetch); vi.unstubAllGlobals(); });
async function open() {
  await act(() => root.render(<QueryClientProvider client={client}><AntigravityConnectionDialog onClose={closed} /></QueryClientProvider>));
}
async function click(label: string) {
  const button = Array.from(document.querySelectorAll("button")).find((b) => b.textContent === label)!;
  expect(button).toBeDefined(); await act(async () => button.click());
}
async function fill(id: string, value: string) {
  const node = document.getElementById(id) as HTMLInputElement | HTMLTextAreaElement;
  await act(() => {
    const proto = node instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
    Object.getOwnPropertyDescriptor(proto, "value")!.set!.call(node, value);
    node.dispatchEvent(new Event("input", { bubbles: true }));
  });
}
async function authorize() {
  await click("开始 Google 授权");
  await fill("google-callback", "http://localhost:51121/oauth-callback?code=one-use-code&state=state");
  await click("完成 Google 授权");
}
it("prepares the fixed target, consumes the code once and saves a model against the receipt revision", async () => {
  await open(); await authorize();
  expect(document.getElementById("google-callback")).toBeNull();
  expect(document.body.textContent).not.toContain("one-use-code");
  await fill("google-model", "gemini-test"); await fill("google-name", "Google users"); await click("保存模型与权限");
  expect(writes.map((w) => new URL(w.request.url).pathname)).toEqual([
    "/admin/account-channels/antigravity/prepare-target", "/admin/upstreams/antigravity/antigravity-authorization/start",
    "/admin/upstreams/antigravity/antigravity-authorization/callback", "/admin/account-channels/antigravity/connections",
  ]);
  expect(writes[2].request.headers.get("If-Match")).toBe('"rev-3"');
  expect(writes[3].request.headers.get("If-Match")).toBe('"rev-4"');
  expect(writes[3].body).toMatchObject({ credential_id: "google-saved", endpoint_id: "antigravity-native", upstream_model: "gemini-test", public_model_name: "gemini-test" });
  expect(document.body.textContent).toContain("审阅并发布后才对客户端生效");
});
it("resolves a lost callback response from the receipt without replaying the code", async () => {
  uncertain = true; await open(); await authorize();
  expect(document.getElementById("google-model")).not.toBeNull();
  expect(writes.filter((w) => w.request.url.endsWith("/callback"))).toHaveLength(1);
});
it("uncertain receipt only permits status reads and clears the submitted code", async () => {
  uncertain = true; receiptState = "unknown"; await open(); await authorize();
  expect((document.getElementById("google-callback") as HTMLTextAreaElement).value).toBe("");
  await click("检查授权结果");
  expect(writes.filter((w) => w.request.url.endsWith("/callback"))).toHaveLength(1);
  expect(document.getElementById("google-model")).toBeNull();
});
it("clears callback material and prevents writes after switching the working version", async () => {
  await open(); await click("开始 Google 授权"); await fill("google-callback", "private-code");
  await act(() => store.setConfig({ working: "other", revision: "rev-100" }));
  expect(document.getElementById("google-callback")).toBeNull();
  expect(document.body.textContent).toContain("已停止此接入流程");
  expect(writes).toHaveLength(2);
});
it("cancels the original authorization context without creating a credential", async () => {
  await open(); await click("开始 Google 授权"); await click("取消");
  expect(closed).toHaveBeenCalledTimes(1);
  expect(writes[2].request.url).toContain("/antigravity-authorization/cancel");
  expect(writes[2].request.headers.get("If-Match")).toBe('"rev-3"');
  expect(writes.filter((w) => w.request.url.endsWith("/callback"))).toHaveLength(0);
});

it("closes and clears the callback even when the original revision cannot cancel", async () => {
  await open(); await click("开始 Google 授权"); await fill("google-callback", "one-use-code");
  await act(() => store.setConfig({ revision: "rev-99" })); cancelFails = true;
  await click("取消");
  expect(closed).toHaveBeenCalledTimes(1);
  expect((document.getElementById("google-callback") as HTMLTextAreaElement).value).toBe("");
  expect(writes[2].request.headers.get("If-Match")).toBe('"rev-3"');
  expect(writes.filter((w) => w.request.url.endsWith("/callback"))).toHaveLength(0);
});
