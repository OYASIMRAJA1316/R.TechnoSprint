import { useMemo, useState } from "react";
import { Search, Trash2, X } from "lucide-react";
import { api, errText, type SourceDef, type SourceStatus } from "../api";
import { useApp } from "../store";
import { domainColor } from "../components/ui";
import { ConfirmDialog } from "../components/ListTools";
import { KIND_LABEL } from "./Pipeline";

/** Settings → Sources pipeline → Remove sources: tick sources (grouped by domain) and delete them at once. */
export default function RemoveSources({ sources, statuses, onClose, onDeleted }: {
  sources: SourceDef[]; statuses: SourceStatus[]; onClose: () => void; onDeleted: (list: SourceDef[]) => void;
}) {
  const { domains, showToast, bump } = useApp();
  const [q, setQ] = useState("");
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [confirm, setConfirm] = useState(false);
  const [busy, setBusy] = useState(false);
  const statusById = useMemo(() => new Map(statuses.map((s) => [s.id, s])), [statuses]);

  // Groups in the user's domain order; sources of a removed domain go to "Other".
  const groups = useMemo(() => {
    const names = domains.map((d) => d.name);
    const needle = q.trim().toLowerCase();
    const match = (s: SourceDef) => !needle || `${s.name} ${s.url} ${s.kind}`.toLowerCase().includes(needle);
    const out = names.map((n) => ({ name: n, list: sources.filter((s) => s.domain_hint === n && match(s)) }));
    const other = sources.filter((s) => !names.includes(s.domain_hint) && match(s));
    if (other.length) out.push({ name: "Other", list: other });
    return out
      .map((g) => ({ ...g, list: [...g.list].sort((a, b) => a.name.localeCompare(b.name)) }))
      .filter((g) => g.list.length > 0);
  }, [domains, sources, q]);

  const toggle = (ids: string[], on: boolean) => {
    const next = new Set(picked);
    ids.forEach((id) => (on ? next.add(id) : next.delete(id)));
    setPicked(next);
  };

  const remove = async () => {
    setBusy(true);
    try {
      const list = await api.deleteSources([...picked]);
      showToast(`Removed ${picked.size} source${picked.size > 1 ? "s" : ""}`);
      onDeleted(list);
      bump();
      onClose();
    } catch (e) {
      showToast(`Remove failed: ${errText(e)}`);
    } finally {
      setBusy(false);
      setConfirm(false);
    }
  };

  return (
    <div className="fixed inset-0 z-50 grid place-items-center bg-black/25" onClick={onClose}>
      <div className="flex max-h-[90vh] w-[min(760px,94vw)] flex-col rounded-3xl border border-line bg-white shadow-2xl" onClick={(e) => e.stopPropagation()}>
        <div className="flex items-start justify-between gap-4 border-b border-line px-6 py-5">
          <div>
            <div className="text-[20px] font-semibold tracking-tight">Remove sources</div>
            <p className="mt-1 text-[13px] text-ink-2">Tick the sources to remove. Articles already collected from them are kept.</p>
          </div>
          <button className="btn !p-2" onClick={onClose} aria-label="Close"><X size={16} /></button>
        </div>

        <div className="border-b border-line px-6 py-3">
          <label className="flex items-center gap-2 rounded-xl border border-line px-3 py-2">
            <Search size={14} className="text-ink-3" />
            <input className="w-full bg-transparent text-sm outline-none" placeholder="Search by name, URL or type" value={q} onChange={(e) => setQ(e.target.value)} />
          </label>
        </div>

        <div className="flex-1 space-y-4 overflow-y-auto px-6 py-4">
          {groups.length === 0 && <p className="text-sm text-ink-3">No sources match.</p>}
          {groups.map((g) => {
            const ids = g.list.map((s) => s.id);
            const all = ids.every((id) => picked.has(id));
            const some = !all && ids.some((id) => picked.has(id));
            return (
              <div key={g.name}>
                <label className="flex items-center gap-2 border-b border-line pb-1.5 text-[14px] font-semibold">
                  <input type="checkbox" className="h-4 w-4 accent-[#1b1c1f]" checked={all}
                    ref={(el) => { if (el) el.indeterminate = some; }}
                    onChange={(e) => toggle(ids, e.target.checked)} />
                  <span className="h-2.5 w-2.5 rounded-full" style={{ background: g.name === "Other" ? "#9aa0a6" : domainColor(g.name) }} />
                  {g.name} <span className="font-normal text-ink-3">({g.list.length})</span>
                  <span className="ml-auto text-[11px] font-normal text-ink-3">select all</span>
                </label>
                <div className="mt-1 divide-y divide-line/60">
                  {g.list.map((s) => {
                    const st = statusById.get(s.id);
                    const state = !s.enabled ? <span className="text-ink-3">not connected</span>
                      : st?.error ? <span className="text-bad">✕ error</span>
                      : st ? <span className="text-good">✓ {st.items} items</span>
                      : <span className="text-ink-3">not fetched yet</span>;
                    return (
                      <label key={s.id} className="flex cursor-pointer items-center gap-3 py-1.5 pl-6 text-sm hover:bg-panel-2">
                        <input type="checkbox" className="h-4 w-4 accent-[#1b1c1f]" checked={picked.has(s.id)}
                          onChange={(e) => toggle([s.id], e.target.checked)} />
                        <span className="min-w-0 flex-1">
                          <span className="block truncate font-medium text-ink">{s.name}</span>
                          <span className="block truncate text-[11px] text-ink-3">{s.url.replace(/^https?:\/\//, "")}</span>
                        </span>
                        <span className="w-36 shrink-0 truncate text-[11px] text-ink-2">{KIND_LABEL[s.kind] ?? s.kind}</span>
                        <span className="w-28 shrink-0 text-right text-[11px]">{state}</span>
                      </label>
                    );
                  })}
                </div>
              </div>
            );
          })}
        </div>

        <div className="flex items-center justify-between gap-3 border-t border-line px-6 py-4">
          <span className="text-[13px] text-ink-2">{picked.size} selected</span>
          <div className="flex gap-2">
            {picked.size > 0 && <button className="btn" onClick={() => setPicked(new Set())}>Clear</button>}
            <button className="btn" onClick={onClose}>Cancel</button>
            <button className="btn btn-primary !border-bad !bg-bad" disabled={picked.size === 0 || busy} onClick={() => setConfirm(true)}>
              <Trash2 size={14} /> Delete {picked.size || ""} source{picked.size === 1 ? "" : "s"}
            </button>
          </div>
        </div>
      </div>
      {confirm && (
        <div onClick={(e) => e.stopPropagation()}><ConfirmDialog
          title={`Delete ${picked.size} source${picked.size > 1 ? "s" : ""}?`}
          body={<>They are removed from the pipeline and won't be fetched again. Articles already collected are kept. This can't be undone (Reset only brings back the default sources).</>}
          confirmLabel={busy ? "Deleting…" : "Delete"}
          onConfirm={remove}
          onCancel={() => setConfirm(false)}
        /></div>
      )}
    </div>
  );
}
