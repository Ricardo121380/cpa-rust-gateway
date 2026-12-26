import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, expect, it, vi } from "vitest";
import { useGet } from "@/api/hooks";
import { Upstreams } from "./Upstreams";

vi.mock("@/api/hooks", () => ({ useGet: vi.fn(), useDraftMutation: () => ({ isPending: false, mutate: vi.fn() }), ensureDraft: vi.fn(), send: vi.fn() }));

let enabled = true;
beforeEach(() => {
  enabled = true;
  vi.mocked(useGet).mockImplementation((_, path) => ({
    data: path === "/admin/upstreams" ? [{ id: "test-upstream", name: "Test", kind: "openai-compatible", enabled: true, tags: [], egress_policy_id: null }]
      : path === "/admin/endpoints" ? { items: [{ id: "test-endpoint", upstream_id: "test-upstream", enabled: true, models_path: null }] }
      : [{ credential_id: "test-account", enabled, priority: 0, weight: 1, concurrency: 1 }],
    isPending: false, isError: false,
  }) as ReturnType<typeof useGet>);
});

it.each([true, false])("shows binding enabled=%s with explicit edit and unlink actions", (state) => {
  enabled = state;
  const host = document.createElement("div");
  host.innerHTML = renderToStaticMarkup(<Upstreams />);
  expect(host.querySelector('[aria-label="test-account 编辑绑定"]')).not.toBeNull();
  expect(host.querySelector('[aria-label="test-account 解绑"]')).not.toBeNull();
  expect(host.querySelector("tbody tr")?.textContent).toContain(state ? "已启用" : "已停用");
  expect(host.textContent).toContain("解绑保留账号与历史");
});
