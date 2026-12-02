import { useEffect, useState } from "react";
import { AlertTriangle, BookOpen, ExternalLink, Lightbulb, ListChecks, Link2, RefreshCw, Users, X } from "lucide-react";
import { ago, api, errText, type ItemExplainer as IE } from "../api";
import { useApp } from "../store";
import { DomainBadge, RateButtons } from "../components/ui";

const MATURITY: Record<string, string> = { research: "Research stage", emerging: "Emerging", production: "Production-ready" };

function Section({ icon, title, children }: { icon: React.ReactNode; title: string; children: React.ReactNode }) {
  return (
    <section className="rounded-2xl border border-line bg-white p-5">
      <h3 className="mb-2.5 flex items-center gap-2 text-[14px] font-semibold text-ink">{icon} {title}</h3>
      {children}
    </section>
  );
}

/** Side panel: explainer for one article / paper / repo. The app reads the link; the active AI explains it. */
export default function ItemExplainer({ id }: { id: number }) {
  const { openItem, bump } = useApp();
  const [d, setD] = useState<IE | null>(null);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [provider, setProvider] = useState({ label: "AI", ready: true });

  const run = async (force: boolean) => {
    setBusy(true); setErr(null);
    try { setD(await api.explainItem(id, force)); bump(); }
    catch (e) { setErr(errText(e)); }
    finally { setBusy(false); }
  };

  useEffect(() => {
    setD(null); setErr(null);
    api.settings().then((s) => setProvider({ label: s.providerLabel, ready: s.hasKey })).catch(() => {});
    api.itemExplainer(id).then((x) => {
      setD(x);
      if (!x.card) run(false); // not explained yet → explain now
    }).catch((e) => setErr(errText(e)));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [id]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && openItem(null);
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [openItem]);

  const it = d?.item;
  const c = d?.card;
  return (
    <div className="fixed inset-0 z-[45] flex justify-end bg-black/20" onClick={() => openItem(null)}>
      <div className="drawer flex h-full w-[min(780px,94vw)] flex-col border-l border-line bg-white shadow-2xl" onClick={(e) => e.stopPropagation()}>
        <div className="border-b border-line px-7 py-6">
          <div className="flex items-start justify-between gap-4">
            <div className="min-w-0">
              <div className="flex flex-wrap items-center gap-2 text-[12px] text-ink-3">
                {it?.domain && <DomainBadge domain={it.domain} />}
                {c?.maturity && <span className="rounded-full border border-line px-2 py-0.5">{MATURITY[c.maturity]}</span>}
                {it && <span>{it.source} · {ago(it.publishedAt ?? it.fetchedAt)}</span>}
              </div>
              <h1 className="mt-3 text-[24px] font-semibold leading-snug tracking-[-0.02em]">{c?.headline || it?.title || "…"}</h1>
              {c?.headline && it && <p className="mt-1 text-sm text-ink-2">{it.title}</p>}
              {it && (
                <button className="mt-2 inline-flex items-center gap-1 text-[13px] text-ink underline" onClick={() => api.open(it.url)}>
                  Open original <ExternalLink size={12} />
                </button>
              )}
              {it && <div className="mt-2 flex items-center gap-2 text-[12px] text-ink-3"><RateButtons item={it} /> Rate this article to personalise “For you”</div>}
            </div>
            <button className="btn !p-2" onClick={() => openItem(null)} aria-label="Close"><X size={16} /></button>
          </div>
        </div>

        <div className="flex-1 space-y-4 overflow-y-auto px-7 py-6">
          {err && (
            <div className="rounded-xl border border-bad/30 bg-bad/5 px-4 py-3 text-sm">
              {err}
              {!provider.ready && <div className="mt-1 text-ink-2">Set up an AI provider in Settings → AI provider.</div>}
            </div>
          )}

          {busy && (
            <div className="space-y-3">
              <div className="flex items-center gap-2 text-sm text-ink-2">
                <RefreshCw size={14} className="animate-spin" /> Reading the link and asking {provider.label}…
              </div>
              {[90, 120, 100, 140].map((h, i) => <div key={i} className="skeleton" style={{ height: h }} />)}
            </div>
          )}

          {c && !busy && (
            <>
              {c._readFrom === "snippet only" && (
                <div className="flex gap-2 rounded-xl border border-new/40 bg-new/5 px-4 py-3 text-[13px] text-ink-2">
                  <AlertTriangle size={15} className="mt-0.5 shrink-0 text-new" />
                  <span className="flex-1">
                    The page couldn't be read{c._readNote ? ` (${c._readNote})` : ""}, so this is based on the title and summary only.
                    <button className="ml-2 inline-flex items-center gap-1 font-medium text-ink underline" onClick={() => run(true)}>
                      <RefreshCw size={11} /> Read page again
                    </button>
                  </span>
                </div>
              )}
              <Section icon={<BookOpen size={14} />} title="What it is">
                <p className="text-[15px] leading-relaxed">{c.whatIsIt}</p>
                {c.whyItMatters && <p className="mt-3 border-l-2 border-ink pl-3 text-sm text-ink-2"><b className="text-ink">Why it matters:</b> {c.whyItMatters}</p>}
              </Section>
              {c.keyPoints.length > 0 && (
                <Section icon={<Lightbulb size={14} />} title="Key points">
                  <ul className="space-y-1.5 text-sm">{c.keyPoints.map((x, i) => <li key={i} className="flex gap-2"><span className="text-ink-3">•</span><span>{x}</span></li>)}</ul>
                </Section>
              )}
              <div className="grid gap-4 md:grid-cols-2">
                <Section icon={<Users size={14} />} title="Who it helps">
                  <div className="flex flex-wrap gap-1.5">{c.whoItHelps.map((a) => <span key={a} className="rounded-full border border-line px-2.5 py-1 text-xs">{a}</span>)}</div>
                </Section>
                {c.limitations.length > 0 && (
                  <Section icon={<AlertTriangle size={14} />} title="Limitations">
                    <ul className="space-y-1 text-sm text-ink-2">{c.limitations.map((x, i) => <li key={i}>• {x}</li>)}</ul>
                  </Section>
                )}
              </div>
              {c.howToTry.length > 0 && (
                <Section icon={<ListChecks size={14} />} title="How to try it">
                  <ol className="space-y-2 text-sm">
                    {c.howToTry.map((s, i) => (
                      <li key={i} className="flex gap-3">
                        <span className="grid h-5 w-5 shrink-0 place-items-center rounded-full bg-ink text-[11px] font-semibold text-white">{i + 1}</span>
                        <span>{s}</span>
                      </li>
                    ))}
                  </ol>
                </Section>
              )}
              {c.links.length > 0 && (
                <Section icon={<Link2 size={14} />} title="Links">
                  <div className="grid gap-2 md:grid-cols-2">
                    {c.links.map((w) => (
                      <button key={w.url} onClick={() => api.open(w.url)} className="group rounded-xl border border-line bg-white p-3 text-left hover:border-ink-3">
                        <div className="flex items-center justify-between gap-2">
                          <span className="text-sm font-medium group-hover:underline">{w.name}</span>
                          <span className="rounded bg-panel-2 px-1.5 py-0.5 text-[10px] uppercase text-ink-3">{w.kind}</span>
                        </div>
                        {w.note && <div className="mt-1 text-xs text-ink-2">{w.note}</div>}
                        <div className="mt-1 truncate text-[11px] text-ink-3">{w.url}</div>
                      </button>
                    ))}
                  </div>
                </Section>
              )}
              <div className="flex items-center justify-between text-[11px] text-ink-3">
                <span>Written by {c._provider ?? "AI"}{it?.explainedAt ? ` ${ago(it.explainedAt)}` : ""} · read from: {c._readFrom ?? "page"} · check links before relying on them</span>
                <button className="btn" onClick={() => run(true)}><RefreshCw size={12} /> Re-explain</button>
              </div>
            </>
          )}
        </div>
      </div>
    </div>
  );
}
