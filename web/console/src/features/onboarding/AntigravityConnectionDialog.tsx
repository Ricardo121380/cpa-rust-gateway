import { useEffect, useRef, useState } from "react";
import { useQueryClient } from "@tanstack/react-query";
import { ExternalLink } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Dialog, DialogContent, DialogDescription, DialogFooter, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Textarea } from "@/components/ui/textarea";
import { ensureDraft, get, send, useGet, type S } from "@/api/hooks";
import { store, useConfigContext, useSession, type Session } from "@/api/session";
import { describeError } from "@/api/errors";
import { toast } from "@/app/toast";
import { go } from "@/app/router";

type Context = { version: string; revision: string; upstream: string; endpoint: string; credential: string; session: Session };
const selectClass = "h-10 w-full rounded-lg border bg-background px-3 text-sm";
/** A code is submitted once. Ambiguous responses use a secret-free receipt, never a code replay. */
export function AntigravityConnectionDialog({ onClose, reauth }: { onClose: () => void; reauth?: { upstream: string; credential: string } }) {
  const qc = useQueryClient();
  const session = useSession();
  const config = useConfigContext();
  const context = useRef<Context | null>(null);
  const [step, setStep] = useState<"start" | "authorize" | "model" | "done">("start");
  const [operation, setOperation] = useState<S<"OAuthOperation"> | null>(null);
  const [callback, setCallback] = useState("");
  const [submitted, setSubmitted] = useState(false);
  const [busy, setBusy] = useState(false);
  const [stale, setStale] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [model, setModel] = useState("");
  const [publicName, setPublicName] = useState("");
  const [name, setName] = useState("Antigravity");
  const [group, setGroup] = useState("");
  const [receipt, setReceipt] = useState<S<"PresetConnectionReceipt"> | null>(null);
  const groups = useGet<S<"AccessGroup">[]>(["access-groups"], "/admin/access-groups", undefined, { enabled: step === "model" });
  useEffect(() => {
    const c = context.current;
    if (c && (session !== c.session || config.working !== c.version || config.workingStatus !== "draft")) {
      setCallback(""); setOperation(null); setStale(true); setError("登录或配置已改变，已停止此接入流程。请重新打开。");
    }
  }, [session, config.working, config.workingStatus]);
  function current() {
    const c = context.current;
    const now = store.get();
    if (!c || now.session !== c.session || now.config.working !== c.version || now.config.workingStatus !== "draft") throw new Error("接入上下文已改变，请重新打开");
    return c;
  }
  const headers = (c: Context) => ({ "X-Config-Version": c.version, "If-Match": `"${c.revision.replace(/"/g, "")}"` });
  async function run(action: () => Promise<void>) {
    if (busy) return;
    setBusy(true); setError(null);
    try { await action(); } catch (e) { setError(describeError(e).title); } finally { setBusy(false); }
  }
  async function start() {
    const opening = store.get().session;
    const version = await ensureDraft();
    if (store.get().session !== opening || store.get().config.working !== version) throw new Error("登录或配置已改变");
    const rev = store.get().config.revision;
    if (!rev) throw new Error("无法读取草稿版本");
    let upstream = reauth?.upstream ?? ""; let endpoint = "";
    if (!reauth) {
      const target = await send<S<"KimiPreparedTarget">>("POST", "/admin/account-channels/antigravity/prepare-target", { headers: { "X-Config-Version": version, "If-Match": `"${rev.replace(/"/g, "")}"` } });
      upstream = target.upstream_id; endpoint = target.endpoint_id;
    }
    if (store.get().session !== opening || store.get().config.working !== version) throw new Error("配置已改变，未继续授权");
    const c: Context = { version, revision: store.get().config.revision ?? rev, upstream, endpoint,
      credential: reauth?.credential ?? `google-${crypto.randomUUID()}`, session: opening };
    context.current = c;
    const op = await send<S<"OAuthOperation">>("POST", "/admin/upstreams/{upstream_id}/antigravity-authorization/start", {
      path: { upstream_id: c.upstream }, headers: headers(c), body: { id: c.credential, replace_existing: !!reauth },
    });
    current();
    if (!op.session_id || !op.authorization_url || new URL(op.authorization_url).origin !== "https://accounts.google.com") throw new Error("授权入口不可用");
    setOperation(op); setSubmitted(false); setStep("authorize");
  }
  async function readReceipt() {
    const c = current();
    if (!operation?.session_id) throw new Error("缺少授权回执，请重新开始");
    const result = await get<S<"AccountAuthorizationReceipt">>("/admin/account-authorization/{session_id}", { path: { session_id: operation.session_id }, version: c.version });
    current();
    if (result.channel !== "antigravity" || result.config_version !== c.version || result.upstream_id !== c.upstream || result.started_revision.replace(/"/g, "") !== c.revision.replace(/"/g, "")) throw new Error("授权回执与当前操作不一致");
    if (result.state !== "completed") throw new Error(`授权结果：${result.state}。可再次检查；若已结束，请关闭后重新授权。`);
    context.current = { ...c, credential: result.credential_id, revision: result.revision };
    setOperation(null); setCallback(""); setStep(reauth ? "done" : "model");
    void qc.invalidateQueries();
  }
  async function complete() {
    const c = current();
    const url = new URL(callback.trim());
    if (url.origin !== "http://localhost:51121" || url.pathname !== "/oauth-callback" || !url.searchParams.get("state") || !(url.searchParams.get("code") || url.searchParams.get("error"))) throw new Error("请粘贴 Google 返回的完整 localhost:51121/oauth-callback 地址，包含 code 和 state");
    const input = callback.trim(); setCallback(""); setSubmitted(true);
    try {
      await send<S<"Credential">>("POST", "/admin/upstreams/{upstream_id}/antigravity-authorization/callback", {
        path: { upstream_id: c.upstream }, headers: headers(c), body: { id: c.credential, replace_existing: !!reauth, callback: { callback_url: input } },
      });
    } catch { /* The exchange may have committed. Only its read-only receipt can resolve that. */ }
    await readReceipt();
  }
  async function connect() {
    const c = current();
    const value = await send<S<"PresetConnectionReceipt">>("POST", "/admin/account-channels/antigravity/connections", {
      headers: headers(c), body: { id: `google-${crypto.randomUUID()}`, name: name.trim(), endpoint_id: c.endpoint, credential_id: c.credential,
        upstream_model: model.trim(), public_model_name: publicName.trim() || model.trim(), access_group_id: group || null },
    });
    current(); setReceipt(value); setStep("done"); void qc.invalidateQueries();
  }
  async function close() {
    if (busy) return;
    if (step === "authorize" && !submitted && !stale) {
      await run(async () => {
        setCallback("");
        try {
          const c = current();
          await send("POST", "/admin/upstreams/{upstream_id}/antigravity-authorization/cancel", { path: { upstream_id: c.upstream }, headers: headers(c), body: { id: c.credential, replace_existing: !!reauth } });
        } catch {
          toast({ title: "已关闭授权页面", description: "未能确认服务端取消；未提交的授权会话将在 10 分钟后过期。", status: "error" });
        } finally { onClose(); }
      });
    } else { setCallback(""); onClose(); }
  }
  return <Dialog open onOpenChange={(open) => !open && void close()}>
    <DialogContent className="max-h-[90dvh] overflow-y-auto sm:max-w-[560px]" onInteractOutside={(e) => busy && e.preventDefault()} onEscapeKeyDown={(e) => busy && e.preventDefault()}>
      <DialogHeader><DialogTitle>{reauth ? "重新授权 Antigravity" : "接入 Antigravity"}</DialogTitle>
        <DialogDescription>Google 授权 → 模型与权限 → 审阅发布。访问令牌仅由网关加密保存。</DialogDescription></DialogHeader>
      {step === "start" && <div className="space-y-3 text-sm"><p>使用拥有 Antigravity 权限的 Google 账号。授权会读取账号身份并识别或准备其 Google 项目，不会购买套餐。</p><p className="text-muted-foreground">完成 Google 授权后，复制浏览器地址栏的完整回调地址。远程部署时 localhost 页面无法打开是正常的。</p></div>}
      {step === "authorize" && !stale && <div className="space-y-3">
        <Button asChild variant="outline"><a href={operation?.authorization_url ?? undefined} target="_blank" rel="noreferrer noopener"><ExternalLink />打开 Google 授权</a></Button>
        <div className="space-y-1.5"><Label htmlFor="google-callback">完整回调地址</Label><Textarea id="google-callback" value={callback} onChange={(e) => setCallback(e.target.value)} placeholder="http://localhost:51121/oauth-callback?code=…&state=…" spellCheck={false} autoComplete="off" disabled={busy || submitted} maxLength={20480} /></div>
        <p className="text-xs text-muted-foreground">授权有效期 10 分钟。提交后会自动清空回调地址；结果不确定时只读取回执，不重复提交授权码。</p>
      </div>}
      {step === "model" && <div className="space-y-4">
        <p className="text-sm">Google 账号已授权。填写账号可用的模型，配置将一次加入草稿。</p>
        <div className="space-y-1.5"><Label htmlFor="google-name">接入名称</Label><Input id="google-name" value={name} onChange={(e) => setName(e.target.value)} maxLength={256} disabled={busy || stale} /></div>
        <div className="grid grid-cols-2 gap-3"><div className="space-y-1.5"><Label htmlFor="google-model">上游模型</Label><Input id="google-model" value={model} onChange={(e) => setModel(e.target.value)} placeholder="账号可用的模型 ID" maxLength={256} disabled={busy || stale} /></div>
          <div className="space-y-1.5"><Label htmlFor="google-public-model">公开模型名称</Label><Input id="google-public-model" value={publicName} onChange={(e) => setPublicName(e.target.value)} placeholder={model || "默认与上游模型相同"} maxLength={256} disabled={busy || stale} /></div></div>
        <div className="space-y-1.5"><Label htmlFor="google-group">访问权限</Label><select id="google-group" className={selectClass} value={group} onChange={(e) => setGroup(e.target.value)} disabled={busy || stale}><option value="">新建独立权限组</option>{groups.data?.filter((g) => g.status === "active").map((g) => <option key={g.id} value={g.id}>{g.name}</option>)}</select></div>
        <p className="text-xs text-muted-foreground">发布后网关会同步此账号的模型目录。手填模型仍需实际调用验证；这里不会自动签发客户端 Key。</p>
      </div>}
      {step === "done" && <p className="text-sm">{reauth ? "授权已更新，已有绑定与停用状态保留。" : "凭据、模型、绑定和权限已保存在草稿中。"}审阅并发布后才对客户端生效。</p>}
      {error && <p role="alert" className="text-sm text-destructive">{error}</p>}
      <DialogFooter><Button variant="outline" disabled={busy} onClick={() => void close()}>{step === "done" || stale || submitted ? "关闭" : "取消"}</Button>
        {!stale && step === "start" && <Button loading={busy} onClick={() => void run(start)}>开始 Google 授权</Button>}
        {!stale && step === "authorize" && <Button loading={busy} disabled={busy || (!submitted && !callback.trim())} onClick={() => void run(submitted ? readReceipt : complete)}>{submitted ? "检查授权结果" : "完成 Google 授权"}</Button>}
        {!stale && step === "model" && <Button loading={busy} disabled={busy || !name.trim() || !model.trim()} onClick={() => void run(connect)}>保存模型与权限</Button>}
        {step === "done" && <><Button variant="outline" onClick={() => { onClose(); go("access", receipt ? { group: receipt.access_group_id } : undefined); }}>访问控制</Button><Button onClick={() => { const c = context.current; onClose(); if (c) go("versions", { v: c.version, publish: c.version }); }}>审阅与发布</Button></>}
      </DialogFooter>
    </DialogContent>
  </Dialog>;
}
