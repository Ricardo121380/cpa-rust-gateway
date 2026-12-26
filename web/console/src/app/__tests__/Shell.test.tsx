import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { store } from "@/api/session";
import { useConfigVersions, useGet } from "@/api/hooks";
import { ApiError, NO_CONFIG_VERSION } from "@/api/errors";
import { Shell } from "../Shell";

vi.mock("@/api/hooks", () => ({ useConfigVersions: vi.fn(), useGet: vi.fn(), send: vi.fn(), forkDraft: vi.fn() }));
vi.mock("../pages", () => ({ PAGES: { overview: () => <div>测试页面</div> } }));
vi.mock("../theme", () => ({ useTheme: () => "light", toggleTheme: vi.fn() }));

let host: HTMLDivElement;
let root: Root;
beforeEach(() => {
  (globalThis as typeof globalThis & { IS_REACT_ACT_ENVIRONMENT: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  store.signOut();
  vi.mocked(useConfigVersions).mockReturnValue({ data: [], isPending: false, isSuccess: true } as unknown as ReturnType<typeof useConfigVersions>);
  window.location.hash = "#/overview";
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
});
afterEach(async () => {
  await act(async () => root.unmount());
  host.remove();
});

async function renderShell() {
  await act(async () => root.render(<Shell />));
}

async function openAttention(state: Partial<ReturnType<typeof useGet>>) {
  vi.mocked(useGet).mockReturnValue({ data: [], isPending: false, isError: false, refetch: vi.fn(), ...state } as ReturnType<typeof useGet>);
  await renderShell();
  const trigger = host.querySelector<HTMLButtonElement>("button[aria-haspopup='dialog']")!;
  expect(trigger).not.toBeNull();
  const label = trigger.getAttribute("aria-label");
  await act(async () => trigger.click());
  return { label, body: document.body.textContent ?? "" };
}

describe("runtime attention", () => {
  it.each([
    ["unavailable", new ApiError(503, "management_unavailable", "unavailable")],
    ["no active version", new ApiError(0, NO_CONFIG_VERSION, "no configuration version")],
    ["network failure", new TypeError("Failed to fetch")],
  ])("does not claim healthy targets after %s", async (_, error) => {
    const rendered = await openAttention({ data: undefined, isError: true, error });
    expect(rendered.label).toBe("无法确认目标调度状态");
    expect(rendered.body).not.toContain("所有目标都可调度");
    expect(rendered.body).not.toContain("没有需要处理的目标");
  });

  it("does not turn a failed refresh of cached data into a health claim", async () => {
    const rendered = await openAttention({ data: [], isError: true, error: new TypeError("Failed to fetch") });
    expect(rendered.label).toBe("无法确认目标调度状态");
    expect(rendered.body).not.toContain("所有目标都可调度");
  });

  it("keeps loading distinct from confirmed health", async () => {
    const rendered = await openAttention({ data: undefined, isPending: true });
    expect(rendered.label).toBe("正在读取目标调度状态");
    expect(rendered.body).not.toContain("所有目标都可调度");
  });
});

describe("configuration navigation", () => {
  it.each(["active", "draft"] as const)("keeps version controls out of the %s header", async (status) => {
    const versions = [
      { id: "live", status: "active", revision: "rev-13", description: "Production", created_at_ms: 0 },
      { id: "draft-id", status: "draft", revision: "rev-9", description: "Historical", created_at_ms: 1 },
    ] as const;
    const version = versions[status === "active" ? 0 : 1];
    vi.mocked(useConfigVersions).mockReturnValue({ data: [...versions], isSuccess: true } as ReturnType<typeof useConfigVersions>);
    vi.mocked(useGet).mockReturnValue({ data: [] } as unknown as ReturnType<typeof useGet>);
    store.setConfig({ loaded: true, active: "live", working: version.id, revision: version.revision, workingStatus: status });
    await renderShell();
    expect(useConfigVersions).toHaveBeenCalled();
    const header = host.querySelector("header")!;
    expect(header.querySelector('[aria-label="切换正在查看的配置版本"]')).toBeNull();
    expect(header.textContent).not.toMatch(/生效配置|草稿|rev-|Historical/);
    expect(host.querySelector("nav")?.textContent).toContain("配置版本");
    expect(host.querySelector("main")?.textContent?.includes("正在编辑草稿")).toBe(status === "draft");
  });
});
