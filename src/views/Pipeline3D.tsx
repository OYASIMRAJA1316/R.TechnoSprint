import { useEffect, useMemo, useRef, useState } from "react";
import ForceGraph3D from "react-force-graph-3d";
import SpriteText from "three-spritetext";
import type { SourceDef, SourceStatus } from "../api";
import { domainColor } from "../components/ui";

interface N { id: string; name: string; kind: "source" | "hub" | "ai"; color: string; size: number; enabled: boolean; info: string }
interface L { source: string; target: string; color: string }

/** 3D view of what is connected: sources → R.TechnoSprint → AI. Rotate with the mouse, scroll to zoom, click a source to edit it. */
export default function Pipeline3D({ sources, statuses, aiLabel, onPick }: {
  sources: SourceDef[]; statuses: SourceStatus[]; aiLabel: string; onPick: (id: string) => void;
}) {
  const wrap = useRef<HTMLDivElement>(null);
  const [size, setSize] = useState({ w: 800, h: 600 });
  useEffect(() => {
    if (!wrap.current) return;
    const ro = new ResizeObserver(([e]) => setSize({ w: e.contentRect.width, h: e.contentRect.height }));
    ro.observe(wrap.current);
    return () => ro.disconnect();
  }, []);

  const data = useMemo(() => {
    const st = new Map(statuses.map((s) => [s.id, s]));
    const nodes: N[] = sources.map((s) => {
      const x = st.get(s.id);
      const info = !s.enabled ? "not connected" : x?.error ? `error: ${x.error}` : x ? `${x.items} items` : "not fetched yet";
      return { id: s.id, name: s.name, kind: "source", color: s.enabled ? domainColor(s.domain_hint) : "#c3c7cd", size: 4, enabled: s.enabled, info };
    });
    nodes.push({ id: "hub", name: "R.TechnoSprint", kind: "hub", color: "#1b1c1f", size: 14, enabled: true, info: "app" });
    nodes.push({ id: "ai", name: aiLabel, kind: "ai", color: "#7b61ff", size: 9, enabled: true, info: "AI provider" });
    const links: L[] = sources.filter((s) => s.enabled).map((s) => ({ source: s.id, target: "hub", color: domainColor(s.domain_hint) }));
    links.push({ source: "hub", target: "ai", color: "#1b1c1f" });
    return { nodes, links };
  }, [sources, statuses, aiLabel]);

  return (
    <div ref={wrap} className="h-full w-full">
      <ForceGraph3D
        width={size.w} height={size.h} graphData={data} backgroundColor="#ffffff"
        nodeVal={(n: object) => (n as N).size}
        nodeColor={(n: object) => (n as N).color}
        nodeOpacity={0.95}
        nodeLabel={(n: object) => `${(n as N).name} — ${(n as N).info}`}
        nodeThreeObjectExtend
        nodeThreeObject={(n: object) => {
          const node = n as N;
          const t = new SpriteText(node.name, node.kind === "source" ? 3.2 : 5);
          t.color = node.enabled ? "#1b1c1f" : "#8c919a";
          t.fontFace = "Inter Variable, Inter, sans-serif";
          t.fontWeight = node.kind === "source" ? "500" : "700";
          t.position.y = node.kind === "source" ? 7 : 14;
          return t;
        }}
        linkColor={(l: object) => (l as L).color}
        linkWidth={1.2}
        linkOpacity={0.6}
        linkDirectionalParticles={2}
        linkDirectionalParticleWidth={1.6}
        linkDirectionalParticleSpeed={0.006}
        onNodeClick={(n: object) => { const node = n as N; if (node.kind === "source") onPick(node.id); }}
      />
    </div>
  );
}
