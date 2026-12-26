import { renderToStaticMarkup } from "react-dom/server";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { useConfigVersions, useGet } from "@/api/hooks";
import { Overview } from "./Overview";

vi.mock("@/api/hooks", () => ({ useGet: vi.fn(), useConfigVersions: vi.fn() }));
vi.mock("@/features/accounts/quota", () => ({ useQuotas: () => [], tightest: () => null, QuotaWindows: () => null }));
vi.mock("@/components/charts", () => ({ ActivityGrid: () => null, HBars: () => null, HealthGrid: () => null, RampLegend: () => null, Spark: () => null }));
vi.mock("@/components/motion/number-ticker", () => ({
  NumberTicker: ({ value, decimals = 0, prefix = "", suffix = "" }: { value: number; decimals?: number; prefix?: string; suffix?: string }) => <span>{prefix}{value.toFixed(decimals)}{suffix}</span>,
}));

let summary: Record<string, number | null> | undefined;
beforeEach(() => {
  vi.clearAllMocks();
  vi.mocked(useConfigVersions).mockReturnValue({ data: [{ id: "live" }], isPending: false, isError: false } as ReturnType<typeof useConfigVersions>);
  summary = { requests: 33, attempts: 27, succeeded: 21, failed: 8, cancelled: 4, unknown: 0, success_rate: 21 / 33 };
  vi.mocked(useGet).mockImplementation((_, path) => ({
    data: path === "/admin/requests/summary" ? { summary, items: [], series: [] } : path === "/admin/runtime/availability" ? [] : { items: [], summary: {} },
    isPending: false, isError: false,
  }) as ReturnType<typeof useGet>);
});

function attemptsTile() {
  const host = document.createElement("div");
  host.innerHTML = renderToStaticMarkup(<Overview />);
  expect(host.querySelector('section[aria-label="重试率"]')).toBeNull();
  const tile = host.querySelector('section[aria-label="平均尝试次数"]');
  expect(tile).not.toBeNull();
  return tile!.textContent;
}

describe("overview attempt accounting", () => {
  it("represents requests that never reached an upstream without a negative retry percentage", () => {
    expect(attemptsTile()).toContain("0.82次");
  });
  it("includes additional attempts without claiming their request distribution is known", () => {
    summary = { ...summary, requests: 2, attempts: 5 };
    expect(attemptsTile()).toContain("2.50次");
  });
  it("preserves a known zero when requests had no attempt", () => {
    summary = { ...summary, requests: 1, attempts: 0 };
    expect(attemptsTile()).toContain("0.00次");
  });
  it("leaves an empty or unavailable denominator unknown", () => {
    summary = { ...summary, requests: 0, attempts: 0 };
    expect(attemptsTile()).toContain("—");
    summary = undefined;
    expect(attemptsTile()).toContain("—");
  });
});

it("offers the first configuration without requesting metrics for a fresh installation", () => {
  vi.mocked(useConfigVersions).mockReturnValue({ data: [], isPending: false, isError: false } as unknown as ReturnType<typeof useConfigVersions>);
  const html = renderToStaticMarkup(<QueryClientProvider client={new QueryClient()}><Overview /></QueryClientProvider>);
  expect(html).toContain("创建第一个配置版本");
  expect(html).not.toContain("请求总数");
  expect(useGet).not.toHaveBeenCalled();
});
