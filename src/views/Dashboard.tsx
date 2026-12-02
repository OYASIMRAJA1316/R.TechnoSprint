import { useEffect, useMemo, useState } from "react";
import { CheckCheck, KeyRound, Trash2 } from "lucide-react";
import { ConfirmDialog } from "../components/ListTools";
import { api, errText, fmtDate, usd, type Dashboard as D } from "../api";
import { useApp } from "../store";
import { EChart, Empty, ItemRow, SectionTitle, TopicChip, chartInk, chartLine, chartText, domainColor, tooltipStyle } from "../components/ui";

function Stat({ label, value, accent }: { label: string; value: string | number; accent?: string }) {
  return (
    <div className="card px-4 py-3">
      <div className="text-[11px] uppercase tracking-wider text-ink-3">{label}</div>
      <div className="mt-1 text-2xl font-bold" style={accent ? { color: accent } : undefined}>{value}</div>
    </div>
  );
}

/** Provider-neutral AI card: which AI is active, and spend per provider/model. */
function AiUsage({ d, onSettings }: { d: D; onSettings: () => void }) {
  const a = d.activeAi;
  const { bump, showToast } = useApp();
  const [confirmClear, setConfirmClear] = useState(false);
  const clear = async () => {
    setConfirmClear(false);
    try { await api.clearUsage(); showToast("AI usage cleared"); bump(); }
    catch (e) { showToast(`Could not clear usage: ${errText(e)}`); }
  };
  return (
    <div className="card p-5">
      <SectionTitle right={
        <div className="flex items-center gap-4">
          {d.spend.length > 0 && (
            <button className="flex items-center gap-1 text-[13px] font-medium text-ink-2 hover:text-bad hover:underline" onClick={() => setConfirmClear(true)}>
              <Trash2 size={13} /> Clear usage
            </button>
          )}
          <button className="text-[13px] font-medium text-ink hover:underline" onClick={onSettings}>Change →</button>
        </div>
      }>AI provider & usage</SectionTitle>
      {confirmClear && (
        <ConfirmDialog
          title="Clear AI usage?"
          body={<>This resets runs, tokens and cost for every model, and <b>AI spend (total)</b> to $0. Articles, explainers and topics are not affected. It can't be undone.</>}
          confirmLabel="Clear usage"
          onConfirm={clear}
          onCancel={() => setConfirmClear(false)}
        />
      )}
      <div className="flex flex-wrap items-center gap-x-6 gap-y-1 text-sm">
        <span><span className="text-ink-3">In use:</span> <b>{a.label}</b></span>
        <span><span className="text-ink-3">Grouping:</span> <code>{a.tagModel}</code></span>
        <span><span className="text-ink-3">Explainers:</span> <code>{a.cardModel}</code></span>
        <span className={a.ready ? "text-good" : "text-new"}>{a.ready ? "● Ready" : "● Needs a key"}</span>
        {a.free && <span className="text-ink-3">$0 pricing</span>}
      </div>
      {d.spend.length > 0 ? (
        <table className="mt-4 w-full text-sm">
          <thead>
            <tr className="text-left text-[11px] uppercase tracking-wider text-ink-3">
              <th className="pb-2 font-medium">Provider</th><th className="pb-2 font-medium">Model</th>
              <th className="pb-2 text-right font-medium">Runs</th><th className="pb-2 text-right font-medium">Tokens in / out</th>
              <th className="pb-2 text-right font-medium">Cost</th>
            </tr>
          </thead>
          <tbody>
            {d.spend.map((r) => (
              <tr key={`${r.provider}|${r.model}`} className="border-t border-line/60">
                <td className="py-1.5">{r.provider}</td><td className="py-1.5"><code>{r.model}</code></td>
                <td className="py-1.5 text-right">{r.calls}</td>
                <td className="py-1.5 text-right text-ink-2">{r.inputTokens.toLocaleString()} / {r.outputTokens.toLocaleString()}</td>
                <td className="py-1.5 text-right font-medium">{usd(r.costUsd)}</td>
              </tr>
            ))}
          </tbody>
        </table>
      ) : <p className="mt-3 text-sm text-ink-3">No AI usage yet.</p>}
      <p className="mt-2 text-[11px] text-ink-3">"Runs" = refreshes or explainers that used this model. Costs use the prices in Settings.</p>
    </div>
  );
}

export default function Dashboard() {
  const { version, domain, setView, bump } = useApp();
  const [d, setD] = useState<D | null>(null);
  const [err, setErr] = useState<string | null>(null);
  useEffect(() => { api.dashboard().then(setD).catch((e) => setErr(errText(e))); }, [version]);

  const perDayOpt = useMemo(() => d && ({
    grid: { left: 32, right: 8, top: 10, bottom: 24 },
    tooltip: { ...tooltipStyle, trigger: "axis", axisPointer: { type: "shadow", shadowStyle: { color: "rgba(17,24,39,0.04)" } } },
    xAxis: { type: "category", data: d.perDay.map(([k]) => k.slice(5)), axisLine: { lineStyle: { color: chartLine } }, axisTick: { show: false }, axisLabel: { ...chartText, interval: 3 } },
    yAxis: { type: "value", splitLine: { lineStyle: { color: "#f0f1f3" } }, axisLabel: chartText, minInterval: 1 },
    series: [{ type: "bar", name: "Items", data: d.perDay.map(([, v]) => v), barMaxWidth: 14, itemStyle: { color: "#257de0", borderRadius: [4, 4, 0, 0] } }],
  }), [d]);

  const domainOpt = useMemo(() => {
    if (!d) return null;
    const rows = [...d.domainCounts].reverse();
    return {
      grid: { left: 84, right: 40, top: 6, bottom: 6 },
      tooltip: { ...tooltipStyle, trigger: "item" },
      xAxis: { type: "value", show: false },
      yAxis: { type: "category", data: rows.map(([k]) => k), axisLine: { show: false }, axisTick: { show: false }, axisLabel: { ...chartText, color: chartInk, fontSize: 12 } },
      series: [{
        type: "bar", name: "Items", barWidth: 16,
        data: rows.map(([k, v]) => ({ value: v, itemStyle: { color: domainColor(k), borderRadius: [0, 4, 4, 0] } })),
        label: { show: true, position: "right", ...chartText, color: chartInk },
      }],
    };
  }, [d]);

  if (err) return <Empty title="Could not load updates">{err}</Empty>;
  if (!d) return <div className="skeleton h-64" />;

  // Filter by the selected domain first, then limit the chips (the count covers all of them).
  const newTopics = d.unseenNewTopics.filter((t) => !domain || t.domain === domain);
  const SHOWN = 40;
  const latest = d.latestItems.filter((i) => !domain || i.domain === domain);

  if (d.totalItems === 0 && d.history.length === 0) {
    return (
      <Empty title="Welcome to R.TechnoSprint">
        Press <b>Refresh</b> (top right) to pull the latest news, papers and repos on Robotics, Physical AI and AI.
        {!d.hasKey && <>
          {" "}First, set up an AI so articles are grouped into topics and explained: <b>paste an API key</b> (Claude, Gemini, Groq or DeepSeek),
          or <b>install Ollama</b> for a free local model and enter its URL, in{" "}
          <button className="text-ink underline" onClick={() => setView("settings")}>Settings → AI provider</button>.
        </>}
      </Empty>
    );
  }

  return (
    <div className="space-y-5">
      {!d.hasKey && (
        <div className="flex items-center justify-between rounded-xl border border-new/40 bg-new/10 px-4 py-3 text-sm">
          <span className="flex items-center gap-2"><KeyRound size={15} /> No AI is set up yet. Paste an API key (Claude, Gemini, Groq or DeepSeek), or install Ollama for a free local model and enter its URL, in Settings → AI provider. Then articles are grouped into topics and explained.</span>
          <button className="btn" onClick={() => setView("settings")}>Open Settings</button>
        </div>
      )}
      {d.hasKey && d.untaggedItems > 0 && (
        <div className="rounded-xl border border-line bg-panel px-4 py-2.5 text-sm text-ink-2">
          {d.untaggedItems} items are waiting to be grouped into topics. They will be handled on the next Refresh.
        </div>
      )}

      <div className="grid grid-cols-2 gap-3 lg:grid-cols-4">
        <Stat label="Items tracked" value={d.totalItems} />
        <Stat label="Technology topics" value={d.totalTopics} />
        <Stat label="New topics to check" value={newTopics.length} accent={newTopics.length ? "#b45309" : undefined} />
        <Stat label="AI spend (total)" value={usd(d.totalCostUsd)} />
      </div>

      <div className="card p-5">
        <SectionTitle right={newTopics.length > 0 && (
          <button className="btn" onClick={async () => { await api.markAllSeen(); bump(); }}><CheckCheck size={14} /> Mark all as seen</button>
        )}>
          New topics since you last looked
        </SectionTitle>
        {newTopics.length === 0 ? (
          <p className="text-sm text-ink-3">You're up to date. New technologies will glow here after the next Refresh.</p>
        ) : (
          <div className="flex flex-wrap gap-2">
            {newTopics.slice(0, SHOWN).map((t) => <TopicChip key={t.id} id={t.id} name={t.name} domain={t.domain} isNew count={t.itemCount} />)}
            {newTopics.length > SHOWN && (
              <button className="rounded-full px-3 py-1 text-[13px] text-ink underline" onClick={() => setView("topics")}>
                +{newTopics.length - SHOWN} more → Topics
              </button>
            )}
          </div>
        )}
      </div>

      <div className="grid gap-5 xl:grid-cols-[1fr_380px]">
        <div className="space-y-5">
          <div className="grid gap-5 lg:grid-cols-[1fr_300px]">
            <div className="card p-5">
              <SectionTitle>Items per day · last 21 days</SectionTitle>
              {perDayOpt && <EChart option={perDayOpt} height={190} />}
            </div>
            <div className="card p-5">
              <SectionTitle>By domain</SectionTitle>
              {domainOpt && d.domainCounts.length > 0 ? <EChart option={domainOpt} height={190} /> : <p className="text-sm text-ink-3">Appears after tagging.</p>}
            </div>
          </div>
          <AiUsage d={d} onSettings={() => setView("settings")} />
          <div className="card p-5">
            <SectionTitle right={d.forYou.length > 0 && <span className="text-[12px] text-ink-3">learned from {d.ratings[0]} liked · {d.ratings[1]} disliked</span>}>
              Top for you this week
            </SectionTitle>
            {d.forYou.length > 0 ? (
              d.forYou.filter((i) => !domain || i.domain === domain).map((i) => <ItemRow key={i.id} item={i} />)
            ) : (
              <p className="text-sm text-ink-3">
                {d.ratings[0] >= 5
                  ? "No unread picks from this week yet. Refresh for new articles, or sort the Feed by “For you”."
                  : <>Rate a few articles with 👍 or 👎 (or mark them Done) and this card shows the ones most likely to interest you.
                    {" "}{5 - d.ratings[0]} more liked article{5 - d.ratings[0] === 1 ? "" : "s"} needed.</>}
              </p>
            )}
          </div>
          <div className="card p-5">
            <SectionTitle right={<button className="text-[13px] font-medium text-ink hover:underline" onClick={() => setView("feed")}>Open feed →</button>}>
              Top stories from the latest refresh
            </SectionTitle>
            {latest.length === 0 ? <p className="text-sm text-ink-3">No new items in the latest refresh.</p> : latest.map((i) => <ItemRow key={i.id} item={i} />)}
          </div>
        </div>

        <div className="card p-5">
          <SectionTitle>Update log</SectionTitle>
          <ol className="relative ml-2 border-l border-line">
            {d.history.map((h) => (
              <li key={h.id} className="mb-5 ml-4">
                <span className={`absolute -left-[5px] mt-1.5 h-2.5 w-2.5 rounded-full ${h.newTopics ? "bg-new" : "bg-ink-3"}`} />
                <div className="text-xs text-ink-3">{fmtDate(h.startedAt)}{!h.finishedAt && " · interrupted"}{h.scope?.length ? ` · ${h.scope.join(", ")}` : ""}</div>
                <div className="mt-0.5 text-sm">
                  <b>+{h.newItems}</b> items · <b className={h.newTopics ? "text-new" : ""}>+{h.newTopics}</b> new topics
                  {h.costUsd > 0 && <span className="text-ink-3"> · {usd(h.costUsd)}</span>}
                </div>
                {h.newTopicList.length > 0 && (
                  <div className="mt-2 flex flex-wrap gap-1.5">
                    {h.newTopicList.map((t) => <TopicChip key={t.id} id={t.id} name={t.name} />)}
                  </div>
                )}
                {h.errors.length > 0 && (
                  <details className="mt-1 text-xs text-ink-3">
                    <summary className="cursor-pointer">{h.errors.length} warning{h.errors.length > 1 ? "s" : ""}</summary>
                    <ul className="mt-1 list-disc pl-4">{h.errors.map((e, i) => <li key={i}>{e}</li>)}</ul>
                  </details>
                )}
              </li>
            ))}
          </ol>
        </div>
      </div>
    </div>
  );
}
