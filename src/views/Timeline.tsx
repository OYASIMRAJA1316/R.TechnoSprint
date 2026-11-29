import { useEffect, useMemo, useState } from "react";
import { api, errText, type Timeline as T } from "../api";
import { useApp } from "../store";
import { EChart, Empty, SectionTitle, chartInk, chartLine, chartText, tooltipStyle } from "../components/ui";

/** Topic × day heatmap: one row per topic, cell shade = items that day (single-hue sequential ramp). */
export default function Timeline() {
  const { version, domain, openTopic } = useApp();
  const [days, setDays] = useState(30);
  const [t, setT] = useState<T | null>(null);
  const [err, setErr] = useState<string | null>(null);
  useEffect(() => { api.timeline(domain, days).then(setT).catch((e) => setErr(errText(e))); }, [version, domain, days]);

  const option = useMemo(() => {
    if (!t || t.series.length === 0) return null;
    const rows = [...t.series].reverse(); // biggest topic on top
    const data: [number, number, number][] = [];
    let max = 1;
    rows.forEach((s, y) => s.counts.forEach((v, x) => { data.push([x, y, v]); max = Math.max(max, v); }));
    return {
      grid: { left: 200, right: 20, top: 10, bottom: 60 },
      tooltip: {
        ...tooltipStyle,
        formatter: (p: any) => `<b>${rows[p.value[1]].name}</b><br/>${t.days[p.value[0]]}: ${p.value[2]} item${p.value[2] === 1 ? "" : "s"}`,
      },
      xAxis: { type: "category", data: t.days.map((d) => d.slice(5)), splitArea: { show: false }, axisLine: { lineStyle: { color: chartLine } }, axisTick: { show: false }, axisLabel: { ...chartText, interval: Math.ceil(days / 10) - 1 } },
      yAxis: { type: "category", data: rows.map((s) => s.name), axisLine: { show: false }, axisTick: { show: false }, axisLabel: { ...chartText, color: chartInk, fontSize: 12, width: 185, overflow: "truncate" }, triggerEvent: true },
      visualMap: {
        min: 0, max, calculable: false, orient: "horizontal", left: "center", bottom: 4, itemWidth: 10, itemHeight: 120,
        text: ["more", "fewer"], textStyle: chartText,
        inRange: { color: ["#f3f5f8", "#d3e3f7", "#97bfee", "#4b90e4", "#1d5aa8"] },
      },
      series: [{
        type: "heatmap", name: "Items", data,
        itemStyle: { borderColor: "#ffffff", borderWidth: 2, borderRadius: 3 },
        emphasis: { itemStyle: { borderColor: chartInk, borderWidth: 1 } },
      }],
    };
  }, [t, days]);

  if (err) return <Empty title="Could not load timeline">{err}</Empty>;
  const height = t ? Math.max(260, t.series.length * 34 + 90) : 300;
  return (
    <div className="space-y-4">
      <div className="card p-5">
        <SectionTitle right={
          <div className="flex gap-1 text-[13px]">
            {[14, 30, 60].map((n) => (
              <button key={n} onClick={() => setDays(n)} className={`rounded-full px-3 py-1.5 ${days === n ? "bg-ink text-white" : "text-ink-2 hover:bg-panel-2"}`}>{n} days</button>
            ))}
          </div>
        }>Topic activity · top {t?.series.length ?? 0} topics</SectionTitle>
        <p className="mb-3 text-xs text-ink-3">Each row is a technology; darker cells mean more news that day. Click a row or cell to open the topic.</p>
        {option ? (
          <EChart option={option} height={height} onClick={(p) => {
            const rows = [...(t?.series ?? [])].reverse();
            const idx = p.componentType === "yAxis" ? rows.findIndex((r) => r.name === p.value) : p.value?.[1];
            if (idx != null && idx >= 0 && rows[idx]) openTopic(rows[idx].topicId);
          }} />
        ) : (
          <p className="py-10 text-center text-sm text-ink-3">No topic activity in this window yet.</p>
        )}
      </div>
    </div>
  );
}
