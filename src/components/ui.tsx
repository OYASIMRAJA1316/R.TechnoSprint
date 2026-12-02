import { useEffect, useRef, useState } from "react";
import * as echarts from "echarts";
import { BookOpen, Check, ChevronDown, ChevronUp, ExternalLink, Layers, Sparkles, ThumbsDown, ThumbsUp, Trash2 } from "lucide-react";
import { ago, api, type Domain, type Item } from "../api";
import { useApp } from "../store";

// Domain colours come from Settings → Domains (validated light palette); "Other" and unknown are grey.
export const domainColor = (d: string | null | undefined) =>
  useApp.getState().domains.find((x) => x.name === d)?.color ?? "#8c919a";

export function DomainBadge({ domain }: { domain: string | null }) {
  if (!domain) return null;
  const c = domainColor(domain);
  return (
    <span className="inline-flex items-center gap-1.5 rounded-full border border-line bg-white px-2 py-0.5 text-[11px] font-medium text-ink-2">
      <span className="h-1.5 w-1.5 rounded-full" style={{ background: c }} />
      {domain}
    </span>
  );
}

export function NewBadge() {
  return (
    <span className="inline-flex items-center rounded-full bg-ink px-2 py-0.5 text-[10px] font-semibold tracking-wide text-white">NEW</span>
  );
}

export function TopicChip({ id, name, domain, isNew, count }: { id: number; name: string; domain?: string; isNew?: boolean; count?: number }) {
  const openTopic = useApp((s) => s.openTopic);
  const c = domainColor(domain);
  return (
    <button onClick={() => openTopic(id)}
      className={`inline-flex items-center gap-1.5 rounded-full border border-line bg-white px-3 py-1 text-[12.5px] text-ink transition hover:border-ink-3 ${isNew ? "is-new" : ""}`}>
      {domain && <span className="h-2 w-2 rounded-full" style={{ background: c }} />}
      {name}
      {count != null && <span className="text-ink-3">{count}</span>}
      {isNew && <span className="text-[10px] font-semibold text-ink">NEW</span>}
    </button>
  );
}

/** Tiny weekly-activity sparkline (8 weeks, oldest → newest). */
export function Spark({ values, color }: { values: number[]; color: string }) {
  const w = 84, h = 24, max = Math.max(1, ...values);
  const step = w / Math.max(1, values.length - 1);
  const pts = values.map((v, i) => `${(i * step).toFixed(1)},${(h - 2 - (v / max) * (h - 4)).toFixed(1)}`).join(" ");
  return (
    <svg width={w} height={h} aria-label="activity over the last 8 weeks">
      <polyline points={pts} fill="none" stroke={color} strokeWidth={2} strokeLinejoin="round" strokeLinecap="round" />
    </svg>
  );
}

export function Importance({ n }: { n: number | null }) {
  if (!n) return null;
  return (
    <span className="inline-flex gap-0.5" title={`Importance ${n}/5`}>
      {[1, 2, 3, 4, 5].map((i) => (
        <span key={i} className={`h-1.5 w-1.5 rounded-full ${i <= n ? "bg-ink-2" : "bg-line"}`} />
      ))}
    </span>
  );
}

/**
 * One article. Opening it marks it read (dimmed). ✓ Done saves it to My Bucket; 🗑 deletes it.
 * Pass `onChange` to update a list in place; otherwise the app reloads its views.
 */
/** 👍 / 👎 for an article. Clicking the active one again clears it. Teaches the "For you" ranking. */
export function RateButtons({ item, onRated }: { item: Item; onRated?: (rating: number) => void }) {
  const [r, setR] = useState(item.rating);
  useEffect(() => setR(item.rating), [item.rating]);
  const bump = useApp((s) => s.bump);
  const rate = async (v: -1 | 1) => {
    const next = r === v ? 0 : v;
    setR(next);
    await api.rateItem(item.id, next as -1 | 0 | 1).catch(() => setR(r));
    onRated?.(next);
    bump();
  };
  const cls = (on: boolean) => `rounded-full border p-1.5 transition ${on ? "border-ink bg-ink text-white" : "border-line text-ink-3 hover:text-ink"}`;
  return (
    <span className="flex items-center gap-1">
      <button onClick={() => rate(1)} className={cls(r === 1)} title="More like this" aria-label="Like"><ThumbsUp size={12} /></button>
      <button onClick={() => rate(-1)} className={cls(r === -1)} title="Less like this" aria-label="Dislike"><ThumbsDown size={12} /></button>
    </span>
  );
}

/** "For you" score with the reason as a tooltip (shown once the app has learned enough). */
export function ForYouBadge({ item }: { item: Item }) {
  if (item.score == null) return null;
  const s = Math.round(item.score);
  return (
    <span title={item.scoreWhy ?? undefined}
      className={`flex items-center gap-1 rounded-full px-2 py-0.5 text-[11px] ${s >= 80 ? "bg-ink text-white" : "border border-line text-ink-2"}`}>
      <Sparkles size={10} /> For you {s}
    </span>
  );
}

export function ItemRow({ item, compact, onChange, selectable, selected, onSelect }: {
  item: Item; compact?: boolean;
  onChange?: (it: Item | null) => void;
  selectable?: boolean; selected?: boolean; onSelect?: (on: boolean) => void;
}) {
  const bump = useApp((s) => s.bump);
  const showToast = useApp((s) => s.showToast);
  const openItem = useApp((s) => s.openItem);
  const [it, setIt] = useState(item);
  useEffect(() => setIt(item), [item]);
  const changed = (next: Item | null) => (onChange ? onChange(next) : bump());
  const now = () => Math.floor(Date.now() / 1000);

  const open = () => {
    api.open(it.url);
    if (!it.readAt) {
      const next = { ...it, readAt: now() };
      setIt(next);
      api.setRead(it.id, true).catch(() => {});
      onChange?.(next);
    }
  };
  const toggleDone = async () => {
    const done = !it.doneAt;
    await api.setDone(it.id, done);
    const next = { ...it, doneAt: done ? now() : null, readAt: it.readAt ?? (done ? now() : null) };
    setIt(next);
    showToast(done ? "Saved to My Bucket" : "Removed from My Bucket");
    changed(next);
  };
  const remove = async () => {
    await api.deleteItems([it.id]);
    showToast(it.dupCount ? `Story deleted (${it.dupCount + 1} copies)` : "Article deleted");
    changed(null);
  };
  // Other copies of the same story (near-duplicates from other sources).
  const [dups, setDups] = useState<Item[] | null>(null);
  const [showDups, setShowDups] = useState(false);
  const toggleDups = async () => {
    if (!showDups && dups === null) setDups(await api.itemDups(it.id).catch(() => []));
    setShowDups(!showDups);
  };
  const notDup = async (d: Item) => {
    await api.splitDup(d.id);
    setDups((dups ?? []).filter((x) => x.id !== d.id));
    showToast("Marked as not a duplicate. It will be grouped on the next Refresh.");
    changed({ ...it, dupCount: Math.max(0, it.dupCount - 1) });
  };
  const read = !!it.readAt;
  return (
    <div className={`group flex gap-3 border-b border-line/60 py-3.5 last:border-0 ${selected ? "bg-panel-2/70" : ""}`}>
      {selectable ? (
        <input type="checkbox" className="mt-1 h-4 w-4 shrink-0 accent-[#1b1c1f]" checked={!!selected} onChange={(e) => onSelect?.(e.target.checked)} aria-label="Select article" />
      ) : (
        <div className="mt-1.5 h-2 w-2 shrink-0 rounded-full" style={{ background: domainColor(it.domain) }} />
      )}
      <div className="min-w-0 flex-1">
        <button onClick={open} className={`text-left text-[14.5px] font-medium hover:underline ${read ? "text-ink-3" : "text-ink"}`}>
          {it.title}
          <ExternalLink size={12} className="ml-1 inline opacity-0 group-hover:opacity-60" />
        </button>
        {!compact && (it.summary || it.snippet) && (
          <p className={`mt-0.5 line-clamp-2 text-[13px] ${read ? "text-ink-3" : "text-ink-2"}`}>{it.summary ?? it.snippet}</p>
        )}
        <div className="mt-1.5 flex flex-wrap items-center gap-2 text-[11px] text-ink-3">
          <span>{it.source}</span>
          <span>·</span>
          <span>{ago(it.publishedAt ?? it.fetchedAt)}</span>
          <Importance n={it.importance} />
          <ForYouBadge item={it} />
          {read && !it.doneAt && <span>· read</span>}
          {it.topics.map((t) => <TopicChip key={t.id} id={t.id} name={t.name} />)}
          {it.dupCount > 0 && (
            <button onClick={toggleDups} title="The same story from other sources"
              className="flex items-center gap-1 rounded-full border border-line px-2 py-0.5 text-[11px] text-ink-2 hover:border-ink-3">
              <Layers size={11} /> +{it.dupCount} source{it.dupCount > 1 ? "s" : ""} {showDups ? <ChevronUp size={11} /> : <ChevronDown size={11} />}
            </button>
          )}
        </div>
        {showDups && (
          <div className="mt-2 space-y-1 border-l-2 border-line pl-3">
            {dups === null && <div className="text-[12px] text-ink-3">Loading…</div>}
            {dups?.map((d) => (
              <div key={d.id} className="flex items-center gap-2 text-[12px]">
                <button onClick={() => api.open(d.url)} className="min-w-0 truncate text-left text-ink-2 hover:underline" title={d.title}>
                  <span className="text-ink-3">{d.source} · {ago(d.publishedAt ?? d.fetchedAt)} ·</span> {d.title}
                </button>
                <button onClick={() => notDup(d)} className="shrink-0 text-[11px] text-ink-3 underline hover:text-ink">Not a duplicate</button>
              </div>
            ))}
          </div>
        )}
      </div>
      <div className="flex shrink-0 items-start gap-1.5">
        <RateButtons item={it} onRated={(rating) => setIt({ ...it, rating })} />
        <button onClick={() => openItem(it.id)} title="Explain this article"
          className={`flex items-center gap-1 rounded-full border px-2.5 py-1 text-[12px] transition ${it.explainedAt ? "border-line text-ink" : "border-line text-ink-2 opacity-70 hover:opacity-100 group-hover:opacity-100"}`}>
          <BookOpen size={12} /> {it.explainedAt ? "Explained" : "Explain"}
        </button>
        <button onClick={toggleDone} title={it.doneAt ? "Remove from My Bucket" : "Done: save to My Bucket"}
          className={`flex items-center gap-1 rounded-full border px-2.5 py-1 text-[12px] transition ${it.doneAt ? "border-ink bg-ink text-white" : "border-line text-ink-2 opacity-70 hover:opacity-100 group-hover:opacity-100"}`}>
          <Check size={12} /> {it.doneAt ? "Done" : "Mark done"}
        </button>
        <button onClick={remove} title="Delete article" aria-label="Delete article"
          className="rounded-full border border-line p-1.5 text-ink-3 opacity-0 transition hover:text-bad group-hover:opacity-100">
          <Trash2 size={12} />
        </button>
      </div>
    </div>
  );
}

/** Thin ECharts wrapper: init once, update options, resize with the container. */
export function EChart({ option, height = 280, onClick }: { option: echarts.EChartsCoreOption; height?: number | string; onClick?: (p: any) => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const chart = useRef<echarts.ECharts | null>(null);
  const clickRef = useRef(onClick);
  clickRef.current = onClick;
  useEffect(() => {
    if (!ref.current) return;
    const c = echarts.init(ref.current, undefined, { renderer: "canvas" });
    chart.current = c;
    c.on("click", (p) => clickRef.current?.(p));
    const ro = new ResizeObserver(() => c.resize());
    ro.observe(ref.current);
    return () => { ro.disconnect(); c.dispose(); };
  }, []);
  useEffect(() => { chart.current?.setOption(option, true); }, [option]);
  return <div ref={ref} style={{ height, width: "100%" }} />;
}

export const chartText = { color: "#5c6068", fontFamily: "Inter Variable, Inter, Ubuntu, system-ui, sans-serif", fontSize: 11 };
export const chartInk = "#1b1c1f";
export const chartLine = "#e7e8eb";
export const tooltipStyle = {
  backgroundColor: "#ffffff", borderColor: "#e7e8eb", borderWidth: 1,
  textStyle: { color: "#1b1c1f", fontSize: 12 }, extraCssText: "border-radius:12px;box-shadow:0 8px 24px rgba(17,24,39,.08);",
};

export function Empty({ title, children }: { title: string; children?: React.ReactNode }) {
  return (
    <div className="card flex flex-col items-center justify-center gap-2 p-12 text-center">
      <div className="text-xl font-semibold tracking-tight">{title}</div>
      <div className="max-w-md text-sm text-ink-2">{children}</div>
    </div>
  );
}

export function SectionTitle({ children, right }: { children: React.ReactNode; right?: React.ReactNode }) {
  return (
    <div className="mb-4 flex items-center justify-between">
      <h2 className="text-[17px] font-semibold tracking-tight text-ink">{children}</h2>
      {right}
    </div>
  );
}

export type { Domain };
