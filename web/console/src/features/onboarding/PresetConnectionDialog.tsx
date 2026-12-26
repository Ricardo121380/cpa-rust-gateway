import { useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { ensureDraft, refreshConfigContext, send, useGet, type S } from "@/api/hooks";
import { store } from "@/api/session";
import { ApiError, describeError } from "@/api/errors";
import { go } from "@/app/router";
import { Q } from "@/components/kit";

const selectClass = "h-10 w-full rounded-lg border bg-background px-3 text-sm";
const protocolName: Record<string, string> = { chat: "Chat Completions", responses: "Responses", messages: "Anthropic Messages", gemini: "Gemini 原生 API" };

/** URLs and protocol availability come from the backend; the browser never guesses either. */
export function PresetConnectionDialog({ onClose }: { onClose: () => void }) {
  const qc = useQueryClient();
  const catalog = useGet<S<"ChannelPreset">[]>(["channel-presets"], "/admin/channel-presets", undefined, { graph: false });
  const groups = useGet<S<"AccessGroup">[]>(["access-groups"], "/admin/access-groups");
  const [presetId, setPresetId] = useState("");
  const [protocol, setProtocol] = useState("");
  const [name, setName] = useState("");
  const [secret, setSecret] = useState("");
  const [model, setModel] = useState("");
  const [publicName, setPublicName] = useState("");
  const [group, setGroup] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [receipt, setReceipt] = useState<{ version: string; value: S<"PresetConnectionReceipt"> } | null>(null);
  const preset = catalog.data?.find((p) => p.id === presetId);
  const endpoint = preset?.endpoints.find((e) => e.id === protocol);
  function selectPreset(id: string) {
    const next = catalog.data?.find((p) => p.id === id);
    setPresetId(id); setProtocol(next?.endpoints[0]?.id ?? ""); setName(next?.name ?? "");
    setSecret(""); setModel(""); setPublicName(""); setError(null);
  }
  async function connect() {
    if (!endpoint || !preset || busy) return;
    setBusy(true); setError(null);
    try {
      const version = await ensureDraft();
      const revision = store.get().config.revision;
      if (!revision || store.get().config.working !== version) throw new Error("配置已变化，请重新打开接入表单");
      const value = await send<S<"PresetConnectionReceipt">>("POST", "/admin/channel-presets/{preset_id}/connections", {
        path: { preset_id: preset.id }, headers: { "X-Config-Version": version, "If-Match": revision },
        body: { id: `connection-${crypto.randomUUID()}`, name: name.trim(), endpoint: endpoint.id, api_key: secret,
          upstream_model: model.trim(), public_model_name: publicName.trim() || model.trim(), access_group_id: group || null },
      });
      setSecret(""); setReceipt({ version, value }); qc.invalidateQueries();
    } catch (e) {
      setError(describeError(e).title);
      if (e instanceof ApiError && e.code === "management_revision_conflict") {
        try {
          await refreshConfigContext();
          await qc.invalidateQueries({ queryKey: ["access-groups"] });
          setError("草稿已被修改，已读取最新版本。请核对权限组后重新保存。");
        } catch { setError("草稿已被修改，但最新版本读取失败。请刷新配置后重试。"); }
      }
    }
    finally { setBusy(false); }
  }
  const close = () => { if (!busy) { setSecret(""); onClose(); } };
  return (
    <Dialog open onOpenChange={(open) => !open && close()}>
      <DialogContent className="max-h-[90dvh] overflow-y-auto sm:max-w-[560px]" onInteractOutside={(e) => busy && e.preventDefault()} onEscapeKeyDown={(e) => busy && e.preventDefault()}>
        <DialogHeader><DialogTitle>{receipt ? "渠道已加入草稿" : "添加 API 渠道"}</DialogTitle>
          <DialogDescription>{receipt ? "凭据、绑定、模型和权限已一起保存。审阅并发布后，新渠道才会接受客户端请求。" : "选择厂商和套餐，填写凭据与模型。配置会一次保存到草稿，密钥加密存储。"}</DialogDescription>
        </DialogHeader>
        {receipt ? <div className="space-y-4 text-sm">
          <p><b>{name}</b> · {publicName.trim() || model}</p>
          <p className="text-muted-foreground">下一步审阅并发布配置，然后在访问控制中为所选权限组签发或使用已有 Key，完成目标模型的调用验证。</p>
          <DialogFooter><Button variant="outline" onClick={() => { close(); go("access", { group: receipt.value.access_group_id }); }}>访问控制</Button>
            <Button onClick={() => { close(); go("versions", { v: receipt.version, publish: receipt.version }); }}>审阅与发布</Button></DialogFooter>
        </div> : <Q q={catalog} what="厂商目录">{(items) => <form className="space-y-4" onSubmit={(e) => { e.preventDefault(); void connect(); }}>
          <div className="space-y-1.5"><Label htmlFor="preset-supplier">厂商与套餐</Label>
            <select id="preset-supplier" className={selectClass} value={presetId} onChange={(e) => selectPreset(e.target.value)} disabled={busy} required>
              <option value="">选择厂商</option>{items.map((p) => <option key={p.id} value={p.id} disabled={!!p.unavailable_reason}>{p.name}{p.unavailable_reason ? "（适配中）" : ""}</option>)}
            </select>
            {preset && <p className="text-xs text-muted-foreground">{preset.note}</p>}
          </div>
          {preset && <>
            <div className="grid grid-cols-2 gap-3">
              <div className="space-y-1.5"><Label htmlFor="preset-name">渠道名称</Label><Input id="preset-name" value={name} onChange={(e) => setName(e.target.value)} maxLength={256} disabled={busy} required /></div>
              <div className="space-y-1.5"><Label htmlFor="preset-protocol">上游协议</Label><select id="preset-protocol" className={selectClass} value={protocol} onChange={(e) => setProtocol(e.target.value)} disabled={busy}>{preset.endpoints.map((e) => <option key={e.id} value={e.id}>{protocolName[e.id] ?? e.id}</option>)}</select></div>
            </div>
            {endpoint && <p className="break-all text-xs text-muted-foreground">请求地址：{endpoint.base_url}{endpoint.inference_path}</p>}
            <div className="space-y-1.5"><Label htmlFor="preset-key">API Key</Label><Input id="preset-key" type="password" autoComplete="new-password" spellCheck={false} value={secret} onChange={(e) => setSecret(e.target.value)} disabled={busy} required maxLength={65536} /></div>
            <div className="grid grid-cols-2 gap-3">
              <div className="space-y-1.5"><Label htmlFor="preset-model">上游模型</Label><Input id="preset-model" value={model} onChange={(e) => setModel(e.target.value)} placeholder="填写账号可用的模型 ID" maxLength={256} disabled={busy} required /></div>
              <div className="space-y-1.5"><Label htmlFor="preset-public-model">公开模型名称</Label><Input id="preset-public-model" value={publicName} onChange={(e) => setPublicName(e.target.value)} placeholder={model || "默认与上游模型相同"} maxLength={256} disabled={busy} /></div>
            </div>
            <div className="space-y-1.5"><Label htmlFor="preset-group">访问权限</Label><select id="preset-group" className={selectClass} value={group} onChange={(e) => setGroup(e.target.value)} disabled={busy || groups.isPending}>
              <option value="">新建独立权限组</option>{groups.data?.filter((g) => g.status === "active").map((g) => <option key={g.id} value={g.id}>{g.name}</option>)}
            </select>{groups.isError && <p className="text-xs text-muted-foreground">现有权限组读取失败；仍可创建独立权限组。</p>}</div>
            <p className="text-xs text-muted-foreground">预设提供参考地址，模型、套餐权限及工具能力仍需实际调用确认。不会自动发布或签发客户端 Key。</p>
          </>}
          {error && <p role="alert" className="text-sm text-destructive">{error}</p>}
          <DialogFooter><Button type="button" variant="outline" onClick={close} disabled={busy}>取消</Button><Button type="submit" loading={busy} disabled={!endpoint || !secret || !name.trim() || !model.trim() || busy}>{busy ? "正在保存…" : "保存完整接入配置"}</Button></DialogFooter>
        </form>}</Q>}
      </DialogContent>
    </Dialog>
  );
}
