import { useState } from "react";
import { useInfiniteQuery } from "@tanstack/react-query";
import { get, useVersionKey, type S } from "@/api/hooks";
import { Button } from "@/components/ui/button";
import { fmt } from "@/lib/format";

/** Observation history is separate from token usage and billing; missing intervals stay unknown. */
export function QuotaHistory({ account }: { account: S<"UnifiedAccountItem"> }) {
  const version = useVersionKey();
  const [to, setTo] = useState(() => Date.now());
  const kind = account.native ? "native" : "credential";
  const pinnedVersion = account.native ? null : version;
  const query = { from_ms: Math.max(0, to - 7 * 86400_000), to_ms: to, limit: 50, account_kind: kind, account_id: account.id, config_version_id: pinnedVersion };
  const history = useInfiniteQuery({
    queryKey: ["quota-history", kind, pinnedVersion, account.id, to],
    initialPageParam: 0,
    queryFn: ({ pageParam }) => get<S<"QuotaHistoryPage">>("/admin/quota-history", { query: { ...query, after_id: pageParam } }),
    getNextPageParam: (page) => page.has_more ? page.next_after_id ?? undefined : undefined,
    enabled: account.native || !!version, retry: false,
  });
  const entries = history.data?.pages.flatMap((p) => p.entries) ?? [];
  return <section className="space-y-2">
    <div className="flex items-center justify-between"><h4 className="text-xs font-semibold text-muted-foreground">最近 7 天配额记录</h4><Button size="sm" variant="ghost" onClick={() => setTo(Date.now())}>刷新历史</Button></div>
    <p className="text-xs text-muted-foreground">仅展示已采集的上游观测。缺失时段与过期观测不表示剩余额度，配额变化也不等于账单消费。</p>
    {history.isPending && <p className="text-xs text-muted-foreground">正在读取历史…</p>}
    {history.isError && <p role="alert" className="text-xs text-destructive">配额历史读取失败。<button className="underline" onClick={() => void history.refetch()}>重试</button></p>}
    {!history.isPending && !history.isError && !entries.length && <p className="text-xs text-muted-foreground">此账号在所选配置与时间段内没有观测记录。</p>}
    <ul className="divide-y">{entries.map((e) => <li key={e.id} className="space-y-1 py-3 text-xs">
      <div className="flex flex-wrap justify-between gap-2"><time>{fmt.date(e.observed_at_ms)}</time><span>{e.window || "未报告窗口"}</span></div>
      <div className="flex flex-wrap justify-between gap-2 text-muted-foreground">
        <span>{e.confidence === "unknown" || e.status === "failed" || e.used_percent == null ? "用量未知" : `已用 ${e.used_percent}%`}{e.stale ? " · 观测已过期" : ""}</span>
        <span>{e.provider} / {e.source} · {e.completeness === "partial" ? "部分观测" : e.completeness === "unknown" ? "未知" : "已观测"}</span>
      </div>
      {e.reset_at_ms != null && <p className="text-muted-foreground">重置时间：{fmt.date(e.reset_at_ms)}{e.reported_reset_changed ? "（上游报告有变化）" : ""}</p>}
      {e.gap_before && <p className="text-muted-foreground">此前有未采集时段，无法推断期间使用量。</p>}
    </li>)}</ul>
    {history.hasNextPage && <Button variant="outline" size="sm" loading={history.isFetchingNextPage} disabled={history.isFetchingNextPage} onClick={() => void history.fetchNextPage()}>加载更多记录</Button>}
  </section>;
}
