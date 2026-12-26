import { act } from "react";
import { createRoot } from "react-dom/client";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { expect, it, vi } from "vitest";
import { useGet } from "../hooks";
import { store } from "../session";
import { useTransport } from "../client";

it("drops the previous draft's upstreams while the newly selected draft is loading", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const client = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity, retry: false } } });
  client.setQueryData(["upstreams", "draft-a"], ["upstream-a"]);
  store.setConfig({ working: "draft-a", loaded: true });
  let finish!: (response: Response) => void;
  useTransport(() => new Promise<Response>((resolve) => { finish = resolve; }));
  const host = document.createElement("div");
  const root = createRoot(host);
  function Upstreams() {
    const q = useGet<string[]>(["upstreams"], "/admin/upstreams");
    return <span>{q.isPending ? "pending" : q.data?.join(",")}</span>;
  }
  try {
    await act(() => root.render(<QueryClientProvider client={client}><Upstreams /></QueryClientProvider>));
    expect(host.textContent).toBe("upstream-a");
    await act(() => store.setConfig({ working: "draft-b" }));
    expect(host.textContent).toBe("pending");
    finish(Response.json(["upstream-b"]));
    await act(async () => { await vi.waitFor(() => expect(client.getQueryData(["upstreams", "draft-b"])).toEqual(["upstream-b"])); });
    expect(host.textContent).toBe("upstream-b");
  } finally {
    await act(() => root.unmount());
    client.clear();
    store.signOut();
    useTransport(fetch);
    vi.unstubAllGlobals();
  }
});

it("sends a refetch to the version named by its cache key even during a switch", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  const client = new QueryClient({ defaultOptions: { queries: { staleTime: Infinity, retry: false } } });
  client.setQueryData(["upstreams", "draft-a"], ["initial"]);
  store.setConfig({ working: "draft-a", loaded: true });
  useTransport(async (input) => Response.json([(input as Request).headers.get("X-Config-Version")]));
  const root = createRoot(document.createElement("div"));
  function Upstreams() { useGet<string[]>(["upstreams"], "/admin/upstreams"); return null; }
  try {
    await act(() => root.render(<QueryClientProvider client={client}><Upstreams /></QueryClientProvider>));
    await act(async () => {
      const oldRead = client.refetchQueries({ queryKey: ["upstreams", "draft-a"], exact: true });
      store.setConfig({ working: "draft-b" });
      await oldRead;
    });
    expect(client.getQueryData(["upstreams", "draft-a"])).toEqual(["draft-a"]);
  } finally {
    await act(() => root.unmount());
    client.clear();
    store.signOut();
    useTransport(fetch);
    vi.unstubAllGlobals();
  }
});
