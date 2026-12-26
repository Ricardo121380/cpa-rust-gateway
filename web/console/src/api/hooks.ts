// React Query bindings for the management API. Query keys include the configuration version the read
// targets, so switching between the active graph and a draft never shows the other graph's cached data.
import { useMutation, useQuery, useQueryClient, type QueryKey } from "@tanstack/react-query";
import type { components, paths } from "./schema";
import { api, readTarget, unwrap } from "./client";
import { store, useConfigContext } from "./session";
import { toast } from "@/app/toast";
import { ApiError, describeError, isConflict, NO_CONFIG_VERSION } from "./errors";
import { OPS } from "./ops.gen";

export type S<K extends keyof components["schemas"]> = components["schemas"][K];
type GetPath = { [P in keyof paths]: paths[P] extends { get: object } ? P : never }[keyof paths];

/** Scoped reads send the same version selected for their cache key, including on retries. */
export async function get<T>(path: GetPath, params?: { path?: Record<string, string>; query?: Record<string, unknown>; version?: string | null }) {
  const header = await readHeaders(path, params?.version);
  const query = params?.query ? Object.fromEntries(Object.entries(params.query).filter(([, v]) => v !== undefined && v !== null && v !== "")) : undefined;
  return unwrap<T>(api.GET(path as never, { params: { path: params?.path, query, header } } as never) as never);
}

async function readHeaders(path: GetPath, pinned?: string | null) {
  const rule = OPS[`GET ${path}`]?.cv;
  if (!rule) return;
  if (rule === 2 && pinned === undefined) await store.whenConfigLoaded();
  const target = pinned === undefined ? readTarget(path, store.get().config) : pinned;
  if (rule === 2 && !target) throw new ApiError(0, NO_CONFIG_VERSION, "no configuration version");
  return target ? { "X-Config-Version": target } : undefined;
}

/** Plain-text GET (Prometheus exposition). */
export async function getText(path: GetPath) {
  return unwrap<string>(api.GET(path as never, { params: { header: await readHeaders(path) }, parseAs: "text" } as never) as never);
}
export function send<T>(method: "POST" | "PUT" | "PATCH" | "DELETE", path: keyof paths, opts?: { path?: Record<string, string>; query?: Record<string, unknown>; body?: unknown; headers?: Record<string, string> }) {
  const call = { POST: api.POST, PUT: api.PUT, PATCH: api.PATCH, DELETE: api.DELETE }[method] as unknown as (p: string, init: unknown) => Promise<never>;
  return unwrap<T>(call(path as string, { params: { path: opts?.path, query: opts?.query, header: opts?.headers }, body: opts?.body }));
}

export function useVersionKey() { const c = useConfigContext(); return c.working ?? c.active; }

/** The contract caps list pages at 100 items. */
export const PAGE_MAX = 100;
type Paged = { items: unknown[]; next_cursor?: string | null };
/**
 * Follows `next_cursor` for aggregate views that need the whole window, at most `maxPages` pages.
 * Page-level fields come from the first page; `truncated` is true when more pages were left unread.
 */
export async function getAll<T extends Paged>(path: GetPath, params?: Parameters<typeof get>[1], maxPages = 20): Promise<T & { truncated: boolean }> {
  let first: T | undefined;
  const items: unknown[] = [];
  let cursor: string | null | undefined;
  for (let i = 0; i < maxPages; i++) {
    const page = await get<T>(path, { ...params, query: { ...params?.query, limit: PAGE_MAX, cursor: cursor ?? undefined } });
    first ??= page;
    items.push(...page.items);
    cursor = page.next_cursor;
    if (!cursor) return { ...first, items, next_cursor: null, truncated: false };
  }
  return { ...first!, items, next_cursor: cursor, truncated: true };
}

export function useGet<T>(key: QueryKey, path: GetPath, params?: Parameters<typeof get>[1], opts?: { enabled?: boolean; refetchInterval?: number; graph?: boolean; all?: boolean }) {
  const config = useConfigContext();
  const version = readTarget(path, config);
  const scoped = !!OPS[`GET ${path}`]?.cv;
  const readParams = scoped ? { ...params, version } : params;
  return useQuery<T>({
    queryKey: opts?.graph === false && !scoped ? key : [...key, version],
    meta: { followsWorkingVersion: opts?.graph !== false },
    queryFn: () => (opts?.all ? (getAll(path, readParams) as Promise<T>) : get<T>(path, readParams)),
    enabled: (opts?.enabled ?? true) && (!scoped || !!version || config.loaded),
    refetchInterval: opts?.refetchInterval,
  });
}

/**
 * Mutation against the working draft. On success it invalidates the given keys; on 409 it re-reads the
 * version (new revision) and tells the operator what happened instead of retrying silently.
 */
export function useDraftMutation<V>(fn: (v: V) => Promise<unknown>, opts: { invalidate: QueryKey[]; success?: string | ((v: V) => string) }) {
  const qc = useQueryClient();
  return useMutation({
    mutationFn: fn,
    onSuccess: (_d, v) => {
      opts.invalidate.forEach((k) => qc.invalidateQueries({ queryKey: k }));
      qc.invalidateQueries({ queryKey: ["config-versions"] });
      if (opts.success) toast({ title: typeof opts.success === "function" ? opts.success(v) : opts.success, status: "success" });
    },
    onError: async (e) => {
      const d = describeError(e);
      toast({ title: d.title, description: d.detail, status: "error", duration: 6000 });
      if (!isConflict(e)) return;
      // Someone else changed the graph: re-read both the revision and the resources this write was about,
      // so the operator decides on what is there now rather than on the stale row they clicked.
      await refreshConfigContext();
      opts.invalidate.forEach((k) => qc.invalidateQueries({ queryKey: k }));
      qc.invalidateQueries({ queryKey: ["config-versions"] });
    },
  });
}

/* ---------------- configuration version context ---------------- */
export async function refreshConfigContext() {
  let list: S<"ConfigVersion">[];
  // Even a failed read settles the context, so version-scoped reads report instead of waiting forever.
  try { list = await get<S<"ConfigVersion">[]>("/admin/config-versions"); } catch (e) { store.setConfig({ loaded: true }); throw e; }
  const active = list.find((v) => v.status === "active") ?? null;
  const { config } = store.get();
  const drafts = list.filter((v) => v.status === "draft").sort((a, b) => b.created_at_ms - a.created_at_ms);
  const keep = config.working ? list.find((v) => v.id === config.working && v.status !== "archived") : undefined;
  const working = keep ?? active ?? drafts[0];
  store.setConfig({ active: active?.id ?? null, working: working?.id ?? null, workingStatus: working?.status ?? null, revision: working?.revision ?? null, loaded: true });
  return list;
}
/**
 * The contract answers validation with `Validation{valid,error_codes}`, but the gateway reports an invalid
 * graph as `409 management_lifecycle_conflict` without reasons (CR-CONSOLE-VALIDATE-RESULT-001).
 * Both shapes become a Validation here so every caller renders "not valid" rather than a request error.
 */
export async function validateVersion(id: string): Promise<S<"Validation">> {
  try { return await send<S<"Validation">>("POST", "/admin/config-versions/{config_version_id}/validate", { path: { config_version_id: id } }); }
  catch (e) { if (e instanceof ApiError && e.code === "management_lifecycle_conflict") return { valid: false, error_codes: [e.code] }; throw e; }
}
export function useConfigVersions() {
  return useQuery({ queryKey: ["config-versions"], queryFn: refreshConfigContext });
}
export function selectWorking(v: S<"ConfigVersion">) {
  store.setConfig({ working: v.id, workingStatus: v.status, revision: v.revision });
}
export async function forkDraft(from: string, description: string) {
  const opening = store.get();
  const unchanged = () => store.get().session === opening.session && store.get().config.working === opening.config.working;
  const id = `draft-${new Date().toISOString().replace(/[-:TZ.]/g, "").slice(0, 14)}`;
  // Fork is a write against the *source* version: its X-Config-Version and If-Match name the source.
  const src = (await get<S<"ConfigVersion">[]>("/admin/config-versions")).find((v) => v.id === from);
  if (!src) throw new Error(`找不到配置版本 ${from}`);
  if (!unchanged()) throw new Error("配置已切换，已停止创建草稿");
  const v = await send<S<"ConfigVersion">>("POST", "/admin/config-versions/{config_version_id}/fork", { path: { config_version_id: from }, body: { id, description }, headers: { "X-Config-Version": from, "If-Match": `"${src.revision.replace(/"/g, "")}"` } });
  if (!unchanged()) throw new Error(`配置已切换，草稿 ${v.id} 已创建；未继续修改`);
  selectWorking(v);
  return v;
}

/** Ensure writes target a draft: returns the draft id, forking from the active graph when needed. */
export async function ensureDraft() {
  const { config } = store.get();
  if (config.workingStatus === "draft" && config.working) return config.working;
  if (!config.active) throw new Error("没有生效的配置版本");
  const v = await forkDraft(config.active, "控制台编辑");
  toast({ title: `已从 ${config.active} 创建草稿 ${v.id}`, description: "后续修改都写入这个草稿，发布前不影响线上。", status: "info" });
  return v.id;
}

/** Runtime actions (recovery probes, cool-downs, quota resets) act on the live graph, not on a draft. */
export function runtimeHeaders(): Record<string, string> {
  const { config } = store.get();
  return config.active ? { "X-Config-Version": config.active } : {};
}
