import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { useGet } from "@/api/hooks";
import { Requests } from "./Requests";

vi.mock("@/api/hooks", () => ({ useGet: vi.fn(), get: vi.fn() }));
vi.mock("@tanstack/react-query", async (original) => ({
  ...await original<typeof import("@tanstack/react-query")>(),
  useInfiniteQuery: () => ({ data: { pages: [{ items: [] }] }, isPending: false, isError: false, hasNextPage: false }),
}));
vi.mock("@/components/charts", () => ({ LatencyLines: () => null, RequestBars: () => null }));

let summary: Record<string, number | null> | undefined;
beforeEach(() => {
  summary = { requests: 33, attempts: 27, succeeded: 21, failed: 8, cancelled: 4, unknown: 0 };
  vi.mocked(useGet).mockImplementation((_, path) => ({
    data: path === "/admin/requests/summary" ? { summary, series: [] } : { items: [] },
    isPending: false, isError: false,
  }) as ReturnType<typeof useGet>);
});

function attemptTotal() {
  const host = document.createElement("div");
  host.innerHTML = renderToStaticMarkup(<Requests />);
  const labels = [...host.querySelectorAll("div")];
  expect(labels.find((x) => x.textContent === "重试")).toBeUndefined();
  const label = labels.find((x) => x.textContent === "尝试");
  expect(label).toBeDefined();
  return label?.nextElementSibling?.textContent;
}

describe("request attempt total", () => {
  it("shows observed attempts when some requests never reached an upstream", () => {
    expect(attemptTotal()).toBe("27");
  });
  it("preserves a known zero", () => {
    summary = { ...summary, requests: 1, attempts: 0 };
    expect(attemptTotal()).toBe("0");
  });
  it("leaves unavailable totals unknown", () => {
    summary = undefined;
    expect(attemptTotal()).toBe("—");
  });
});
