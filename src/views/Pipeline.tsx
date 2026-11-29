import { lazy, Suspense, useCallback, useEffect, useMemo, useState } from "react";
import {
  Background, BackgroundVariant, Controls, Handle, Panel, Position, ReactFlow, ReactFlowProvider,
  useEdgesState, useNodesState, useReactFlow, type Connection, type Edge, type Node, type NodeProps,
} from "@xyflow/react";
import "@xyflow/react/dist/style.css";
import { Box, CheckCircle2, CircleAlert, LayoutGrid, Move, Plus, RotateCcw, Sparkle, Trash2, X } from "lucide-react";
import { ago, api, errText, type DomainDef, type JsonInspect, type JsonMap, type SettingsView, type SourceDef, type SourceStatus, type SourceTest } from "../api";
import { useApp } from "../store";
import { domainColor } from "../components/ui";

const Pipeline3D = lazy(() => import("./Pipeline3D"));
const AiSources = lazy(() => import("./AiSources"));
const RemoveSources = lazy(() => import("./RemoveSources"));

export const KIND_LABEL: Record<string, string> = {
  rss: "RSS / Atom feed",
  arxiv: "arXiv query (Atom)",
  hf_papers: "Hugging Face papers API",
  hn: "Hacker News search API",
  github: "GitHub repo search API",
  json: "Custom JSON API",
};

const HUB_ID = "hub";
const AI_ID = "ai";

type SourceNodeData = { src: SourceDef; status?: SourceStatus; selected: boolean };
type HubNodeData = { connected: number; total: number };
type AiNodeData = { label: string; tag: string; card: string; ready: boolean };

function SourceNode({ data }: NodeProps<Node<SourceNodeData>>) {
  const { src, status, selected } = data;
  const c = domainColor(src.domain_hint);
  let line: React.ReactNode = <span className="text-ink-3">Not fetched yet</span>;
  if (!src.enabled) line = <span className="text-ink-3">Not connected</span>;
  else if (status?.error) line = <span className="text-bad">✕ {status.error.length > 42 ? status.error.slice(0, 42) + "…" : status.error}</span>;
  else if (status) line = <span className="text-good">✓ {status.items} items · {ago(status.at)}</span>;
  return (
    <div className={`w-[250px] rounded-2xl border bg-white px-3.5 py-2.5 shadow-sm transition ${selected ? "border-ink ring-2 ring-ink/10" : "border-line"} ${src.enabled ? "" : "border-dashed opacity-75"}`}>
      <div className="flex items-center gap-2">
        <span className="h-2.5 w-2.5 shrink-0 rounded-full" style={{ background: c }} />
        <span className="truncate text-[13px] font-semibold text-ink">{src.name}</span>
      </div>
      <div className="mt-0.5 truncate text-[10.5px] text-ink-3">{KIND_LABEL[src.kind] ?? src.kind} · {src.url.replace(/^https?:\/\//, "")}</div>
      <div className="mt-1 truncate text-[11px]">{line}</div>
      <Handle type="source" position={Position.Right} />
    </div>
  );
}

function HubNode({ data }: NodeProps<Node<HubNodeData>>) {
  return (
    <div className="w-[220px] rounded-3xl bg-ink px-5 py-4 text-white shadow-lg">
      <Handle type="target" position={Position.Left} />
      <div className="text-[11px] uppercase tracking-[0.14em] text-white/60">App</div>
      <div className="text-[18px] font-semibold tracking-tight">R.TechnoSprint</div>
      <div className="mt-1 text-[12px] text-white/70">{data.connected} of {data.total} sources connected</div>
      <Handle type="source" position={Position.Right} />
    </div>
  );
}

function AiNode({ data }: NodeProps<Node<AiNodeData>>) {
  return (
    <div className="w-[230px] rounded-2xl border border-line bg-white px-4 py-3 shadow-sm">
      <Handle type="target" position={Position.Left} />
      <div className="text-[11px] uppercase tracking-[0.14em] text-ink-3">AI provider</div>
      <div className="text-[15px] font-semibold text-ink">{data.label}</div>
      <div className="mt-1 text-[11px] text-ink-2">Grouping: <code>{data.tag}</code></div>
      <div className="text-[11px] text-ink-2">Explainers: <code>{data.card}</code></div>
      <div className={`mt-1 text-[11px] ${data.ready ? "text-good" : "text-new"}`}>{data.ready ? "● Ready" : "● Needs a key"}</div>
    </div>
  );
}

type SectionNodeData = { name: string; color: string; count: number; connected: number; w: number; h: number };

/** Tinted background box with the domain's name, behind that domain's sources (By domain layout). */
function SectionNode({ data }: NodeProps<Node<SectionNodeData>>) {
  return (
    <div className="pointer-events-none rounded-3xl border-2" style={{ width: data.w, height: data.h, borderColor: `${data.color}55`, background: `${data.color}0d` }}>
      <div className="flex items-center gap-2 px-5 pt-3 text-[15px] font-semibold text-ink">
        <span className="h-3 w-3 rounded-full" style={{ background: data.color }} />
        {data.name}
        <span className="text-[12px] font-normal text-ink-3">· {data.count} source{data.count === 1 ? "" : "s"} · {data.connected} connected</span>
      </div>
    </div>
  );
}

const nodeTypes = { source: SourceNode, hub: HubNode, ai: AiNode, section: SectionNode };

// By domain layout: one horizontal band per domain (in the user's domain order), sources in a grid inside it.
const COLS = 5, STEP_X = 274, STEP_Y = 104, PAD = 22, HEAD = 46, GAP = 46, NODE_W = 250, NODE_H = 86;
type Section = { name: string; color: string; ids: string[]; connected: number; x: number; y: number; w: number; h: number };

function domainLayout(sources: SourceDef[], domains: DomainDef[]) {
  const names = domains.map((d) => d.name);
  const groups = names.map((n) => ({ name: n, color: domainColor(n), list: sources.filter((s) => s.domain_hint === n) }));
  const other = sources.filter((s) => !names.includes(s.domain_hint));
  if (other.length) groups.push({ name: "Other", color: "#9aa0a6", list: other });
  const pos = new Map<string, { x: number; y: number }>();
  const sections: Section[] = [];
  const width = (COLS - 1) * STEP_X + NODE_W + PAD * 2;
  let y = 0;
  for (const g of groups.filter((g) => g.list.length > 0)) {
    // Connected sources first, then by name.
    const list = [...g.list].sort((a, b) => Number(b.enabled) - Number(a.enabled) || a.name.localeCompare(b.name));
    const rows = Math.ceil(list.length / COLS);
    list.forEach((s, i) => pos.set(s.id, { x: PAD + (i % COLS) * STEP_X, y: y + HEAD + Math.floor(i / COLS) * STEP_Y }));
    const h = HEAD + (rows - 1) * STEP_Y + NODE_H + PAD;
    sections.push({ name: g.name, color: g.color, ids: list.map((s) => s.id), connected: list.filter((s) => s.enabled).length, x: 0, y, w: width, h });
    y += h + GAP;
  }
  return { pos, sections, width, height: Math.max(0, y - GAP) };
}

type Layout = "domain" | "manual";
const LAYOUT_KEY = "rts.pipelineLayout";

const blank = (): SourceDef => ({ id: "", name: "", kind: "rss", url: "https://", domain_hint: useApp.getState().domains[0]?.name ?? "", enabled: false });

/** Right-hand inspector: edit / test / connect / delete a source, or add a new one. */
function Inspector({ draft, isNew, onClose, onSaved }: {
  draft: SourceDef; isNew: boolean; onClose: () => void; onSaved: (list: SourceDef[], focusId?: string) => void;
}) {
  const { showToast, bump, domains } = useApp();
  const DOMAINS = domains.map((d) => d.name);
  const [f, setF] = useState<SourceDef>(draft);
  const [test, setTest] = useState<SourceTest | null>(null);
  const [busy, setBusy] = useState<"" | "test" | "save" | "delete" | "inspect">("");
  const [inspect, setInspect] = useState<JsonInspect | null>(null);
  useEffect(() => { setF(draft); setTest(null); setInspect(null); }, [draft]);

  const map: JsonMap = f.json_map ?? { items: "", title: "", link: "", date: "", summary: "" };
  const setMap = (patch: Partial<JsonMap>) => setF({ ...f, json_map: { ...map, ...patch } });
  const autoDetect = async () => {
    setBusy("inspect");
    try {
      const r = await api.inspectJson(f.url.trim());
      setInspect(r);
      setF({ ...f, json_map: r.suggested });
      showToast(`Found a list of ${r.itemCount} entries. Check the fields, then Test.`);
    } catch (e) { showToast(errText(e)); }
    finally { setBusy(""); }
  };

  const run = async (kind: "test" | "save" | "delete") => {
    setBusy(kind);
    try {
      if (kind === "test") setTest(await api.testSource(f));
      if (kind === "save") {
        const list = isNew ? await api.addSource(f) : await api.updateSource(f);
        const id = isNew ? list[list.length - 1]?.id : f.id;
        onSaved(list, id);
        showToast(isNew ? `Added "${f.name}". Drag from its right dot to R.TechnoSprint to connect it.` : "Source saved");
        bump();
      }
      if (kind === "delete") {
        onSaved(await api.deleteSource(f.id));
        showToast(`Removed "${f.name}"`);
        bump();
        onClose();
      }
    } catch (e) { showToast(errText(e)); }
    finally { setBusy(""); }
  };

  return (
    <div className="flex h-full w-[340px] shrink-0 flex-col border-l border-line bg-white">
      <div className="flex items-center justify-between border-b border-line px-5 py-4">
        <div className="text-[15px] font-semibold">{isNew ? "New source" : "Source"}</div>
        <button className="btn !p-1.5" onClick={onClose} aria-label="Close"><X size={14} /></button>
      </div>
      <div className="flex-1 space-y-3 overflow-y-auto px-5 py-4 text-sm">
        <label className="block text-xs text-ink-3">Name
          <input className="input mt-1 w-full" value={f.name} onChange={(e) => setF({ ...f, name: e.target.value })} placeholder="e.g. My favourite robotics blog" />
        </label>
        <label className="block text-xs text-ink-3">URL
          <input className="input mt-1 w-full" value={f.url} onChange={(e) => setF({ ...f, url: e.target.value })} placeholder="https://example.com/feed.xml" />
        </label>
        <label className="block text-xs text-ink-3">Type
          <select className="input mt-1 w-full" value={f.kind} onChange={(e) => setF({ ...f, kind: e.target.value })}>
            {Object.entries(KIND_LABEL).map(([k, v]) => <option key={k} value={k}>{v}</option>)}
          </select>
        </label>
        <div className="text-xs text-ink-3">Domain
          <div className="mt-1 flex gap-1">
            {DOMAINS.map((d) => (
              <button key={d} onClick={() => setF({ ...f, domain_hint: d })}
                className={`flex items-center gap-1.5 rounded-full border px-2.5 py-1 text-[12px] ${f.domain_hint === d ? "border-ink bg-ink text-white" : "border-line text-ink-2"}`}>
                <span className="h-2 w-2 rounded-full" style={{ background: domainColor(d) }} />{d}
              </button>
            ))}
          </div>
        </div>
        {f.kind === "rss" && <p className="text-[11px] text-ink-3">Most blogs and news sites have a feed at <code>/feed</code>, <code>/rss</code> or <code>/feed.xml</code>.</p>}
        {f.kind === "json" && (
          <div className="space-y-2.5 rounded-2xl border border-line bg-panel-2/60 p-3">
            <div className="flex items-center justify-between gap-2">
              <div className="text-[12px] font-semibold text-ink">JSON mapping</div>
              <button className="btn !py-1 !text-[12px]" disabled={busy !== "" || !f.url.startsWith("http")} onClick={autoDetect}>
                {busy === "inspect" ? "Reading…" : "Auto-detect"}
              </button>
            </div>
            <p className="text-[11px] leading-snug text-ink-3">
              Paste the API URL, click Auto-detect, then check the fields. Paths use dots (<code>data.items</code>, <code>author.name</code>).
              The link can be a template like <code>{"https://site.com/p/{id}"}</code>. <code>{"{since}"}</code> in the URL becomes the date 21 days ago.
              Public APIs only (no API keys).
            </p>
            {([
              ["items", "List of entries (empty = the JSON itself is the list)", "data.articles"],
              ["title", "Title *", "title"],
              ["link", "Link or link template *", "url  or  https://site.com/p/{id}"],
              ["date", "Date (optional)", "published_at"],
              ["summary", "Summary (optional)", "description"],
            ] as [keyof JsonMap, string, string][]).map(([k, label, ph]) => (
              <label key={k} className="block text-[11px] text-ink-3">{label}
                <input className="input mt-0.5 w-full !py-1.5 font-mono !text-[12px]" value={map[k]} placeholder={ph} onChange={(e) => setMap({ [k]: e.target.value })} />
              </label>
            ))}
            {inspect && inspect.preview.length > 0 && (
              <details className="text-[11px] text-ink-2" open>
                <summary className="cursor-pointer text-ink-3">Fields in the first entry ({inspect.itemCount} entries found)</summary>
                <div className="mt-1 max-h-40 overflow-y-auto rounded-lg border border-line bg-white">
                  {inspect.preview.map(([k, v]) => (
                    <div key={k} className="flex gap-2 border-b border-line/60 px-2 py-1 last:border-0">
                      <code className="shrink-0 text-ink">{k}</code><span className="truncate text-ink-3">{v}</span>
                    </div>
                  ))}
                </div>
              </details>
            )}
          </div>
        )}

        <button className="btn w-full justify-center" disabled={busy !== ""} onClick={() => run("test")}>{busy === "test" ? "Testing…" : "Test this source"}</button>
        {test && (
          <div className={`rounded-xl border px-3 py-2 text-xs ${test.ok ? "border-good/30 bg-good/5" : "border-bad/30 bg-bad/5"}`}>
            <div className="flex items-center gap-1.5 font-medium">
              {test.ok ? <CheckCircle2 size={13} className="text-good" /> : <CircleAlert size={13} className="text-bad" />}
              {test.ok ? `Works: ${test.count} items found` : "Didn't work"}
            </div>
            {test.error && <div className="mt-1 text-ink-2">{test.error}</div>}
            {test.sample.length > 0 && <ul className="mt-1.5 list-disc space-y-0.5 pl-4 text-ink-2">{test.sample.map((t) => <li key={t}>{t}</li>)}</ul>}
          </div>
        )}

        {!isNew && (
          <label className="flex items-center gap-2 pt-1 text-sm">
            <input type="checkbox" className="h-4 w-4 accent-[#1b1c1f]" checked={f.enabled} onChange={(e) => setF({ ...f, enabled: e.target.checked })} />
            Connected (fetched on Refresh)
          </label>
        )}
      </div>
      <div className="flex items-center gap-2 border-t border-line px-5 py-3">
        <button className="btn btn-primary flex-1 justify-center" disabled={busy !== ""} onClick={() => run("save")}>{isNew ? "Add node" : "Save"}</button>
        {!isNew && <button className="btn" disabled={busy !== ""} onClick={() => run("delete")} aria-label="Delete source"><Trash2 size={14} /></button>}
      </div>
    </div>
  );
}

function PipelineInner() {
  const { showToast, bump, version } = useApp();
  const [view, setView] = useState<SettingsView | null>(null);
  const [sources, setSources] = useState<SourceDef[]>([]);
  const [statuses, setStatuses] = useState<SourceStatus[]>([]);
  const [selected, setSelected] = useState<string | null>(null);
  const [draftNew, setDraftNew] = useState<SourceDef | null>(null);
  const [mode, setMode] = useState<"2d" | "3d">("2d");
  const [aiOpen, setAiOpen] = useState(false);
  const [removeOpen, setRemoveOpen] = useState(false);
  const { domains } = useApp();
  // Layout choice is remembered on this computer (By domain is the default).
  const [layout, setLayoutState] = useState<Layout>(() => (localStorage.getItem(LAYOUT_KEY) === "manual" ? "manual" : "domain"));
  const setLayout = (l: Layout) => { localStorage.setItem(LAYOUT_KEY, l); setLayoutState(l); };
  const { fitView } = useReactFlow();
  // Re-frame the graph when the layout changes.
  useEffect(() => { const t = setTimeout(() => fitView({ padding: 0.12, duration: 300 }), 60); return () => clearTimeout(t); }, [layout, fitView]);

  useEffect(() => {
    api.settings().then((v) => { setView(v); setSources(v.sources); });
    api.sourceStatuses().then(setStatuses).catch(() => {});
  }, [version]);

  const statusById = useMemo(() => new Map(statuses.map((s) => [s.id, s])), [statuses]);
  const connected = sources.filter((s) => s.enabled).length;

  const auto = useMemo(() => domainLayout(sources, domains), [sources, domains]);

  const buildNodes = useCallback((): Node[] => {
    const byDomain = layout === "domain";
    // Manual: saved positions; a source never placed by hand starts at its domain-layout spot.
    const posOf = (s: SourceDef) => {
      const a = auto.pos.get(s.id) ?? { x: 0, y: 0 };
      return byDomain ? a : { x: s.x ?? a.x, y: s.y ?? a.y };
    };
    const ps = sources.map(posOf);
    const ys = ps.map((p) => p.y);
    const midY = byDomain ? auto.height / 2 - 40 : ys.length ? (Math.min(...ys) + Math.max(...ys)) / 2 : 0;
    const maxX = byDomain ? auto.width - NODE_W : Math.max(0, ...ps.map((p) => p.x));
    const nodes: Node[] = byDomain
      ? auto.sections.map((sec) => ({
          id: `section-${sec.name}`, type: "section", position: { x: sec.x, y: sec.y }, zIndex: -1, style: { pointerEvents: "none" },
          draggable: false, selectable: false, focusable: false, deletable: false,
          data: { name: sec.name, color: sec.color, count: sec.ids.length, connected: sec.connected, w: sec.w, h: sec.h },
        }))
      : [];
    nodes.push(...sources.map((s, i) => ({
      id: s.id, type: "source", position: ps[i], draggable: !byDomain,
      data: { src: s, status: statusById.get(s.id), selected: selected === s.id }, deletable: false,
    })));
    nodes.push({ id: HUB_ID, type: "hub", position: { x: maxX + 440, y: midY - 10 }, data: { connected, total: sources.length }, deletable: false });
    nodes.push({
      id: AI_ID, type: "ai", position: { x: maxX + 760, y: midY - 14 }, deletable: false,
      data: { label: view?.providerLabel ?? "AI", tag: view?.tagModel ?? "", card: view?.cardModel ?? "", ready: view?.hasKey ?? false },
    });
    return nodes;
  }, [sources, statusById, selected, connected, view, layout, auto]);

  const buildEdges = useCallback((): Edge[] => [
    ...sources.filter((s) => s.enabled).map((s) => ({
      id: `e-${s.id}`, source: s.id, target: HUB_ID, style: { stroke: domainColor(s.domain_hint), strokeWidth: 1.6 },
    })),
    { id: "e-hub-ai", source: HUB_ID, target: AI_ID, deletable: false, animated: true, style: { stroke: "#1b1c1f", strokeWidth: 2 } },
  ], [sources]);

  const [nodes, setNodes, onNodesChange] = useNodesState<Node>([]);
  const [edges, setEdges, onEdgesChange] = useEdgesState<Edge>([]);
  useEffect(() => { setNodes(buildNodes()); }, [buildNodes, setNodes]);
  useEffect(() => { setEdges(buildEdges()); }, [buildEdges, setEdges]);

  const save = async (s: SourceDef, msg?: string) => {
    try {
      setSources(await api.updateSource(s));
      if (msg) showToast(msg);
      bump();
    } catch (e) { showToast(errText(e)); }
  };

  const onConnect = (c: Connection) => {
    const src = sources.find((s) => s.id === c.source);
    if (!src || c.target !== HUB_ID) { showToast("Connect a source's right dot to the R.TechnoSprint node."); return; }
    if (!src.enabled) save({ ...src, enabled: true }, `Connected "${src.name}". It will be fetched on the next Refresh.`);
  };

  const onEdgesDelete = (deleted: Edge[]) => {
    for (const e of deleted) {
      const src = sources.find((s) => s.id === e.source);
      if (src && src.enabled) save({ ...src, enabled: false }, `Disconnected "${src.name}"`);
    }
  };

  const selectedSrc = sources.find((s) => s.id === selected) ?? null;

  return (
    <div className="card overflow-hidden !p-0">
      {aiOpen && <Suspense fallback={null}><AiSources onClose={() => setAiOpen(false)} /></Suspense>}
      {removeOpen && (
        <Suspense fallback={null}>
          <RemoveSources sources={sources} statuses={statuses} onClose={() => setRemoveOpen(false)}
            onDeleted={(list) => { setSources(list); if (selected && !list.some((s) => s.id === selected)) setSelected(null); }} />
        </Suspense>
      )}
      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-3 border-b border-line px-5 py-3">
        <div className="min-w-[280px] flex-1">
          <div className="text-[17px] font-semibold tracking-tight">Sources pipeline</div>
          <div className="text-xs text-ink-3">
            {connected} of {sources.length} sources connected. Drag from a source's right dot to R.TechnoSprint to connect it; select a line and press Delete to disconnect.
            {layout === "domain" ? " Sources are grouped by domain; choose Manual to arrange them by hand." : " Drag sources to arrange them; positions are saved."}
          </div>
        </div>
        {/* Every control: same height (36px), one-line label, never squeezed. */}
        <div className="flex flex-wrap items-center gap-2 [&>*]:h-9 [&>*]:shrink-0 [&_button]:whitespace-nowrap">
          <div className="flex items-center gap-1 rounded-full border border-line p-0.5 text-[13px]">
            {(["2d", "3d"] as const).map((m) => (
              <button key={m} onClick={() => setMode(m)} className={`flex h-full items-center gap-1 rounded-full px-3 ${mode === m ? "bg-ink text-white" : "text-ink-2"}`}>
                {m === "3d" && <Box size={12} />}{m.toUpperCase()}
              </button>
            ))}
          </div>
          {mode === "2d" && (
            <div className="flex items-center gap-1 rounded-full border border-line p-0.5 text-[13px]" title="How sources are placed in the graph">
              <button onClick={() => setLayout("domain")} className={`flex h-full items-center gap-1 rounded-full px-3 ${layout === "domain" ? "bg-ink text-white" : "text-ink-2"}`}>
                <LayoutGrid size={12} /> By domain
              </button>
              <button onClick={() => setLayout("manual")} className={`flex h-full items-center gap-1 rounded-full px-3 ${layout === "manual" ? "bg-ink text-white" : "text-ink-2"}`}>
                <Move size={12} /> Manual
              </button>
            </div>
          )}
          <button className="btn !py-0" onClick={async () => { const v = await api.resetSources(); setSources(v.sources); bump(); showToast("Sources reset to defaults"); }}>
            <RotateCcw size={14} /> Reset
          </button>
          <button className="btn !py-0" onClick={() => setRemoveOpen(true)} disabled={sources.length === 0}><Trash2 size={14} /> Remove sources</button>
          <button className="btn !py-0" onClick={() => setAiOpen(true)}><Sparkle size={14} /> Add with AI</button>
          <button className="btn btn-primary !py-0" onClick={() => { setSelected(null); setDraftNew(blank()); }}><Plus size={14} /> Add source</button>
        </div>
      </div>
      <div className="flex h-[640px]">
        <div className="min-w-0 flex-1">
          {mode === "2d" ? (
            <ReactFlow
              nodes={nodes} edges={edges} nodeTypes={nodeTypes}
              onNodesChange={onNodesChange} onEdgesChange={onEdgesChange}
              onConnect={onConnect} onEdgesDelete={onEdgesDelete}
              onNodeClick={(_, n) => { if (n.type === "source") { setDraftNew(null); setSelected(n.id); } }}
              onPaneClick={() => setSelected(null)}
              onNodeDragStop={(_, n) => {
                if (layout !== "manual") return;
                const s = sources.find((x) => x.id === n.id);
                if (s) save({ ...s, x: Math.round(n.position.x), y: Math.round(n.position.y) });
              }}
              deleteKeyCode={["Delete", "Backspace"]}
              fitView fitViewOptions={{ padding: 0.12 }} minZoom={0.2} maxZoom={1.6}
              proOptions={{ hideAttribution: true }}
            >
              <Background variant={BackgroundVariant.Dots} gap={22} size={1.2} color="#d5d8dd" />
              <Controls showInteractive={false} position="bottom-left" />
              <Panel position="bottom-right" className="rounded-xl border border-line bg-white/90 px-3 py-2 text-[11px] text-ink-2">
                <span className="text-good">✓</span> fetched OK · <span className="text-bad">✕</span> error · dashed = not connected
              </Panel>
            </ReactFlow>
          ) : (
            <Suspense fallback={<div className="skeleton m-6 h-[580px]" />}>
              <Pipeline3D sources={sources} statuses={statuses} aiLabel={view?.providerLabel ?? "AI"}
                onPick={(id) => { setMode("2d"); setDraftNew(null); setSelected(id); }} />
            </Suspense>
          )}
        </div>
        {(draftNew || selectedSrc) && (
          <Inspector
            draft={draftNew ?? selectedSrc!} isNew={!!draftNew}
            onClose={() => { setDraftNew(null); setSelected(null); }}
            onSaved={(list, focusId) => {
              setSources(list);
              if (draftNew && focusId) {
                // A new source has no saved position, so it appears in its domain's section
                // (in Manual mode too, until it is dragged). Select it.
                setDraftNew(null);
                setSelected(focusId);
              }
            }}
          />
        )}
      </div>
    </div>
  );
}

export default function Pipeline() {
  return <ReactFlowProvider><PipelineInner /></ReactFlowProvider>;
}
