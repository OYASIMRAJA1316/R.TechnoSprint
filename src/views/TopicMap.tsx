import { useEffect, useMemo, useState } from "react";
import { api, errText, type Graph } from "../api";
import { useApp } from "../store";
import { EChart, Empty, SectionTitle, chartInk, chartText, domainColor, tooltipStyle } from "../components/ui";

/** Force graph: node = topic (size = items, colour = domain, glow = new); edge = topics sharing items. */
export default function TopicMap() {
  const { version, domain, openTopic, domains } = useApp();
  const DOMAINS = domains.map((d) => d.name);
  const [g, setG] = useState<Graph | null>(null);
  const [err, setErr] = useState<string | null>(null);
  useEffect(() => { api.graph(domain).then(setG).catch((e) => setErr(errText(e))); }, [version, domain]);

  const option = useMemo(() => {
    if (!g || g.nodes.length === 0) return null;
    const max = Math.max(...g.nodes.map((n) => n.count));
    const cats = DOMAINS.map((d) => ({ name: d, itemStyle: { color: domainColor(d) } }));
    const labelCut = [...g.nodes].sort((a, b) => b.count - a.count)[Math.min(24, g.nodes.length - 1)].count;
    return {
      legend: { data: DOMAINS, top: 0, textStyle: { ...chartText, color: chartInk }, icon: "circle", itemWidth: 9 },
      tooltip: {
        ...tooltipStyle,
        formatter: (p: any) => p.dataType === "edge"
          ? `${p.data.weight} shared item${p.data.weight > 1 ? "s" : ""}`
          : `<b>${p.data.name}</b><br/>${p.data.count} items · ${p.data.domain}${p.data.isNew ? "<br/><b>New</b>" : ""}<br/><span style='color:#6f7685'>click to open</span>`,
      },
      series: [{
        type: "graph", layout: "force", roam: true, draggable: true, top: 30,
        categories: cats,
        force: { repulsion: 220, edgeLength: [50, 160], gravity: 0.08 },
        lineStyle: { color: "#c3c7cd", curveness: 0.12, opacity: 0.9 },
        emphasis: { focus: "adjacency", lineStyle: { width: 2.5, color: "#5c6068" } },
        label: { show: true, position: "right", ...chartText, color: chartInk, formatter: "{b}" },
        labelLayout: { hideOverlap: true },
        data: g.nodes.map((n) => ({
          id: String(n.id), name: n.name, count: n.count, domain: n.domain, isNew: n.isNew,
          category: DOMAINS.indexOf(n.domain),
          symbolSize: 10 + 34 * Math.sqrt(n.count / max),
          label: { show: n.count >= labelCut || n.isNew },
          itemStyle: n.isNew
            ? { borderColor: chartInk, borderWidth: 2.5 }
            : { borderColor: "#ffffff", borderWidth: 2 },
        })),
        links: g.links.map((l) => ({ source: String(l.source), target: String(l.target), weight: l.weight, lineStyle: { width: Math.min(6, 0.8 + l.weight) } })),
      }],
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [g, domains]);

  if (err) return <Empty title="Could not load topic map">{err}</Empty>;
  return (
    <div className="card p-5">
      <SectionTitle>Topic map</SectionTitle>
      <p className="mb-2 text-xs text-ink-3">
        Bigger circle = more news. Lines join topics that appear in the same items. Circles with a dark ring are new.
        Drag to rearrange, scroll to zoom, click a topic to open it.
      </p>
      {option ? (
        <EChart option={option} height="calc(100vh - 290px)" onClick={(p) => p.dataType === "node" && openTopic(Number(p.data.id))} />
      ) : (
        <p className="py-10 text-center text-sm text-ink-3">The map appears once topics exist.</p>
      )}
    </div>
  );
}
