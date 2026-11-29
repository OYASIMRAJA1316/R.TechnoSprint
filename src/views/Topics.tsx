import { useEffect, useMemo, useState } from "react";
import { Search } from "lucide-react";
import { ago, api, errText, type TopicSummary } from "../api";
import { useApp } from "../store";
import { DomainBadge, Empty, NewBadge, Spark, domainColor } from "../components/ui";

type Sort = "new" | "active" | "recent";

export default function Topics() {
  const { version, domain, openTopic } = useApp();
  const [topics, setTopics] = useState<TopicSummary[] | null>(null);
  const [q, setQ] = useState("");
  const [sort, setSort] = useState<Sort>("new");
  const [err, setErr] = useState<string | null>(null);

  useEffect(() => {
    const t = setTimeout(() => api.topics(domain, q).then(setTopics).catch((e) => setErr(errText(e))), 150);
    return () => clearTimeout(t);
  }, [version, domain, q]);

  const sorted = useMemo(() => {
    if (!topics) return [];
    const s = [...topics];
    if (sort === "active") s.sort((a, b) => b.itemCount - a.itemCount);
    if (sort === "recent") s.sort((a, b) => b.lastSeen - a.lastSeen);
    if (sort === "new") s.sort((a, b) => Number(b.isNew) - Number(a.isNew) || b.firstSeen - a.firstSeen);
    return s;
  }, [topics, sort]);

  if (err) return <Empty title="Could not load topics">{err}</Empty>;
  return (
    <div className="space-y-4">
      <div className="flex flex-wrap items-center gap-3">
        <div className="relative">
          <Search size={14} className="absolute left-2.5 top-1/2 -translate-y-1/2 text-ink-3" />
          <input className="input w-72 pl-8" placeholder="Search topics (e.g. agentic robotics)" value={q} onChange={(e) => setQ(e.target.value)} />
        </div>
        <div className="flex gap-1 text-[13px]">
          {(["new", "active", "recent"] as Sort[]).map((s) => (
            <button key={s} onClick={() => setSort(s)} className={`rounded-full px-3 py-1.5 ${sort === s ? "bg-ink text-white" : "text-ink-2 hover:bg-panel-2"}`}>
              {s === "new" ? "Newest first" : s === "active" ? "Most active" : "Recently updated"}
            </button>
          ))}
        </div>
        <span className="text-xs text-ink-3">{sorted.length} topics</span>
      </div>
      {topics && sorted.length === 0 ? (
        <Empty title="No topics yet">Topics appear after a Refresh with a Claude API key set.</Empty>
      ) : (
        <div className="grid gap-3 sm:grid-cols-2 xl:grid-cols-3 2xl:grid-cols-4">
          {sorted.map((t) => (
            <button key={t.id} onClick={() => openTopic(t.id)}
              className={`card group flex flex-col gap-2.5 p-5 text-left transition hover:-translate-y-0.5 hover:border-ink-3 ${t.isNew ? "is-new" : ""}`}
              style={{ borderTop: `3px solid ${domainColor(t.domain)}` }}>
              <div className="flex items-center justify-between gap-2">
                <DomainBadge domain={t.domain} />
                <div className="flex items-center gap-1.5">
                  {t.isNew && <NewBadge />}
                </div>
              </div>
              <div className="text-[16px] font-semibold leading-snug tracking-tight">{t.name}</div>
              <div className="mt-auto flex items-end justify-between">
                <div className="text-[11px] text-ink-3">
                  <div><b className="text-ink-2">{t.itemCount}</b> items</div>
                  <div>updated {ago(t.lastSeen)}</div>
                </div>
                <Spark values={t.spark} color={domainColor(t.domain)} />
              </div>
            </button>
          ))}
        </div>
      )}
    </div>
  );
}
