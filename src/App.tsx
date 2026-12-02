import { useEffect, useState } from "react";
import { Activity, ChevronDown, RefreshCw } from "lucide-react";
import { api, errText } from "./api";
import { useApp, type View } from "./store";
import { domainColor } from "./components/ui";
import ParticleBackground from "./components/ParticleBackground";
import Dashboard from "./views/Dashboard";
import Topics from "./views/Topics";
import Timeline from "./views/Timeline";
import TopicMap from "./views/TopicMap";
import Feed from "./views/Feed";
import Bucket from "./views/Bucket";
import Settings from "./views/Settings";
import TopicDrawer from "./views/TopicDrawer";
import ItemExplainer from "./views/ItemExplainer";

const NAV: { id: View; label: string }[] = [
  { id: "dashboard", label: "Updates" },
  { id: "topics", label: "Topics" },
  { id: "timeline", label: "Timeline" },
  { id: "map", label: "Topic Map" },
  { id: "feed", label: "Feed" },
  { id: "bucket", label: "My Bucket" },
  { id: "settings", label: "Settings" },
];

const TITLES: Record<View, [string, string]> = {
  dashboard: ["Updates", "What changed in {domains} since you last looked."],
  topics: ["Topics", "Every technology the app is tracking in {domains}. Click one to see its articles."],
  timeline: ["Timeline", "How much news each technology got, day by day."],
  map: ["Topic Map", "How technologies connect through shared news."],
  feed: ["Feed", "Every collected paper, post and repo. Filter, mark done or delete."],
  bucket: ["My Bucket", "Articles you marked as done. Kept until you remove them."],
  settings: ["Settings", "Sources, domains, AI provider, explainer, prices and refresh options."],
};

function domainList(names: string[]) {
  if (names.length === 0) return "your domains";
  if (names.length === 1) return names[0];
  return `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;
}

function RefreshButton() {
  const { refreshing, progress, setRefreshing, setProgress, bump, showToast, domains } = useApp();
  // Domains the Refresh button covers (saved in settings; empty = all).
  const [scope, setScope] = useState<string[]>([]);
  const [menu, setMenu] = useState(false);
  const [pick, setPick] = useState<Set<string>>(new Set());
  useEffect(() => {
    const un = api.onProgress((p) => setProgress(p));
    return () => { un.then((f) => f()); };
  }, [setProgress]);
  useEffect(() => {
    api.settings().then((v) => setScope(v.settings.refreshDomains.filter((d) => domains.some((x) => x.name === d)))).catch(() => {});
  }, [domains]);

  const saveScope = async (next: string[]) => {
    const v = await api.settings();
    const all = next.length === 0 || next.length === domains.length;
    await api.saveSettings({ ...v.settings, refreshDomains: all ? [] : next });
    setScope(all ? [] : next);
  };
  const run = async () => {
    setMenu(false);
    setRefreshing(true);
    setProgress({ stage: "fetch", message: "Starting…", done: 0, total: 1, finished: false });
    try {
      const s = await api.refresh();
      const warn = s.errors.length ? ` · ${s.errors.length} warning${s.errors.length > 1 ? "s" : ""}` : "";
      const cleaned = s.cleaned ? ` · ${s.cleaned} old articles removed` : "";
      const dups = s.duplicates ? ` · ${s.duplicates} duplicate${s.duplicates > 1 ? "s" : ""} merged` : "";
      showToast(`Refresh done: +${s.newItems} items, +${s.newTopics} new topics${dups}${cleaned}${warn}`);
    } catch (e) {
      showToast(`Refresh failed: ${errText(e)}`);
    } finally {
      setRefreshing(false);
      setProgress(null);
      bump();
    }
  };
  const openMenu = () => { setPick(new Set(scope.length ? scope : domains.map((d) => d.name))); setMenu(!menu); };
  const pct = progress && progress.total ? Math.round((progress.done / progress.total) * 100) : 0;
  const label = scope.length ? `Refresh ${scope.length} of ${domains.length}` : "Refresh";
  return (
    <div className="relative flex items-center gap-3">
      {refreshing && progress && (
        <div className="hidden w-64 lg:block">
          <div className="truncate text-right text-[11px] text-ink-2">{progress.message}</div>
          <div className="mt-1 h-[3px] overflow-hidden rounded bg-line">
            <div className="h-full bg-ink transition-all" style={{ width: `${Math.max(5, pct)}%` }} />
          </div>
        </div>
      )}
      <div className="flex">
        <button className="btn btn-primary !rounded-r-none" disabled={refreshing} onClick={run}
          title={scope.length ? `Refreshes: ${scope.join(", ")}` : "Refreshes all domains"}>
          <RefreshCw size={14} className={refreshing ? "animate-spin" : ""} />
          {refreshing ? "Refreshing" : label}
        </button>
        <button className="btn btn-primary !rounded-l-none !border-l-white/20 !px-2.5" disabled={refreshing} onClick={openMenu} aria-label="Choose domains to refresh">
          <ChevronDown size={14} />
        </button>
      </div>
      {menu && (
        <div className="absolute right-0 top-12 z-40 w-72 rounded-2xl border border-line bg-white p-4 shadow-xl">
          <div className="text-[13px] font-semibold">Domains to refresh</div>
          <p className="mt-0.5 text-[11px] text-ink-3">Only these domains' sources are fetched and grouped. Fewer domains = faster. Your choice is saved.</p>
          <div className="mt-3 space-y-1.5">
            {domains.map((d) => (
              <label key={d.name} className="flex items-center gap-2 text-sm">
                <input type="checkbox" className="h-4 w-4 accent-[#1b1c1f]" checked={pick.has(d.name)}
                  onChange={(e) => { const s = new Set(pick); if (e.target.checked) s.add(d.name); else s.delete(d.name); setPick(s); }} />
                <span className="h-2 w-2 rounded-full" style={{ background: d.color }} />{d.name}
              </label>
            ))}
          </div>
          <div className="mt-3 flex items-center gap-3 text-[12px]">
            <button className="underline" onClick={() => setPick(new Set(domains.map((d) => d.name)))}>All</button>
            <button className="underline" onClick={() => setPick(new Set())}>None</button>
          </div>
          <div className="mt-3 flex gap-2">
            <button className="btn btn-primary flex-1 justify-center" disabled={pick.size === 0}
              onClick={async () => { await saveScope([...pick]); run(); }}>
              Refresh {pick.size === domains.length ? "all" : `${pick.size} selected`}
            </button>
            <button className="btn" onClick={() => setMenu(false)}>Close</button>
          </div>
        </div>
      )}
    </div>
  );
}

function DomainFilter() {
  const { domain, setDomain, domains } = useApp();
  const opts: (string | null)[] = [null, ...domains.map((d) => d.name)];
  return (
    <div className="flex gap-1">
      {opts.map((d) => (
        <button key={d ?? "all"} onClick={() => setDomain(d)}
          className={`flex items-center gap-1.5 rounded-full px-3 py-1.5 text-[13px] transition ${domain === d ? "bg-ink text-white" : "text-ink-2 hover:bg-panel-2"}`}>
          {d && <span className="h-2 w-2 rounded-full" style={{ background: domainColor(d) }} />}
          {d ?? "All"}
        </button>
      ))}
    </div>
  );
}

function Toast() {
  const { toast, showToast } = useApp();
  useEffect(() => {
    if (!toast) return;
    const t = setTimeout(() => showToast(null), 6000);
    return () => clearTimeout(t);
  }, [toast, showToast]);
  if (!toast) return null;
  return (
    <div className="fixed bottom-6 left-1/2 z-50 max-w-xl -translate-x-1/2 rounded-full bg-ink px-5 py-2.5 text-sm text-white shadow-lg">
      {toast}
    </div>
  );
}

export default function App() {
  const { view, setView, openTopicId, openItemId, domains, setDomains, version } = useApp();
  // Domains are user-defined: load them at start and after Settings changes.
  useEffect(() => { api.settings().then((s) => setDomains(s.settings.domains)).catch(() => {}); }, [version, setDomains]);
  const list = domainList(domains.map((d) => d.name));
  const [title, rawSubtitle] = TITLES[view];
  const subtitle = rawSubtitle.replace("{domains}", list);
  const showDomain = view !== "settings";
  return (
    <div className="relative flex h-full flex-col">
      <ParticleBackground />
      <header className="relative z-20 border-b border-line bg-white/80 backdrop-blur-md">
        <div className="mx-auto flex max-w-[1440px] items-center gap-8 px-8 py-3.5">
          <button className="flex items-center gap-2" onClick={() => setView("dashboard")}>
            <Activity size={20} strokeWidth={2.4} />
            <span className="text-[17px] font-semibold tracking-tight">R.TechnoSprint</span>
          </button>
          <nav className="flex items-center gap-1">
            {NAV.map((n) => (
              <button key={n.id} onClick={() => setView(n.id)}
                className={`rounded-full px-3.5 py-1.5 text-[14px] transition ${view === n.id ? "bg-panel-2 font-medium text-ink" : "text-ink-2 hover:text-ink"}`}>
                {n.label}
              </button>
            ))}
          </nav>
          <div className="ml-auto"><RefreshButton /></div>
        </div>
      </header>
      <main className="relative z-10 min-h-0 flex-1 overflow-y-auto">
        <div className="mx-auto max-w-[1440px] px-8 pb-12 pt-8">
          <div className="mb-6 flex flex-wrap items-end justify-between gap-4">
            <div>
              <h1 className="text-[34px] font-semibold leading-tight tracking-[-0.03em]">{title}</h1>
              <p className="mt-1 text-[15px] text-ink-2">{subtitle}</p>
            </div>
            {showDomain && <DomainFilter />}
          </div>
          {view === "dashboard" && <Dashboard />}
          {view === "topics" && <Topics />}
          {view === "timeline" && <Timeline />}
          {view === "map" && <TopicMap />}
          {view === "feed" && <Feed />}
          {view === "bucket" && <Bucket />}
          {view === "settings" && <Settings />}
        </div>
      </main>
      {openTopicId != null && <TopicDrawer id={openTopicId} />}
      {openItemId != null && <ItemExplainer id={openItemId} />}
      <Toast />
    </div>
  );
}
