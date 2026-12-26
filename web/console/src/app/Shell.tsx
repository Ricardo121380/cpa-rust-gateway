import { useEffect, useState } from "react";
import { motion } from "motion/react";
import { Bell, GitFork, LogOut, Moon, Search, Send, Sun, UserRound } from "lucide-react";
import { Button } from "@/components/ui/button";
import { CommandDialog, CommandEmpty, CommandGroup, CommandInput, CommandItem, CommandList, CommandShortcut } from "@/components/ui/command";
import { DropdownMenu, DropdownMenuContent, DropdownMenuItem, DropdownMenuLabel, DropdownMenuSeparator, DropdownMenuTrigger } from "@/components/ui/dropdown-menu";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { forkDraft, send, useConfigVersions, useGet, type S } from "@/api/hooks";
import { store, useConfigContext, useSession } from "@/api/session";
import { Mono, Q, Status } from "@/components/kit";
import { cn } from "@/lib/utils";
import { go, useRoute } from "./router";
import { NAV, type NavItem } from "./nav";
import { toggleTheme, useTheme } from "./theme";
import { RenderBoundary } from "./RenderBoundary";
import { Logo } from "./Logo";
import { PAGES } from "./pages";

const GROUPS = NAV.reduce<{ group: string; items: NavItem[] }[]>((acc, n) => {
  const last = acc[acc.length - 1];
  if (last?.group === n.group) last.items.push(n); else acc.push({ group: n.group, items: [n] });
  return acc;
}, []);

export function Shell() {
  const { page } = useRoute();
  const session = useSession();
  const versions = useConfigVersions();
  const { workingStatus } = useConfigContext();
  const current = NAV.find((n) => n.id === page) ?? NAV[0];
  const Page = PAGES[current.id];
  const [palette, setPalette] = useState(false);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => { if (e.key.toLowerCase() === "k" && (e.metaKey || e.ctrlKey)) { e.preventDefault(); setPalette((o) => !o); } };
    document.addEventListener("keydown", onKey);
    return () => document.removeEventListener("keydown", onKey);
  }, []);

  async function logout() {
    if (session.kind === "admin") await send("POST", "/admin/auth/logout").catch(() => undefined);
    store.signOut();
  }
  const who = session.kind === "admin" ? session.username : "管理 Key";

  return (
    <div className="grid min-h-screen lg:grid-cols-[240px_minmax(0,1fr)]">
      <a href="#main" onClick={(e) => { e.preventDefault(); document.getElementById("main")?.focus(); }} className="sr-only z-50 rounded-md bg-primary px-3 py-2 text-primary-foreground focus:not-sr-only focus:fixed focus:left-3 focus:top-3">跳到主内容</a>
      <aside className="sticky top-0 hidden h-screen flex-col border-r bg-sidebar px-3 py-4 lg:flex">
        <a href="#/overview" className="mb-6 flex items-center gap-2.5 px-2"><Logo size={28} /><div className="leading-tight"><b className="text-sm tracking-widest">CPAR</b><div className="text-2xs text-muted-foreground">网关控制台</div></div></a>
        <SideNav current={current.id} />
        <div className="mt-3 flex items-center gap-2 rounded-lg border bg-card p-2.5 text-xs">
          <span className="grid size-7 shrink-0 place-items-center rounded-md bg-muted"><UserRound className="size-3.5" /></span>
          <div className="min-w-0 flex-1"><b className="block truncate">{who}</b><span className="text-muted-foreground">{session.kind === "admin" ? `会话至 ${new Date(session.expiresAt).toLocaleTimeString("zh-CN", { hour: "2-digit", minute: "2-digit", hour12: false })}` : "CLI 凭据"}</span></div>
          <Button size="icon" variant="ghost" className="size-7" aria-label="退出登录" onClick={logout}><LogOut className="size-3.5" /></Button>
        </div>
      </aside>
      <div className="min-w-0">
        <header className="sticky top-0 z-30 flex h-14 items-center gap-3 border-b bg-background/85 px-4 backdrop-blur-md lg:px-6">
          <a href="#/overview" className="lg:hidden" aria-label="总览"><Logo size={26} /></a>
          <div className="hidden min-w-0 text-sm md:block"><span className="text-muted-foreground">{current.group} / </span><b>{current.label}</b></div>
          <div className="ml-auto flex min-w-0 items-center gap-1">
            <Button variant="outline" size="sm" className="hidden gap-2 text-muted-foreground xl:inline-flex" onClick={() => setPalette(true)}><Search />搜索<kbd className="ml-3 rounded border bg-muted px-1.5 font-mono text-2xs">⌘K</kbd></Button>
            <Button variant="ghost" size="icon" className="xl:hidden" aria-label="打开命令面板" onClick={() => setPalette(true)}><Search /></Button>
            <AttentionBell />
            <ThemeButton />
            <DropdownMenu>
              <DropdownMenuTrigger asChild><Button size="icon" variant="ghost" className="lg:hidden" aria-label="账户"><UserRound /></Button></DropdownMenuTrigger>
              <DropdownMenuContent align="end"><DropdownMenuLabel>{who}</DropdownMenuLabel><DropdownMenuSeparator /><DropdownMenuItem onSelect={logout}><LogOut />退出登录</DropdownMenuItem></DropdownMenuContent>
            </DropdownMenu>
          </div>
        </header>
        <nav className="flex gap-1 overflow-x-auto border-b px-3 py-2 [scrollbar-width:none] lg:hidden" aria-label="主导航">
          {NAV.map((n) => <Button key={n.id} size="sm" variant={n.id === current.id ? "secondary" : "ghost"} aria-current={n.id === current.id ? "page" : undefined} onClick={() => go(n.id)}><n.icon />{n.label}</Button>)}
        </nav>
        <main id="main" tabIndex={-1} className="mx-auto max-w-[1400px] px-4 py-6 outline-none lg:px-8">
          {/* Enter-only, movement-only transition: a throttled animation can never hide the page. */}
          <div key={current.id} className="page-enter [&>*+*]:mt-6">
            {versions.isError && current.id !== "overview" && current.id !== "versions" && (
              <Button size="sm" variant="outline" onClick={() => versions.refetch()}>配置读取失败 · 重试</Button>
            )}
            {workingStatus === "draft" && current.id !== "versions" && (
              <p className="text-xs text-muted-foreground">正在编辑草稿 · <a className="underline" href="#/versions">查看配置版本</a></p>
            )}
            <RenderBoundary><Page /></RenderBoundary>
          </div>
        </main>
      </div>
      <Palette open={palette} onOpenChange={setPalette} onLogout={logout} />
    </div>
  );
}

/** Grouped page list; the active row carries aria-current and a shared-layout highlight. */
function SideNav({ current }: { current: string }) {
  return (
    <nav aria-label="主导航" className="-mx-1 flex-1 overflow-y-auto px-1">
      {GROUPS.map((g) => (
        <div key={g.group} className="mb-4">
          <div className="px-2.5 pb-1.5 text-2xs font-medium text-muted-foreground">{g.group}</div>
          <ul className="grid gap-0.5">
            {g.items.map((n) => {
              const active = n.id === current;
              return (
                <li key={n.id}>
                  <button onClick={() => go(n.id)} aria-current={active ? "page" : undefined} className={cn("relative flex w-full items-center gap-2.5 rounded-md px-2.5 py-1.5 text-sm transition-colors focus-visible:outline-2 focus-visible:outline-ring", active ? "font-medium text-foreground" : "text-muted-foreground hover:bg-sidebar-accent/60 hover:text-foreground")}>
                    {active && <motion.span layoutId="nav-active" className="absolute inset-0 rounded-md bg-sidebar-accent shadow-xs" transition={{ type: "spring", stiffness: 500, damping: 40 }} />}
                    <n.icon className="relative size-4 shrink-0" /><span className="relative">{n.label}</span>
                  </button>
                </li>
              );
            })}
          </ul>
        </div>
      ))}
    </nav>
  );
}

function Palette({ open, onOpenChange, onLogout }: { open: boolean; onOpenChange: (o: boolean) => void; onLogout: () => void }) {
  const ctx = useConfigContext();
  const theme = useTheme();
  const run = (f: () => void) => () => { onOpenChange(false); f(); };
  return (
    <CommandDialog open={open} onOpenChange={onOpenChange} title="命令面板" description="跳转到页面或执行操作">
      <CommandInput placeholder="跳转到页面或执行操作" />
      <CommandList>
        <CommandEmpty>没有匹配项</CommandEmpty>
        <CommandGroup heading="跳转">
          {NAV.map((n) => <CommandItem key={n.id} value={[n.label, n.id, ...(n.keywords ?? [])].join(" ")} onSelect={run(() => go(n.id))}><n.icon />{n.label}<CommandShortcut>{n.group}</CommandShortcut></CommandItem>)}
        </CommandGroup>
        <CommandGroup heading="配置">
          <CommandItem disabled={!ctx.active} onSelect={run(() => ctx.active && forkDraft(ctx.active, "控制台编辑"))}><GitFork />从生效版本创建草稿</CommandItem>
          <CommandItem onSelect={run(() => go("versions", { publish: 1 }))}><Send />验证并发布当前草稿</CommandItem>
        </CommandGroup>
        <CommandGroup heading="偏好">
          <CommandItem onSelect={run(() => toggleTheme())}>{theme === "dark" ? <Sun /> : <Moon />}{theme === "dark" ? "切换到明亮主题" : "切换到暗色主题"}</CommandItem>
          <CommandItem onSelect={run(onLogout)}><LogOut />退出登录</CommandItem>
        </CommandGroup>
      </CommandList>
    </CommandDialog>
  );
}

/** Targets that cannot be scheduled right now, with a way to the page that resolves them. */
function AttentionBell() {
  const availability = useGet<S<"RuntimeAvailability">>(["availability"], "/admin/runtime/availability", undefined, { graph: false, refetchInterval: 30_000 });
  const issues = (availability.data ?? []).filter((a) => a.availability !== "available");
  const label = availability.isError ? "无法确认目标调度状态" : availability.isPending ? "正在读取目标调度状态" : issues.length ? `${issues.length} 个目标不可调度` : "没有需要处理的目标";
  const [open, setOpen] = useState(false);
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <Button variant="ghost" size="icon" className="relative" aria-label={label}>
          <Bell />
          {issues.length > 0 && <span className="absolute right-1 top-1 grid min-w-4 place-items-center rounded-full bg-destructive px-1 text-2xs font-semibold leading-4 text-white tabular-nums">{issues.length}</span>}
        </Button>
      </PopoverTrigger>
      <PopoverContent align="end" className="w-80 p-0">
        <div className="border-b px-4 py-3"><b className="text-sm">需要处理</b><p className="text-xs text-muted-foreground">生效版本中不可调度的端点 × 凭据</p></div>
        <Q q={availability} what="目标调度状态">{() => issues.length ? (
          <ul className="max-h-72 divide-y overflow-y-auto">{issues.slice(0, 6).map((a) => (
            <li key={a.endpoint_id + a.credential_id} className="flex items-center justify-between gap-3 px-4 py-2.5"><div className="min-w-0"><Mono className="block truncate text-sm font-medium">{a.credential_id}</Mono><Mono className="block truncate text-xs text-muted-foreground">{a.endpoint_id}</Mono></div><Status map="availability" k={a.availability} /></li>
          ))}</ul>
        ) : <p className="px-4 py-6 text-center text-sm text-muted-foreground">所有目标都可调度</p>}</Q>
        <div className="border-t p-2"><Button variant="ghost" size="sm" className="w-full" onClick={() => { setOpen(false); go("runtime"); }}>{issues.length > 6 ? `查看全部 ${issues.length} 个` : "前往运行时"}</Button></div>
      </PopoverContent>
    </Popover>
  );
}

function ThemeButton() {
  const theme = useTheme();
  return <Button size="icon" variant="ghost" aria-label={theme === "dark" ? "切换到明亮主题" : "切换到暗色主题"} onClick={(e) => toggleTheme(e)}>{theme === "dark" ? <Moon /> : <Sun />}</Button>;
}
