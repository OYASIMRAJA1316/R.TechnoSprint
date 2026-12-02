import { useEffect, useMemo, useState } from "react";
import { Search, SlidersHorizontal, Trash2, X } from "lucide-react";
import { api, errText, type Item, type ItemQuery, type ItemStatus, type TopicSummary } from "../api";
import { useApp } from "../store";
import { Empty, ItemRow } from "../components/ui";
import { ConfirmDialog, ScrollButtons, Select } from "../components/ListTools";

const PAGE = 100;

export default function Feed() {
  const { version, domain, showToast, bump } = useApp();
  const [q, setQ] = useState("");
  const [source, setSource] = useState("");
  const [topicId, setTopicId] = useState(0);
  const [sinceDays, setSinceDays] = useState(0);
  const [minImp, setMinImp] = useState(0);
  const [status, setStatus] = useState<"" | ItemStatus>("");
  const [sort, setSort] = useState<"newest" | "importance" | "foryou">("newest");
  const [papers, setPapers] = useState(false);
  const [limit, setLimit] = useState(PAGE);

  const [items, setItems] = useState<Item[] | null>(null);
  const [total, setTotal] = useState(0);
  const [sources, setSources] = useState<string[]>([]);
  const [topics, setTopics] = useState<TopicSummary[]>([]);
  const [err, setErr] = useState<string | null>(null);

  const [selecting, setSelecting] = useState(false);
  const [picked, setPicked] = useState<Set<number>>(new Set());
  const [confirm, setConfirm] = useState<null | "selected" | "all">(null);

  const query: ItemQuery = useMemo(() => ({
    domain, query: q, source: source || undefined, topicId: topicId || undefined,
    sinceDays: sinceDays || undefined, minImportance: minImp || undefined,
    status: status || undefined, sort, papers: papers || undefined,
  }), [domain, q, source, topicId, sinceDays, minImp, status, sort, papers]);

  useEffect(() => { setLimit(PAGE); setPicked(new Set()); }, [query]);
  useEffect(() => {
    const t = setTimeout(() => {
      api.items({ ...query, limit }).then((p) => { setItems(p.items); setTotal(p.total); }).catch((e) => setErr(errText(e)));
    }, 150);
    return () => clearTimeout(t);
  }, [query, limit, version]);
  useEffect(() => {
    api.itemSources().then(setSources).catch(() => {});
    api.topics(null).then(setTopics).catch(() => {});
  }, [version]);

  const filtersOn = !!(source || topicId || sinceDays || minImp || status || papers || sort !== "newest");
  const clearFilters = () => { setSource(""); setTopicId(0); setSinceDays(0); setMinImp(0); setStatus(""); setSort("newest"); setPapers(false); };

  const update = (id: number, next: Item | null) => {
    if (!items) return;
    if (next === null) { setItems(items.filter((i) => i.id !== id)); setTotal((t) => t - 1); }
    else setItems(items.map((i) => (i.id === id ? next : i)));
  };

  const doDelete = async () => {
    try {
      const n = confirm === "all" ? await api.deleteMatching(query) : await api.deleteItems([...picked]);
      showToast(`Deleted ${n} article${n === 1 ? "" : "s"}`);
      setPicked(new Set()); setSelecting(false); bump();
    } catch (e) { showToast(errText(e)); }
    finally { setConfirm(null); }
  };

  if (err) return <Empty title="Could not load feed">{err}</Empty>;
  return (
    <div className="space-y-4">
      {/* Filter bar: one row above the list */}
      <div className="card flex flex-wrap items-center gap-x-4 gap-y-2.5 px-5 py-3.5">
        <div className="relative">
          <Search size={14} className="absolute left-3 top-1/2 -translate-y-1/2 text-ink-3" />
          <input className="input w-72 !rounded-full pl-8" placeholder="Search titles and summaries" value={q} onChange={(e) => setQ(e.target.value)} />
        </div>
        <Select label="Source" value={source} onChange={setSource} options={[["", "All"], ...sources.map((s) => [s, s] as [string, string])]} />
        <Select label="Topic" value={topicId} onChange={setTopicId}
          options={[[0, "All"], ...[...topics].sort((a, b) => a.name.localeCompare(b.name)).map((t) => [t.id, t.name] as [number, string])]} />
        <Select label="Date" value={sinceDays} onChange={setSinceDays} options={[[0, "Any time"], [1, "Today"], [7, "7 days"], [30, "30 days"], [60, "60 days"]]} />
        <Select label="Importance" value={minImp} onChange={setMinImp} options={[[0, "All"], [3, "3+"], [4, "4+"], [5, "5 only"]]} />
        <Select label="Status" value={status} onChange={setStatus}
          options={[["", "All"], ["unread", "Unread"], ["read", "Read"], ["done", "Done (in bucket)"], ["notdone", "Not done"]]} />
        <Select label="Sort" value={sort} onChange={setSort} options={[["newest", "Newest"], ["importance", "Most important"], ["foryou", "For you"]]} />
        <label className="flex cursor-pointer items-center gap-2 text-sm" title="arXiv, Hugging Face papers, DOI pages, OpenReview, Nature, IEEE Xplore, bioRxiv">
          <input type="checkbox" className="h-4 w-4 accent-[#1b1c1f]" checked={papers} onChange={(e) => setPapers(e.target.checked)} />
          Papers only
        </label>
        {filtersOn && <button className="text-[12px] text-ink-2 underline" onClick={clearFilters}>Clear filters</button>}
      </div>

      {/* Count + bulk actions */}
      <div className="flex flex-wrap items-center gap-3">
        <span className="text-sm text-ink-2"><b className="text-ink">{total}</b> article{total === 1 ? "" : "s"} match</span>
        <div className="ml-auto flex items-center gap-2">
          {selecting ? (
            <>
              <span className="text-sm text-ink-2">{picked.size} selected</span>
              <button className="btn" onClick={() => setPicked(new Set(items?.map((i) => i.id)))}>Select all shown</button>
              <button className="btn !border-bad/40 !text-bad" disabled={!picked.size} onClick={() => setConfirm("selected")}><Trash2 size={13} /> Delete selected</button>
              <button className="btn" onClick={() => { setSelecting(false); setPicked(new Set()); }}><X size={13} /> Cancel</button>
            </>
          ) : (
            <>
              <button className="btn" onClick={() => setSelecting(true)}><SlidersHorizontal size={13} /> Select</button>
              <button className="btn !text-bad" disabled={!total} onClick={() => setConfirm("all")}><Trash2 size={13} /> Delete all {total} matching</button>
            </>
          )}
        </div>
      </div>

      <div className="card px-6 py-1">
        {items && items.length === 0 ? <p className="py-10 text-center text-sm text-ink-3">No articles match these filters.</p>
          : items?.map((i) => (
            <ItemRow key={i.id} item={i} onChange={(n) => update(i.id, n)}
              selectable={selecting} selected={picked.has(i.id)}
              onSelect={(on) => { const s = new Set(picked); if (on) s.add(i.id); else s.delete(i.id); setPicked(s); }} />
          ))}
      </div>
      {items && items.length < total && (
        <div className="flex justify-center">
          <button className="btn" onClick={() => setLimit(limit + PAGE)}>Load {Math.min(PAGE, total - items.length)} more · {items.length} of {total} shown</button>
        </div>
      )}
      <p className="text-center text-[12px] text-ink-3">
        Articles you don't mark as Done are removed automatically after the retention period (Settings → Refresh). Deleted articles won't come back on Refresh.
      </p>

      <ScrollButtons />
      {confirm && (
        <ConfirmDialog
          title={confirm === "all" ? `Delete all ${total} matching articles?` : `Delete ${picked.size} selected article${picked.size === 1 ? "" : "s"}?`}
          body={<>This can't be undone. Deleted articles are also skipped on future refreshes.{confirm === "all" && " Articles in My Bucket are included if they match the filters."}</>}
          confirmLabel="Delete" onConfirm={doDelete} onCancel={() => setConfirm(null)} />
      )}
    </div>
  );
}
