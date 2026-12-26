import { act } from "react";
import { createRoot } from "react-dom/client";
import { expect, it, vi } from "vitest";
import { NumberTicker } from "@/components/motion/number-ticker";
import { RenderBoundary } from "../RenderBoundary";

it("keeps navigation and recovers the page after an update throws", async () => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.stubGlobal("IntersectionObserver", undefined);
  const host = document.createElement("div");
  const root = createRoot(host, { onCaughtError: () => {} });
  let broken = false;
  function Metric() {
    if (broken) throw new Error("test render failure");
    return <NumberTicker value={42} decimals={1} prefix="$" />;
  }
  function view() {
    return <><nav>导航</nav><RenderBoundary><Metric /></RenderBoundary></>;
  }
  try {
    await act(() => root.render(view()));
    expect(host.textContent).toBe("导航$42.0");
    broken = true;
    await act(() => root.render(view()));
    expect(host.querySelector("[role=alert]")?.textContent).toContain("页面显示遇到问题");
    expect(host.querySelector("nav")?.textContent).toBe("导航");
    broken = false;
    await act(() => host.querySelector("button")!.click());
    expect(host.textContent).toBe("导航$42.0");
  } finally {
    await act(() => root.unmount());
    vi.unstubAllGlobals();
  }
});
