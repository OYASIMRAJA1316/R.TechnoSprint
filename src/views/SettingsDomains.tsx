import { useEffect, useState } from "react";
import { Plus, RotateCcw, Save, Search, Trash2 } from "lucide-react";
import { api, errText, type DomainDef, type DomainUsage, type SettingsView } from "../api";
import { useApp } from "../store";
import { SectionTitle } from "../components/ui";
import { ConfirmDialog } from "../components/ListTools";
import AiSources from "./AiSources";

interface Row extends DomainDef { orig: string | null }

/** Settings → Domains: add / rename / recolour / delete the fields the app follows. */
export function DomainsEditor({ view, onSaved }: { view: SettingsView; onSaved: (v: SettingsView) => void }) {
  const { showToast, bump } = useApp();
  const toRows = (v: SettingsView): Row[] => v.settings.domains.map((d) => ({ ...d, orig: d.name }));
  const [rows, setRows] = useState<Row[]>(toRows(view));
  // Original names of deleted domains: their sources, articles (except My Bucket) and topics are deleted on save.
  const [deletes, setDeletes] = useState<string[]>([]);
  const [pendingDelete, setPendingDelete] = useState<number | null>(null);
  const [usage, setUsage] = useState<DomainUsage | null>(null);
  const [saving, setSaving] = useState(false);
  const [aiFor, setAiFor] = useState<string | null>(null);
  useEffect(() => { setRows(toRows(view)); setDeletes([]); }, [view]);

  const palette = view.palette;
  const set = (i: number, patch: Partial<Row>) => setRows(rows.map((r, j) => (j === i ? { ...r, ...patch } : r)));
  const nextColor = () => palette.find((c) => !rows.some((r) => r.color === c)) ?? palette[0];

  const save = async () => {
    setSaving(true);
    try {
      const renames: [string, string][] = rows.filter((r) => r.orig && r.orig !== r.name.trim()).map((r) => [r.orig!, r.name.trim()]);
      const v = await api.saveDomains(rows.map(({ name, color, description }) => ({ name, color, description })), renames, deletes);
      onSaved(v);
      showToast(deletes.length
        ? `Domains saved. Deleted ${deletes.join(", ")} with its sources and articles.`
        : "Domains saved. New articles are sorted into these domains on the next Refresh.");
      bump();
    } catch (e) { showToast(errText(e)); }
    finally { setSaving(false); }
  };

  const del = pendingDelete != null ? rows[pendingDelete] : null;
  const plural = (n: number, w: string) => `${n} ${w}${n === 1 ? "" : "s"}`;

  return (
    <div className="card max-w-5xl p-6">
      <SectionTitle right={
        <div className="flex gap-2">
          <button className="btn" disabled={rows.length >= view.maxDomains}
            onClick={() => setRows([...rows, { name: "", color: nextColor(), description: "", orig: null }])}>
            <Plus size={14} /> Add domain
          </button>
          <button className="btn btn-primary" disabled={saving} onClick={save}><Save size={14} /> {saving ? "Saving…" : "Save domains"}</button>
        </div>
      }>Domains</SectionTitle>
      <p className="mb-4 text-sm text-ink-2">
        The fields this app follows. The AI sorts every new article into one of them, using the description to decide.
        Rename, recolour or add your own: for example <i>Biotech</i>, <i>Climate Tech</i> or <i>Semiconductors</i>.
        Up to {view.maxDomains}, so colours stay readable for colour-blind users. Add matching sources in <b>Sources pipeline</b>.
      </p>
      <div className="space-y-3">
        {rows.map((r, i) => (
          <div key={i} className="grid gap-3 rounded-2xl border border-line p-4 md:grid-cols-[auto_220px_1fr_auto]">
            <div className="flex flex-wrap items-start gap-1 md:w-[104px]" title="Colour">
              {palette.map((c) => (
                <button key={c} onClick={() => set(i, { color: c })} aria-label={`Colour ${c}`}
                  className={`h-5 w-5 rounded-full border-2 ${r.color === c ? "border-ink" : "border-white"}`} style={{ background: c }} />
              ))}
            </div>
            <label className="text-xs text-ink-3">Name
              <input className="input mt-1 w-full" value={r.name} maxLength={40} placeholder="e.g. Biotech" onChange={(e) => set(i, { name: e.target.value })} />
              {r.orig && r.orig !== r.name.trim() && r.name.trim() && <span className="mt-1 block text-[11px] text-new">Renames existing articles from “{r.orig}”</span>}
              {r.orig ? (
                <button className="mt-2 flex items-center gap-1 text-[12px] font-medium text-ink underline" onClick={() => setAiFor(r.orig!)}>
                  <Search size={12} /> AI prompt for sources
                </button>
              ) : (
                <span className="mt-2 block text-[11px] text-ink-3">Save domains, then use “AI prompt for sources”.</span>
              )}
            </label>
            <label className="text-xs text-ink-3">What belongs here (the AI reads this)
              <textarea className="input mt-1 min-h-[64px] w-full" value={r.description} placeholder="e.g. Gene editing, protein design, lab automation, synthetic biology."
                onChange={(e) => set(i, { description: e.target.value })} />
            </label>
            <button className="btn self-start" disabled={rows.length <= 1} aria-label="Delete domain"
              onClick={() => {
                if (!r.orig) { setRows(rows.filter((_, j) => j !== i)); return; }
                setUsage(null);
                setPendingDelete(i);
                api.domainUsage(r.orig).then(setUsage).catch(() => {});
              }}><Trash2 size={14} /></button>
          </div>
        ))}
      </div>
      <div className="mt-4 flex items-center justify-between text-xs text-ink-3">
        <span>{rows.length} of {view.maxDomains} domains · changes apply when you click <b>Save domains</b>.</span>
        <button className="underline" onClick={() => { setRows(toRows(view)); setDeletes([]); }}><RotateCcw size={11} className="mr-1 inline" />Undo unsaved changes</button>
      </div>

      {aiFor && <AiSources initialDomain={aiFor} onClose={() => setAiFor(null)} />}

      {del && (
        <ConfirmDialog
          title={`Delete “${del.orig}”?`}
          body={
            <div className="space-y-2">
              {usage ? (
                <p>
                  This deletes <b>{plural(usage.sources, "source")}</b>, <b>{plural(usage.articles, "article")}</b> and{" "}
                  <b>{plural(usage.topics, "topic")}</b> of this domain.
                  {usage.keptInBucket > 0 && <> {plural(usage.keptInBucket, "article")} in My Bucket {usage.keptInBucket === 1 ? "is" : "are"} kept.</>}
                </p>
              ) : <p>This deletes the domain's sources, articles and topics. Articles in My Bucket are kept.</p>}
              <p className="text-xs">Articles from these sources that were sorted into another domain stay there. It can't be undone and takes effect when you click <b>Save domains</b>.</p>
            </div>
          }
          confirmLabel="Delete domain"
          onCancel={() => setPendingDelete(null)}
          onConfirm={() => {
            setDeletes([...deletes, del.orig!]);
            setRows(rows.filter((_, j) => j !== pendingDelete));
            setPendingDelete(null);
          }}
        />
      )}
    </div>
  );
}

/** Settings → Explainer: the instructions used for every article explainer. */
export function ExplainerEditor({ view, onSave }: { view: SettingsView; onSave: (prompt: string) => void }) {
  const [text, setText] = useState(view.settings.explainerPrompt || view.defaultExplainerPrompt);
  useEffect(() => setText(view.settings.explainerPrompt || view.defaultExplainerPrompt), [view]);
  return (
    <div className="card max-w-5xl p-6">
      <SectionTitle>Article explainer</SectionTitle>
      <p className="mb-3 text-sm text-ink-2">
        When you click <b>Explain</b> on an article, the app reads the link itself (web page, GitHub README or arXiv abstract) and
        sends the text to your AI provider with these instructions. Change the tone, focus or audience here; it applies to every new explainer.
        <code className="mx-1">{"{domains}"}</code> is replaced with your domain list.
      </p>
      <textarea className="input min-h-[180px] w-full font-[inherit] leading-relaxed" value={text} onChange={(e) => setText(e.target.value)} />
      <p className="mt-2 text-xs text-ink-3">
        The answer always has the same sections (what it is, key points, why it matters, who it helps, how to try it, links, maturity, limitations),
        so the explainer panel can show them. Existing explainers keep their text until you click <b>Re-explain</b>.
      </p>
      <div className="mt-3 flex gap-2">
        <button className="btn btn-primary" onClick={() => onSave(text)}><Save size={14} /> Save prompt</button>
        <button className="btn" onClick={() => { setText(view.defaultExplainerPrompt); onSave(view.defaultExplainerPrompt); }}><RotateCcw size={13} /> Reset to default</button>
      </div>
    </div>
  );
}
