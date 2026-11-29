import { useEffect, useMemo, useState } from "react";
import { CheckCircle2, CircleAlert, ClipboardCopy, Download, RefreshCw, X } from "lucide-react";
import { api, errText, type SettingsView, type SourceDef } from "../api";
import { useApp } from "../store";
import { domainColor } from "../components/ui";
import { KIND_LABEL } from "./Pipeline";
import { buildSourcePrompt, parseSourceTable, type PastedRow } from "../sourcePrompt";

interface Checked extends PastedRow { status: "pending" | "ok" | "fail"; count: number; error: string | null; source: SourceDef | null }

async function copyText(t: string): Promise<boolean> {
  try { await navigator.clipboard.writeText(t); return true; } catch { /* fall back below */ }
  const ta = document.createElement("textarea");
  ta.value = t; document.body.appendChild(ta); ta.select();
  const ok = document.execCommand("copy");
  ta.remove();
  return ok;
}

/**
 * "Add sources with AI":
 *  1. Copy or download a prompt personalised for the domain and paste it into any AI chat.
 *  2. Paste the AI's table back; the app tests every row and adds the working ones.
 */
export default function AiSources({ initialDomain, onClose }: { initialDomain?: string; onClose: () => void }) {
  const { showToast, bump, domains } = useApp();
  const [view, setView] = useState<SettingsView | null>(null);
  const [domain, setDomain] = useState(initialDomain ?? domains[0]?.name ?? "");
  const [pasted, setPasted] = useState("");
  const [rows, setRows] = useState<Checked[]>([]);
  const [picked, setPicked] = useState<Set<number>>(new Set());
  const [checking, setChecking] = useState(false);
  const [adding, setAdding] = useState(false);

  useEffect(() => { api.settings().then(setView).catch(() => {}); }, []);
  const dom = domains.find((d) => d.name === domain);
  const prompt = useMemo(() => (dom && view ? buildSourcePrompt(dom, domains, view.sources) : ""), [dom, domains, view]);

  const copy = async () => showToast((await copyText(prompt)) ? "Prompt copied. Paste it into any AI chat." : "Copy failed; use Download instead.");
  const download = async () => {
    try { showToast(`Saved to ${await api.saveTextFile(`Sources prompt - ${domain}.md`, prompt)}`); }
    catch (e) { showToast(errText(e)); }
  };

  const check = async () => {
    const parsed = parseSourceTable(pasted, domains.map((d) => d.name), domain);
    if (parsed.length === 0) { showToast("No table rows with a URL found. Paste the AI's table (Name | URL | Type | Domain)."); return; }
    const existing = new Set((view?.sources ?? []).map((s) => s.url.trim()));
    let list: Checked[] = parsed.map((r) => ({ ...r, status: "pending", count: 0, error: null, source: null }));
    setRows(list); setPicked(new Set()); setChecking(true);
    const update = (i: number, patch: Partial<Checked>) => { list = list.map((r, j) => (j === i ? { ...r, ...patch } : r)); setRows(list); };
    const testOne = async (i: number) => {
      const r = list[i];
      if (r.problem) return update(i, { status: "fail", error: r.problem });
      if (existing.has(r.url)) return update(i, { status: "fail", error: "already in your sources" });
      const src: SourceDef = { id: "", name: r.name, kind: r.kind ?? "rss", url: r.url, domain_hint: r.domain, enabled: true };
      try {
        if (src.kind === "json") src.json_map = (await api.inspectJson(r.url)).suggested;
        const t = await api.testSource(src);
        update(i, t.ok ? { status: "ok", count: t.count, source: src } : { status: "fail", error: t.error ?? "no items" });
      } catch (e) { update(i, { status: "fail", error: errText(e) }); }
    };
    // test 4 at a time
    let next = 0;
    await Promise.all(Array.from({ length: 4 }, async () => { while (next < list.length) await testOne(next++); }));
    setPicked(new Set(list.map((r, i) => (r.status === "ok" ? i : -1)).filter((i) => i >= 0)));
    setChecking(false);
  };

  /** Adds the ticked rows, or every working row when `all` is true. */
  const add = async (all = false) => {
    setAdding(true);
    try {
      const list = rows.filter((r, i) => (all ? r.status === "ok" : picked.has(i))).map((r) => r.source!).filter(Boolean);
      await api.addSources(list);
      showToast(`Added ${list.length} source${list.length === 1 ? "" : "s"}. Click Refresh to fetch their articles.`);
      bump(); onClose();
    } catch (e) { showToast(errText(e)); }
    finally { setAdding(false); }
  };

  const okCount = rows.filter((r) => r.status === "ok").length;
  return (
    <div className="fixed inset-0 z-50 grid place-items-center bg-black/25" onClick={onClose}>
      <div className="flex max-h-[90vh] w-[min(860px,94vw)] flex-col rounded-3xl border border-line bg-white shadow-2xl" onClick={(e) => e.stopPropagation()}>
        <div className="flex items-start justify-between gap-4 border-b border-line px-6 py-5">
          <div>
            <div className="text-[20px] font-semibold tracking-tight">Add sources with AI</div>
            <p className="mt-1 text-[13px] text-ink-2">Use any AI chat (ChatGPT, Gemini, Claude, a local model) to find sources for a domain, then paste its answer here.</p>
          </div>
          <button className="btn !p-2" onClick={onClose} aria-label="Close"><X size={16} /></button>
        </div>

        <div className="flex-1 space-y-5 overflow-y-auto px-6 py-5">
          <div className="flex items-center gap-3">
            <span className="text-[13px] text-ink-3">Domain</span>
            <select className="input !rounded-full !py-1.5" value={domain} onChange={(e) => setDomain(e.target.value)}>
              {domains.map((d) => <option key={d.name} value={d.name}>{d.name}</option>)}
            </select>
            <span className="h-2.5 w-2.5 rounded-full" style={{ background: domainColor(domain) }} />
          </div>

          <section className="rounded-2xl border border-line p-4">
            <div className="text-[15px] font-semibold"><span className="mr-2 inline-grid h-5 w-5 place-items-center rounded-full bg-ink text-[11px] text-white">1</span>Copy the prompt for “{domain}”</div>
            <p className="mt-1 text-[13px] text-ink-2">It explains the app, the source types and URL formats, your domain and your existing sources, and asks the AI for a table.</p>
            <div className="mt-3 flex gap-2">
              <button className="btn btn-primary" disabled={!prompt} onClick={copy}><ClipboardCopy size={14} /> Copy prompt</button>
              <button className="btn" disabled={!prompt} onClick={download}><Download size={14} /> Download .md</button>
            </div>
            <details className="mt-3 text-[12px]">
              <summary className="cursor-pointer text-ink-3">Preview</summary>
              <pre className="mt-2 max-h-56 overflow-auto whitespace-pre-wrap rounded-xl bg-panel-2 p-3 text-[11.5px] leading-relaxed text-ink-2">{prompt}</pre>
            </details>
          </section>

          <section className="rounded-2xl border border-line p-4">
            <div className="text-[15px] font-semibold"><span className="mr-2 inline-grid h-5 w-5 place-items-center rounded-full bg-ink text-[11px] text-white">2</span>Paste the AI's table</div>
            <p className="mt-1 text-[13px] text-ink-2">Paste the whole answer (Markdown table or a table copied from the chat). Rows without a URL are ignored.</p>
            <textarea className="input mt-3 min-h-[120px] w-full font-mono !text-[12px]" value={pasted} onChange={(e) => setPasted(e.target.value)}
              placeholder={"| Name | URL | Type | Domain |\n| --- | --- | --- | --- |\n| EE Times | https://www.eetimes.com/feed/ | RSS / Atom feed | " + domain + " |"} />
            <button className="btn mt-2" disabled={checking || !pasted.trim()} onClick={check}>
              {checking ? <><RefreshCw size={13} className="animate-spin" /> Testing rows…</> : "Check rows"}
            </button>

            {rows.length > 0 && !checking && (
              <div className="mt-3 flex flex-wrap items-center gap-3 rounded-xl bg-panel-2 px-3 py-2.5">
                <span className="text-[13px] text-ink-2"><b className="text-ink">{okCount}</b> of {rows.length} rows work</span>
                <button className="btn btn-primary" disabled={adding || okCount === 0} onClick={() => add(true)}>
                  {adding ? "Adding…" : `Add all ${okCount} working source${okCount === 1 ? "" : "s"} to graph`}
                </button>
                <button className="text-[12px] text-ink-2 underline" disabled={okCount === 0}
                  onClick={() => setPicked(new Set(rows.map((r, i) => (r.status === "ok" ? i : -1)).filter((i) => i >= 0)))}>Select all working</button>
                <button className="text-[12px] text-ink-2 underline" onClick={() => setPicked(new Set())}>Select none</button>
              </div>
            )}

            {rows.length > 0 && (
              <div className="mt-3 space-y-1.5">
                {rows.map((r, i) => (
                  <label key={i} className={`flex items-start gap-3 rounded-xl border px-3 py-2 ${r.status === "ok" ? (picked.has(i) ? "border-ink" : "border-line") : "border-line opacity-80"}`}>
                    <input type="checkbox" className="mt-1 h-4 w-4 accent-[#1b1c1f]" disabled={r.status !== "ok"} checked={picked.has(i)}
                      onChange={(e) => { const s = new Set(picked); if (e.target.checked) s.add(i); else s.delete(i); setPicked(s); }} />
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-2 text-[13px]">
                        <span className="font-medium">{r.name}</span>
                        <span className="text-[11px] text-ink-3">{KIND_LABEL[r.kind ?? "rss"]} · {r.domain}</span>
                        {r.status === "pending" && <span className="text-[11px] text-ink-3">testing…</span>}
                        {r.status === "ok" && <span className="flex items-center gap-1 text-[12px] text-good"><CheckCircle2 size={12} /> {r.count} articles</span>}
                        {r.status === "fail" && <span className="flex items-center gap-1 text-[12px] text-bad"><CircleAlert size={12} /> {r.error}</span>}
                      </div>
                      <div className="truncate text-[11px] text-ink-3">{r.url}</div>
                    </div>
                  </label>
                ))}
              </div>
            )}
          </section>
        </div>

        <div className="flex items-center justify-between gap-3 border-t border-line px-6 py-4">
          <span className="text-[12px] text-ink-3">{rows.length ? `${okCount} of ${rows.length} rows work` : "Only rows that pass the test can be added."}</span>
          <button className="btn btn-primary" disabled={checking || adding || picked.size === 0} onClick={() => add(false)}>
            {adding ? "Adding…" : `Add ${picked.size} source${picked.size === 1 ? "" : "s"}`}
          </button>
        </div>
      </div>
    </div>
  );
}
