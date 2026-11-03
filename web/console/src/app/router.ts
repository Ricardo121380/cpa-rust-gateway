// Hash routing (#/page?filters) so the embedded SPA needs no server-side fallback route,
// and filters survive in the URL for drill-down links between pages.
import { create } from "zustand";

export type Route = { page: string; params: URLSearchParams };

function parse(): Route {
  const raw = location.hash.replace(/^#\/?/, "");
  const [page, query = ""] = raw.split("?");
  return { page: page || "overview", params: new URLSearchParams(query) };
}
const useRouteStore = create<Route>(parse);
addEventListener("hashchange", () => useRouteStore.setState(parse(), true));

export const useRoute = () => useRouteStore();

export function go(page: string, params?: Record<string, string | number | undefined | null>) {
  const q = new URLSearchParams();
  for (const [k, v] of Object.entries(params ?? {})) if (v !== undefined && v !== null && v !== "") q.set(k, String(v));
  const s = q.toString();
  location.hash = `#/${page}${s ? "?" + s : ""}`;
}
/** Replace one query param on the current page without adding a history entry. */
export function setParam(key: string, value: string | null) {
  const { page, params } = useRouteStore.getState();
  const p = new URLSearchParams(params);
  if (value === null || value === "") p.delete(key); else p.set(key, value);
  const s = p.toString();
  history.replaceState(null, "", `#/${page}${s ? "?" + s : ""}`);
  useRouteStore.setState(parse(), true);
}
