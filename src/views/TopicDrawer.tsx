import { useEffect, useState } from "react";
import { X } from "lucide-react";
import { ago, api, errText, type Item, type TopicDetail } from "../api";
import { useApp } from "../store";
import { DomainBadge, ItemRow, NewBadge, Spark, domainColor } from "../components/ui";

/** Topic panel: the technology's articles. Each article has its own Explain button. */
export default function TopicDrawer({ id }: { id: number }) {
  const { openTopic, version } = useApp();
  const [d, setD] = useState<TopicDetail | null>(null);
  const [err, setErr] = useState<string | null>(null);

  useEffect(() => {
    setErr(null);
    api.topic(id).then(setD).catch((e) => setErr(errText(e)));
  }, [id, version]);

  useEffect(() => {
    // Escape closes the article explainer first (it sits on top), then this panel.
    const onKey = (e: KeyboardEvent) => { if (e.key === "Escape" && useApp.getState().openItemId == null) openTopic(null); };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [openTopic]);

  const update = (itemId: number, next: Item | null) => {
    if (!d) return;
    setD({ ...d, items: next ? d.items.map((i) => (i.id === itemId ? next : i)) : d.items.filter((i) => i.id !== itemId) });
  };

  const color = domainColor(d?.topic.domain);
  return (
    <div className="fixed inset-0 z-40 flex justify-end bg-black/20" onClick={() => openTopic(null)}>
      <div className="drawer flex h-full w-[min(780px,92vw)] flex-col border-l border-line bg-white shadow-2xl" onClick={(e) => e.stopPropagation()}>
        <div className="border-b border-line px-7 py-6">
          <div className="flex items-start justify-between gap-4">
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-2">
                {d && <DomainBadge domain={d.topic.domain} />}
                {d?.topic.isNew && <NewBadge />}
              </div>
              <h1 className="mt-3 text-[28px] font-semibold tracking-[-0.02em]">{d?.topic.name ?? "…"}</h1>
              {d && (
                <div className="mt-2 flex items-center gap-3 text-xs text-ink-3">
                  <span>{d.topic.itemCount} articles</span>
                  <span>first seen {ago(d.topic.firstSeen)}</span>
                  <Spark values={d.topic.spark} color={color} />
                </div>
              )}
              <p className="mt-3 text-[13px] text-ink-2">Click <b className="text-ink">Explain</b> on any article to get a short explanation of that article, paper or repo.</p>
            </div>
            <button className="btn !p-2" onClick={() => openTopic(null)} aria-label="Close"><X size={16} /></button>
          </div>
        </div>
        <div className="flex-1 overflow-y-auto px-7 py-3">
          {err && <div className="my-3 rounded-xl border border-bad/30 bg-bad/5 px-3 py-2 text-sm">{err}</div>}
          {d && d.items.length === 0 && <p className="py-10 text-center text-sm text-ink-3">No articles left in this topic.</p>}
          {d?.items.map((it) => <ItemRow key={it.id} item={it} onChange={(n) => update(it.id, n)} />)}
        </div>
      </div>
    </div>
  );
}
