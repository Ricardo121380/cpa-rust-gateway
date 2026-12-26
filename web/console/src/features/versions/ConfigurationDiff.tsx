import { useInfiniteQuery } from "@tanstack/react-query";
import { get, PAGE_MAX, type S } from "@/api/hooks";
import { describeError } from "@/api/errors";
import { Mono, Status } from "@/components/kit";
import { Button } from "@/components/ui/button";
import { resourceKey } from "@/lib/format";

export function useConfigurationDiff(target: string, revision: string | null, base: string | null) {
  return useInfiniteQuery({
    queryKey: ["configuration-diff", target, revision, base],
    enabled: !!base && !!revision,
    initialPageParam: null as string | null,
    queryFn: async ({ pageParam }) => {
      const page = await get<S<"ConfigurationDiffPage">>("/admin/config-versions/{config_version_id}/diff", {
        path: { config_version_id: target }, query: { base_id: base, limit: PAGE_MAX, cursor: pageParam },
      });
      if (page.target.id !== target || page.target.revision !== revision || page.base.id !== base) {
        throw new Error("配置版本已变化，请刷新版本列表后重新比较。");
      }
      return page;
    },
    getNextPageParam: (last) => last.next_cursor,
  });
}

export function ConfigurationDiff({ query }: { query: ReturnType<typeof useConfigurationDiff> }) {
  const items = query.data?.pages.flatMap((page) => page.items);
  return <div className="max-h-64 overflow-y-auto rounded-lg border text-xs">
    {items?.map((c) => (
      <div key={JSON.stringify([c.resource_kind, c.resource_key])} className="flex items-center gap-3 border-b px-3 py-2 last:border-0">
        <Status map="change" k={c.change} /><Mono className="text-muted-foreground">{c.resource_kind}</Mono>
        <Mono className="flex-1 truncate font-semibold">{resourceKey(c.resource_key)}</Mono>
        <span className="truncate text-muted-foreground">{c.changed_fields.join(", ")}</span>
      </div>
    ))}
    {query.isError ? <p role="alert" className="p-3">比较失败：{describeError(query.error).title} <Button size="sm" variant="outline" onClick={() => query.refetch()}>重新比较</Button></p>
      : query.isPending ? <p className="p-3">正在比较…</p>
      : !items?.length && !query.hasNextPage && <p className="p-3">没有变更</p>}
    {query.hasNextPage && !query.isError && <Button size="sm" variant="outline" loading={query.isFetching} onClick={() => query.fetchNextPage()}>加载更多变更</Button>}
  </div>;
}
