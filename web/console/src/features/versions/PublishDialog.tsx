import { useEffect, useState } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { AlertTriangle, Send } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { get, refreshConfigContext, send, validateVersion, type S } from "@/api/hooks";
import { ApiError, describeError } from "@/api/errors";
import { useConfigContext } from "@/api/session";
import { toast } from "@/app/toast";
import { KV, Mono, Tonal } from "@/components/kit";
import { ConfigurationDiff, useConfigurationDiff } from "./ConfigurationDiff";

/** Use the existing lifecycle precondition when a version ID cannot travel in an ASCII header. */
async function baselineHeader(base: string | null): Promise<Record<string, string>> {
  const value = JSON.stringify(base);
  if (/^[ -~]{1,512}$/.test(value)) return { "X-Expected-Active-Version": value };

  // Capture the event first. A publication between either read and the write then conflicts.
  const events = await get<S<"AuditEvent">[]>("/admin/audit-events");
  const versions = await get<S<"ConfigVersion">[]>("/admin/config-versions");
  if ((versions.find((v) => v.status === "active")?.id ?? null) !== base) {
    throw new Error("生效版本已变化，请重新比较后发布。");
  }
  const epoch = events.reduce((last, event) => event.action === "config_published" || event.action === "config_rolled_back"
    ? Math.max(last, event.id) : last, 0);
  return { "X-Expected-Lifecycle-Event": String(epoch) };
}

/** Validate first, show the diff against the active graph, then publish atomically. */
export function PublishDialog({ version, onClose }: { version: S<"ConfigVersion">; onClose: () => void }) {
  const ctx = useConfigContext();
  const qc = useQueryClient();
  const [busy, setBusy] = useState(false);
  const revision = ctx.working === version.id && ctx.workingStatus === "draft" ? ctx.revision : null;
  useEffect(() => { refreshConfigContext().catch(() => undefined); }, [version.id]);
  const validation = useQuery({ queryKey: ["validate", version.id, revision], enabled: !!revision, queryFn: () => validateVersion(version.id) });
  const diff = useConfigurationDiff(version.id, revision, ctx.active);
  const valid = validation.data?.valid;
  const ready = ctx.loaded && !!revision && validation.isSuccess && valid && !validation.isFetching
    && (!ctx.active || (diff.isSuccess && !diff.hasNextPage && !diff.isFetching));

  async function publish() {
    if (!ready || !revision) return;
    setBusy(true);
    try {
      const p = await send<S<"Publication">>("POST", "/admin/config-versions/{config_version_id}/publish", { path: { config_version_id: version.id }, headers: { "If-Match": `"${revision}"`, ...await baselineHeader(ctx.active) } });
      toast({ title: `已发布 ${p.active_config_version_id}`, description: p.replaced_config_version_id ? `替换了 ${p.replaced_config_version_id}，进行中的请求继续使用旧路由快照` : undefined, status: "success" });
      await refreshConfigContext();
      qc.invalidateQueries();
      onClose();
    } catch (e) { const d = describeError(e); toast({ title: d.title, description: d.detail, status: "error", duration: 7000 }); } finally { setBusy(false); }
  }

  return (
    <Dialog open onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="sm:max-w-[560px]">
        <DialogHeader><DialogTitle>发布 {version.id}</DialogTitle><DialogDescription>{ctx.active ? <>原子替换当前生效版本 <Mono>{ctx.active}</Mono>，路由快照会重新编译。</> : "这是网关的第一个生效版本，发布后路由快照按它编译。"}</DialogDescription></DialogHeader>
        <KV rows={[["描述", version.description || "—"], ["修订号", <Mono>{revision}</Mono>], ["验证", validation.isPending ? <span className="t-shimmer text-xs" data-text="正在验证…">正在验证…</span> : validation.isError ? <Tonal tone="bad">{describeError(validation.error).title}</Tonal> : valid ? <Tonal tone="ok">通过</Tonal> : <Tonal tone="bad">未通过</Tonal>]]} />
        {validation.data && !valid && <div className="flex gap-2.5 rounded-lg p-3 text-sm" style={{ background: "color-mix(in srgb, var(--bad) 10%, transparent)" }}><AlertTriangle className="mt-0.5 size-4 shrink-0" style={{ color: "var(--bad)" }} /><div><b>验证未通过，不能发布</b><ul className="mt-1 text-xs text-muted-foreground">{validation.data.error_codes?.map((c) => <li key={c}>{describeError(new ApiError(409, c, c)).title} <Mono>{c}</Mono></li>)}</ul></div></div>}
        <div>
          <h4 className="mb-2 text-xs font-semibold text-muted-foreground">{ctx.active ? `相对 ${ctx.active} 的变更` : "变更"}</h4>
          {ctx.active ? <ConfigurationDiff query={diff} /> : <p className="p-3 text-xs text-muted-foreground">没有生效版本可比较，草稿里的全部资源都会随发布生效。</p>}
        </div>
        <DialogFooter><Button variant="outline" onClick={onClose}>取消</Button><Button loading={busy} disabled={!ready} onClick={publish}><Send />{busy ? "正在发布…" : "发布"}</Button></DialogFooter>
      </DialogContent>
    </Dialog>
  );
}
