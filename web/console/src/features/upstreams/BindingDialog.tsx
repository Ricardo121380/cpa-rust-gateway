import { useRef, useState } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { ensureDraft, send, useDraftMutation, type S } from "@/api/hooks";
import { describeError } from "@/api/errors";
import { store } from "@/api/session";

export function BindingDialog({ binding, remove, onClose }: { binding: S<"Binding">; remove: boolean; onClose: () => void }) {
  const [enabled, setEnabled] = useState(binding.enabled);
  const [priority, setPriority] = useState(String(binding.priority));
  const [weight, setWeight] = useState(String(binding.weight));
  const [concurrency, setConcurrency] = useState(String(binding.concurrency));
  const context = useRef({ ...store.get().config });
  const mutation = useDraftMutation(async () => {
    const current = store.get().config;
    if (current.working !== context.current.working) throw new Error("配置已切换，请关闭后重新打开");
    if (context.current.workingStatus !== "draft") {
      if (context.current.working !== current.active) throw new Error("请先选择生效配置或草稿");
      const draft = await ensureDraft();
      const forked = store.get().config;
      if (forked.working !== draft) throw new Error("配置已切换，请重新打开");
      context.current = { ...forked };
    }
    const { working: draft, revision } = context.current;
    if (!draft || !revision) throw new Error("配置状态缺失，请重新打开");
    await send(remove ? "DELETE" : "PATCH", "/admin/endpoints/{endpoint_id}/credential-bindings/{credential_id}", {
      path: { endpoint_id: binding.endpoint_id, credential_id: binding.credential_id },
      headers: { "X-Config-Version": draft, "If-Match": `"${revision.replaceAll('"', "")}"` },
      ...(remove ? {} : { body: { credential_id: binding.credential_id, enabled, priority: Number(priority), weight: Number(weight), concurrency: Number(concurrency) } }),
    });
  }, { invalidate: [["bindings", binding.endpoint_id], ["compatible-egress"]], success: remove ? "已从草稿解绑，账号与历史保留" : "绑定设置已写入草稿" });
  return <Dialog open onOpenChange={(open) => !open && !mutation.isPending && onClose()}>
    <DialogContent className="sm:max-w-[440px]">
      <DialogHeader><DialogTitle>{remove ? "解除凭据绑定" : "编辑凭据绑定"}</DialogTitle>
        <DialogDescription className="break-all">{binding.credential_id} → {binding.endpoint_id}。修改写入草稿，发布后生效。</DialogDescription></DialogHeader>
      <form onSubmit={(event) => { event.preventDefault(); mutation.mutate(undefined, { onSuccess: onClose }); }}>
        {remove ? <p className="mb-5 text-sm text-muted-foreground">将移除此端点与账号的绑定及专属出口配置。账号凭据、其他绑定、请求和账单历史保留。重新绑定后才能通过此端点使用该账号。</p> :
          <fieldset disabled={mutation.isPending} className="mb-5 grid gap-4">
            <Label className="flex items-center justify-between">启用绑定<Switch aria-label="启用绑定" checked={enabled} onCheckedChange={setEnabled} /></Label>
            <div><Label htmlFor="binding-priority">优先级（数值越小越优先）</Label><Input id="binding-priority" type="number" min={0} max={Number.MAX_SAFE_INTEGER} step={1} required value={priority} onChange={(e) => setPriority(e.target.value)} /></div>
            <div><Label htmlFor="binding-weight">权重</Label><Input id="binding-weight" type="number" min={1} max={10000} step={1} required value={weight} onChange={(e) => setWeight(e.target.value)} /></div>
            <div><Label htmlFor="binding-concurrency">并发数</Label><Input id="binding-concurrency" type="number" min={1} max={100000} step={1} required value={concurrency} onChange={(e) => setConcurrency(e.target.value)} /><p className="mt-1 text-xs text-muted-foreground">发布时会校验网关总并发容量。</p></div>
          </fieldset>}
        {mutation.error && <p role="alert" className="mb-3 text-sm text-destructive">{describeError(mutation.error).title}</p>}
        <DialogFooter><Button type="button" variant="outline" disabled={mutation.isPending} onClick={onClose}>取消</Button><Button type="submit" variant={remove ? "destructive" : "default"} disabled={mutation.isPending}>{mutation.isPending ? "正在保存…" : remove ? "确认解绑" : "保存到草稿"}</Button></DialogFooter>
      </form>
    </DialogContent>
  </Dialog>;
}
