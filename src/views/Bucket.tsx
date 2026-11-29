import { useEffect, useMemo, useState } from "react";
import { Search } from "lucide-react";
import { api, errText, type Item, type ItemQuery, type TopicSummary } from "../api";
import { useApp } from "../store";
import { Empty, ItemRow } from "../components/ui";
import { ScrollButtons, Select } from "../components/ListTools";

const PAGE = 100;

/** My Bucket: articles marked Done. They are never removed by the retention cleanup. */
export default function Bucket() {
  const { version, domain } = useApp();
  const [q, setQ] = useState("");
  const [topicId, setTopicId] = useState(0);
  const [sort, setSort] = useState<"done" | "newest" | "importance">("done");
  const [limit, setLimit] = useState(PAGE);
  const [items, setItems] = useState<Item[] | null>(null);
  const [total, setTotal] = useState(0);
  const [topics, setTopics] = useState<TopicSummary[]>([]);
  const [retention, setRetention] = useState(60);
  const [err, setErr] = useState<string | null>(null);

  const query: ItemQuery = useMemo(() => ({ domain, query: q, topicId: topicId || undefined, status: "done", sort }), [domain, q, topicId, sort]);
  useEffect(() => setLimit(PAGE), [query]);
  useEffect(() => {
    const t = setTimeout(() => {
      api.items({ ...query, limit }).then((p) => { setItems(p.items); setTotal(p.total); }).catch((e) => setErr(errText(e)));
    }, 150);
    return () => clearTimeout(t);
  }, [query, limit, version]);
  useEffect(() => {
    api.topics(null).then(setTopics).catch(() => {});
    api.settings().then((s) => setRetention(s.settings.retentionDays)).catch(() => {});
  }, [version]);

  const update = (id: number, next: Item | null) => {
    if (!items) return;
    // Un-done or deleted → it leaves the bucket.
    if (next === null || !next.doneAt) { setItems(items.filter((i) => i.id !== id)); setTotal((t) => t - 1); }
    else setItems(items.map((i) => (i.id === id ? next : i)));
  };

  if (err) return <Empty title="Could not load My Bucket">{err}</Empty>;
  return (
    <div className="space-y-4">
      <div className="card flex flex-wrap items-center gap-x-4 gap-y-2.5 px-5 py-3.5">
        <div className="relative">
          <Search size={14} className="absolute left-3 top-1/2 -translate-y-1/2 text-ink-3" />
          <input className="input w-72 !rounded-full pl-8" placeholder="Search your saved articles" value={q} onChange={(e) => setQ(e.target.value)} />
        </div>
        <Select label="Topic" value={topicId} onChange={setTopicId}
          options={[[0, "All"], ...[...topics].sort((a, b) => a.name.localeCompare(b.name)).map((t) => [t.id, t.name] as [number, string])]} />
        <Select label="Sort" value={sort} onChange={setSort} options={[["done", "Recently saved"], ["newest", "Newest article"], ["importance", "Most important"]]} />
        <span className="ml-auto text-sm text-ink-2"><b className="text-ink">{total}</b> saved</span>
      </div>

      <div className="rounded-2xl border border-line bg-panel-2/80 px-5 py-3 text-[13px] text-ink-2">
        Articles here are kept until you remove them. Everything else is deleted automatically
        {retention > 0 ? <> <b className="text-ink">{retention} days</b> after it was fetched</> : " never (retention is off)"}.
        Click <b className="text-ink">Done</b> on an article to remove it from the bucket.
      </div>

      {items && items.length === 0 ? (
        <Empty title={q || topicId ? "No saved articles match" : "Your bucket is empty"}>
          Click <b>Mark done</b> on any article in Feed, Updates or a topic to save it here.
        </Empty>
      ) : (
        <div className="card px-6 py-1">
          {items?.map((i) => <ItemRow key={i.id} item={i} onChange={(n) => update(i.id, n)} />)}
        </div>
      )}
      {items && items.length < total && (
        <div className="flex justify-center">
          <button className="btn" onClick={() => setLimit(limit + PAGE)}>Load more · {items.length} of {total} shown</button>
        </div>
      )}
      <ScrollButtons />
    </div>
  );
}
