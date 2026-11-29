import { useEffect, useState } from "react";
import { CheckCircle2, KeyRound, Plus, Save, Trash2 } from "lucide-react";
import { api, errText, usd, type KeyStatus, type ModelPrice, type ProviderId, type SettingsView } from "../api";
import { useApp } from "../store";
import { SectionTitle } from "../components/ui";
import Pipeline from "./Pipeline";
import { DomainsEditor, ExplainerEditor } from "./SettingsDomains";

interface ProviderInfo {
  id: ProviderId; name: string; price: string; points: string[];
  keyUrl?: string; keyLabel?: string; placeholder: string; keyOptional?: boolean;
}

const PROVIDERS: ProviderInfo[] = [
  {
    id: "claude", name: "Claude", price: "Paid",
    points: ["Best topic grouping and explainers", "Paid per use (see Prices)", "Prompts are not used for training"],
    keyUrl: "https://platform.claude.com/settings/keys", keyLabel: "platform.claude.com", placeholder: "sk-ant-…",
  },
  {
    id: "gemini", name: "Gemini", price: "Free tier or paid",
    points: ["Free tier needs no billing", "Free limits are small and can change",
      "Free-tier prompts may be used by Google to improve its products (varies by model)"],
    keyUrl: "https://aistudio.google.com/apikey", keyLabel: "aistudio.google.com", placeholder: "AIza…",
  },
  {
    id: "local", name: "Local / OpenAI-compatible", price: "Free on your machine",
    points: ["Ollama, LM Studio or vLLM on this PC (e.g. Qwen)", "Or a hosted OpenAI-compatible API (e.g. Kimi, OpenRouter)",
      "Nothing leaves your computer when run locally"],
    placeholder: "Optional API key (hosted services only)", keyOptional: true,
  },
  {
    id: "groq", name: "Groq", price: "Free tier or paid",
    points: ["Very fast cloud inference (open models such as gpt-oss)", "Free tier with per-minute limits; paid per use",
      "Large refreshes may hit the rate limit; the rest wait for the next refresh"],
    keyUrl: "https://console.groq.com/keys", keyLabel: "console.groq.com", placeholder: "gsk_…",
  },
  {
    id: "deepseek", name: "DeepSeek", price: "Paid, low cost",
    points: ["Low-cost cloud models (deepseek-flash, v4-pro)", "Prepaid balance; off-peak hours cost half",
      "Servers are in China; check DeepSeek's privacy policy"],
    keyUrl: "https://platform.deepseek.com/api_keys", keyLabel: "platform.deepseek.com", placeholder: "sk-…",
  },
];

/** Model pickers for hosted providers whose server address is fixed. */
const HOSTED_MODELS: Partial<Record<ProviderId, {
  list: (s: SettingsView) => string[];
  tag: keyof SettingsView["settings"]; card: keyof SettingsView["settings"]; note: string;
}>> = {
  groq: {
    list: (s) => s.groqModels, tag: "groqTagModel", card: "groqCardModel",
    note: "gpt-oss models give strict JSON output. Groq sends 10 articles per request to stay under its per-minute limits.",
  },
  deepseek: {
    list: (s) => s.deepseekModels, tag: "deepseekTagModel", card: "deepseekCardModel",
    note: "Grouping runs with thinking off (fast, cheap); explainers use thinking. Spend is recorded at peak rates; off-peak is half.",
  },
};

function keyOf(s: SettingsView, id: ProviderId): KeyStatus {
  return { claude: s.claudeKey, gemini: s.geminiKey, local: s.localKey, groq: s.groqKey, deepseek: s.deepseekKey }[id];
}

function KeyRow({ provider, status, onSaved }: { provider: ProviderInfo; status: KeyStatus; onSaved: (v: SettingsView) => void }) {
  const { showToast, bump } = useApp();
  const [key, setKey] = useState("");
  const [busy, setBusy] = useState(false);
  const save = async () => {
    setBusy(true);
    try {
      if (key.trim()) await api.testKey(provider.id, key.trim());
      onSaved(await api.saveKey(provider.id, key.trim()));
      setKey("");
      showToast(key.trim() ? `${provider.name} key verified and saved` : `${provider.name} key removed`);
      bump();
    } catch (e) { showToast(`${provider.name} key check failed: ${errText(e)}`); }
    finally { setBusy(false); }
  };
  return (
    <div>
      <div className="mb-1 text-xs text-ink-3">
        {provider.keyOptional ? "API key (optional)" : <>API key. Get one at <button className="text-ink underline" onClick={() => api.open(provider.keyUrl!)}>{provider.keyLabel}</button></>}
      </div>
      <div className="flex items-center gap-2">
        <input className="input flex-1" type="password"
          placeholder={status.hasKey ? `Key saved (${status.hint})${status.fromEnv ? " from environment" : ""}. Paste to replace.` : provider.placeholder}
          value={key} onChange={(e) => setKey(e.target.value)} />
        <button className="btn btn-primary" disabled={busy || (!key.trim() && !status.hasKey)} onClick={save}>
          {busy ? "Checking…" : key.trim() ? <><CheckCircle2 size={15} /> Verify & save</> : "Remove key"}
        </button>
      </div>
    </div>
  );
}

function Field({ label, children }: { label: string; children: React.ReactNode }) {
  return <label className="block text-xs text-ink-3">{label}<div className="mt-1">{children}</div></label>;
}

function PriceTable({ prices, onSave }: { prices: ModelPrice[]; onSave: (p: ModelPrice[]) => void }) {
  const [rows, setRows] = useState(prices);
  useEffect(() => setRows(prices), [prices]);
  const set = (i: number, patch: Partial<ModelPrice>) => setRows(rows.map((r, j) => (j === i ? { ...r, ...patch } : r)));
  return (
    <div>
      <table className="w-full text-sm">
        <thead>
          <tr className="text-left text-[11px] uppercase tracking-wider text-ink-3">
            <th className="pb-2 font-medium">Model id</th><th className="pb-2 font-medium">Input $ / 1M</th><th className="pb-2 font-medium">Output $ / 1M</th><th />
          </tr>
        </thead>
        <tbody>
          {rows.map((r, i) => (
            <tr key={i}>
              <td className="py-1 pr-2"><input className="input w-full" value={r.model} onChange={(e) => set(i, { model: e.target.value })} /></td>
              <td className="py-1 pr-2"><input className="input w-28" type="number" step="0.01" min={0} value={r.input} onChange={(e) => set(i, { input: Number(e.target.value) })} /></td>
              <td className="py-1 pr-2"><input className="input w-28" type="number" step="0.01" min={0} value={r.output} onChange={(e) => set(i, { output: Number(e.target.value) })} /></td>
              <td className="py-1"><button className="btn" aria-label="Remove" onClick={() => setRows(rows.filter((_, j) => j !== i))}><Trash2 size={13} /></button></td>
            </tr>
          ))}
        </tbody>
      </table>
      <div className="mt-2 flex gap-2">
        <button className="btn" onClick={() => setRows([...rows, { model: "", input: 0, output: 0 }])}><Plus size={13} /> Add model</button>
        <button className="btn btn-primary" onClick={() => onSave(rows.filter((r) => r.model.trim()))}><Save size={13} /> Save prices</button>
      </div>
      <p className="mt-2 text-xs text-ink-3">
        Local models not listed cost $0. Defaults were checked on 2026-11-28 (Groq and DeepSeek on 2026-11-29; DeepSeek at peak rates, off-peak is half); Gemini 3.8 Flash doubles to $1.50 / $7.50 on 2027-01-01.
      </p>
    </div>
  );
}

const EMBED_MODELS = ["embeddinggemma", "qwen3-embedding:0.6b", "nomic-embed-text", "all-minilm"];
const MODES: { id: "fast" | "hybrid" | "ai"; name: string; speed: string; note: string }[] = [
  { id: "fast", name: "Fast", speed: "seconds", note: "A small embedding model groups everything. Matched the AI on 80% of articles in tests." },
  { id: "hybrid", name: "Hybrid", speed: "a few minutes", note: "Embeddings group the articles they are sure about; the least certain share goes to the AI." },
  { id: "ai", name: "AI", speed: "slowest", note: "The chat model groups every article (best topic names, slowest with local models)." },
];

/** Settings → Refresh → how new articles are grouped (Fast / Hybrid / AI). */
function GroupingCard({ view, update }: { view: SettingsView; update: (p: Partial<SettingsView["settings"]>, msg?: string) => Promise<void> }) {
  const { showToast } = useApp();
  const st = view.settings;
  const [base, setBase] = useState(st.embedBaseUrl);
  const [model, setModel] = useState(st.embedModel);
  const [share, setShare] = useState(Math.round(st.hybridAiShare * 100));
  const [testing, setTesting] = useState(false);
  useEffect(() => { setBase(st.embedBaseUrl); setModel(st.embedModel); setShare(Math.round(st.hybridAiShare * 100)); }, [st.embedBaseUrl, st.embedModel, st.hybridAiShare]);
  const test = async () => {
    setTesting(true);
    try {
      await update({ embedBaseUrl: base.trim(), embedModel: model.trim() });
      showToast(await api.testEmbedder(base.trim(), model.trim()));
    } catch (e) { showToast(`Embedding check failed: ${errText(e)}`); }
    finally { setTesting(false); }
  };
  return (
    <div className="card max-w-5xl p-6">
      <SectionTitle>How new articles are grouped</SectionTitle>
      <div className="grid gap-3 md:grid-cols-3">
        {MODES.map((m) => {
          const on = st.groupingMode === m.id;
          return (
            <button key={m.id} onClick={() => !on && update({ groupingMode: m.id }, `Grouping: ${m.name}`)}
              className={`rounded-2xl border p-4 text-left transition ${on ? "border-ink ring-2 ring-ink/10" : "border-line hover:border-ink-3"}`}>
              <div className="flex items-center justify-between"><span className="text-[15px] font-semibold">{m.name}</span>
                <span className={`text-[11px] ${on ? "font-semibold text-ink" : "text-ink-3"}`}>{on ? "● In use" : "Use"}</span></div>
              <div className="mt-0.5 text-xs text-ink-2">Speed: {m.speed}</div>
              <p className="mt-2 text-xs text-ink-2">{m.note}</p>
            </button>
          );
        })}
      </div>

      {st.groupingMode !== "ai" && (
        <div className="mt-5 space-y-3 border-t border-line pt-4">
          <div className="text-sm font-semibold">Embedding model (runs in Ollama on this computer)</div>
          <div className="grid gap-3 md:grid-cols-[1fr_1fr_auto]">
            <label className="text-xs text-ink-3">Model
              <input className="input mt-1 w-full" list="embed-models" value={model} onChange={(e) => setModel(e.target.value)} />
              <datalist id="embed-models">{EMBED_MODELS.map((m) => <option key={m} value={m} />)}</datalist>
            </label>
            <label className="text-xs text-ink-3">Ollama address
              <input className="input mt-1 w-full" value={base} onChange={(e) => setBase(e.target.value)} placeholder="http://localhost:11434" />
            </label>
            <button className="btn btn-primary self-end" disabled={testing} onClick={test}>{testing ? "Testing…" : "Save & test"}</button>
          </div>
          <p className="text-xs text-ink-3">
            First time: install Ollama and run <code>ollama pull {model || "embeddinggemma"}</code>. In tests on real data,
            <b> embeddinggemma</b> was fastest and most accurate. Without a working embedding model the app falls back to AI grouping.
          </p>
          {st.groupingMode === "hybrid" && (
            <label className="flex flex-wrap items-center gap-3 text-sm">
              Share of new articles sent to the AI (least certain first)
              <input type="range" min={10} max={70} step={5} value={share} onChange={(e) => setShare(Number(e.target.value))} />
              <b>{share}%</b>
              <button className="btn" onClick={() => update({ hybridAiShare: share / 100 }, "Saved")}><Save size={14} /> Save</button>
            </label>
          )}
        </div>
      )}

      {st.groupingMode !== "fast" && (
        <label className="mt-4 flex items-center gap-2 border-t border-line pt-4 text-sm">
          <input type="checkbox" className="h-4 w-4 accent-[#1b1c1f]" checked={st.aiNoThink} onChange={(e) => update({ aiNoThink: e.target.checked }, "Saved")} />
          Faster AI grouping: ask local Qwen3-type models to skip their hidden “thinking” (explainers keep it)
        </label>
      )}
    </div>
  );
}

type Tab = "sources" | "domains" | "ai" | "explainer" | "prices" | "refresh";
const TABS: [Tab, string][] = [
  ["sources", "Sources pipeline"], ["domains", "Domains"], ["ai", "AI provider"],
  ["explainer", "Explainer"], ["prices", "Prices"], ["refresh", "Refresh"],
];

export default function Settings() {
  const { showToast, bump } = useApp();
  const [s, setS] = useState<SettingsView | null>(null);
  const [max, setMax] = useState(150);
  const [retention, setRetention] = useState(60);
  const [local, setLocal] = useState({ url: "", tag: "", card: "" });
  const [testing, setTesting] = useState(false);
  const [tab, setTab] = useState<Tab>("sources");

  useEffect(() => {
    api.settings().then((v) => {
      setS(v); setMax(v.settings.maxItemsPerRefresh); setRetention(v.settings.retentionDays);
      setLocal({ url: v.settings.localBaseUrl, tag: v.settings.localTagModel, card: v.settings.localCardModel });
    });
  }, []);
  if (!s) return <div className="skeleton h-64" />;

  const update = async (patch: Partial<SettingsView["settings"]>, msg?: string) => {
    setS(await api.saveSettings({ ...s.settings, ...patch }));
    if (msg) showToast(msg);
    bump();
  };
  const active = PROVIDERS.find((p) => p.id === s.settings.provider) ?? PROVIDERS[0];

  const testLocal = async () => {
    setTesting(true);
    try {
      await update({ localBaseUrl: local.url.trim(), localTagModel: local.tag.trim(), localCardModel: local.card.trim() });
      await api.testKey("local");
      showToast(`Connected: ${local.tag} answered at ${local.url}`);
    } catch (e) { showToast(`Connection failed: ${errText(e)}`); }
    finally { setTesting(false); }
  };

  return (
    <div className="space-y-5">
      <div className="flex gap-1 text-[14px]">
        {TABS.map(([t, label]) => (
          <button key={t} onClick={() => setTab(t)}
            className={`rounded-full px-4 py-1.5 transition ${tab === t ? "bg-ink text-white" : "text-ink-2 hover:bg-panel-2"}`}>
            {label}
          </button>
        ))}
      </div>

      {tab === "sources" && <Pipeline />}

      {tab === "domains" && <DomainsEditor view={s} onSaved={setS} />}

      {tab === "explainer" && <ExplainerEditor view={s} onSave={(explainerPrompt) => update({ explainerPrompt }, "Explainer prompt saved")} />}

      {tab === "ai" && <div className="card max-w-5xl p-6">
        <SectionTitle>AI provider</SectionTitle>
        <p className="mb-3 text-sm text-ink-2">
          The provider sorts new articles into domains and topics, and writes article explainers. Keys stay on this computer, in files only your user can read.
        </p>
        <div className="grid gap-3 md:grid-cols-3">
          {PROVIDERS.map((p) => {
            const isActive = s.settings.provider === p.id;
            const status = keyOf(s, p.id);
            return (
              <button key={p.id} onClick={() => !isActive && update({ provider: p.id }, `Switched to ${p.name}`)}
                className={`rounded-2xl border p-4 text-left transition ${isActive ? "border-ink ring-2 ring-ink/10" : "border-line bg-white hover:border-ink-3"}`}>
                <div className="flex items-center justify-between gap-2">
                  <span className="text-[15px] font-semibold">{p.name}</span>
                  <span className={`shrink-0 text-[11px] ${isActive ? "font-semibold text-ink" : "text-ink-3"}`}>{isActive ? "● In use" : "Use"}</span>
                </div>
                <div className="mt-0.5 text-xs text-ink-2">{p.price}</div>
                <ul className="mt-2 space-y-1 text-xs text-ink-2">{p.points.map((x) => <li key={x}>• {x}</li>)}</ul>
                {!p.keyOptional && (
                  <div className={`mt-2 text-[11px] ${status.hasKey ? "text-good" : "text-new"}`}>{status.hasKey ? `Key saved ${status.hint ?? ""}` : "No key yet"}</div>
                )}
              </button>
            );
          })}
        </div>

        <div className="mt-5 space-y-4 border-t border-line pt-4">
          <div className="text-sm font-semibold">{active.name} settings</div>

          {active.id === "local" && (
            <div className="space-y-3">
              <Field label="Server URL (OpenAI-compatible, ends with /v1)">
                <input className="input w-full" value={local.url} onChange={(e) => setLocal({ ...local, url: e.target.value })} placeholder="http://localhost:11434/v1" />
              </Field>
              <div className="grid gap-3 md:grid-cols-2">
                <Field label="Model for grouping items"><input className="input w-full" value={local.tag} onChange={(e) => setLocal({ ...local, tag: e.target.value })} placeholder="qwen3:8b" /></Field>
                <Field label="Model for article explainers"><input className="input w-full" value={local.card} onChange={(e) => setLocal({ ...local, card: e.target.value })} placeholder="qwen3:8b" /></Field>
              </div>
              <button className="btn btn-primary" disabled={testing} onClick={testLocal}>{testing ? "Testing…" : "Save & test connection"}</button>
              <div className="rounded-xl border border-line bg-panel-2 p-4 text-xs leading-relaxed text-ink-2">
                <b className="text-ink">Run a model on your own computer</b> (free, private):
                <ol className="mt-1 list-decimal space-y-0.5 pl-4">
                  <li>Install a local model server such as Ollama (ollama.com) or LM Studio (lmstudio.ai).</li>
                  <li>Download a model, for example <code>ollama pull qwen3:8b</code>. Pick a size that fits your graphics memory: about 8 GB for 7–8B models, 16 GB for up to ~14B.</li>
                  <li>Enter the server URL and model name above and click <b>Save &amp; test connection</b>. Ollama's URL is <code>http://localhost:11434/v1</code>; LM Studio's is usually <code>http://localhost:1234/v1</code>.</li>
                </ol>
                Local models often have a small context window, so the app sends 8 items per request. Raising the server's context length (for Ollama: <code>OLLAMA_CONTEXT_LENGTH=16384</code>) gives better results.
                <div className="mt-2"><b className="text-ink">Use a hosted service</b> (e.g. Kimi, OpenRouter; Groq and DeepSeek have their own cards): enter its OpenAI-compatible base URL and model id, save its API key below, and add its price under <b>Prices</b>.</div>
              </div>
            </div>
          )}

          {active.id === "gemini" && (
            <div className="space-y-3">
              <label className="flex items-center gap-2 text-sm">
                <input type="checkbox" className="h-4 w-4 accent-[#1b1c1f]" checked={s.settings.geminiFreeTier}
                  onChange={(e) => update({ geminiFreeTier: e.target.checked }, "Saved")} />
                I use the Gemini free tier (record cost as $0)
              </label>
              <div className="grid gap-3 md:grid-cols-2">
                <Field label="Model for grouping items">
                  <select className="input w-full" value={s.settings.geminiTagModel} onChange={(e) => update({ geminiTagModel: e.target.value }, "Saved")}>
                    {s.geminiModels.map((m) => <option key={m} value={m}>{m}</option>)}
                  </select>
                </Field>
                <Field label="Model for article explainers">
                  <select className="input w-full" value={s.settings.geminiCardModel} onChange={(e) => update({ geminiCardModel: e.target.value }, "Saved")}>
                    {s.geminiModels.map((m) => <option key={m} value={m}>{m}</option>)}
                  </select>
                </Field>
              </div>
            </div>
          )}

          {HOSTED_MODELS[active.id] && (() => {
            const h = HOSTED_MODELS[active.id]!;
            const opts = (cur: string) => [...new Set([cur, ...h.list(s)])];
            return (
              <div className="space-y-2">
                <div className="grid gap-3 md:grid-cols-2">
                  <Field label="Model for grouping items">
                    <select className="input w-full" value={String(s.settings[h.tag])} onChange={(e) => update({ [h.tag]: e.target.value }, "Saved")}>
                      {opts(String(s.settings[h.tag])).map((m) => <option key={m} value={m}>{m}</option>)}
                    </select>
                  </Field>
                  <Field label="Model for article explainers">
                    <select className="input w-full" value={String(s.settings[h.card])} onChange={(e) => update({ [h.card]: e.target.value }, "Saved")}>
                      {opts(String(s.settings[h.card])).map((m) => <option key={m} value={m}>{m}</option>)}
                    </select>
                  </Field>
                </div>
                <p className="text-xs text-ink-3">{h.note}</p>
              </div>
            );
          })()}

          <KeyRow provider={active} status={keyOf(s, active.id)} onSaved={setS} />

          <div className="text-xs text-ink-3">
            In use: <b className="text-ink-2">{s.providerLabel}</b> · grouping <code>{s.tagModel}</code> · explainers <code>{s.cardModel}</code> ·
            AI spend so far: <b className="text-ink-2">{usd(s.totalCostUsd)}</b>
          </div>
        </div>
      </div>}

      {tab === "prices" && <div className="card max-w-4xl p-6">
        <SectionTitle>Model prices</SectionTitle>
        <PriceTable prices={s.settings.prices} onSave={(prices) => update({ prices }, "Prices saved")} />
      </div>}

      {tab === "refresh" && <GroupingCard view={s} update={update} />}

      {tab === "refresh" && <div className="card max-w-4xl p-6">
        <SectionTitle>Refresh</SectionTitle>
        <label className="flex items-center gap-3 text-sm">
          Max new items tagged per refresh
          <input className="input w-24" type="number" min={20} max={1000} value={max} onChange={(e) => setMax(Number(e.target.value))} />
          <button className="btn" onClick={() => update({ maxItemsPerRefresh: Math.max(20, max) }, "Saved")}><Save size={14} /> Save</button>
        </label>
        <p className="mt-2 text-xs text-ink-3">Items are sent in batches (20 per request; 8 for local models). Items over the limit wait for the next refresh.</p>

        <div className="mt-6 border-t border-line pt-5">
          <div className="text-[15px] font-semibold">Keep articles for</div>
          <label className="mt-2 flex items-center gap-3 text-sm">
            <input className="input w-24" type="number" min={0} max={3650} value={retention} onChange={(e) => setRetention(Number(e.target.value))} />
            days after they were fetched
            <button className="btn" onClick={() => update({ retentionDays: Math.max(0, Math.round(retention)) }, "Saved")}><Save size={14} /> Save</button>
          </label>
          <p className="mt-2 text-xs text-ink-3">
            Older articles are deleted at app start and after each refresh, except the ones in <b>My Bucket</b> (marked Done). 0 = keep everything.
          </p>
        </div>
      </div>}

      <p className="flex items-center gap-2 text-[11px] text-ink-3">
        <KeyRound size={12} /> Keys can also come from ANTHROPIC_API_KEY, GEMINI_API_KEY, GROQ_API_KEY, DEEPSEEK_API_KEY or OPENAI_COMPAT_API_KEY.
      </p>
    </div>
  );
}
