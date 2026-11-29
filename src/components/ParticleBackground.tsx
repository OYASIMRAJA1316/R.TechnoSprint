import { useEffect, useRef } from "react";

/**
 * Light "confetti dash" field in the spirit of antigravity.google:
 * small rounded dashes drift slowly and ease away from the mouse.
 * Pauses when the window is hidden; draws a still frame when reduced motion is requested.
 */
const COLORS = ["#4285f4", "#ea4335", "#fbbc04", "#34a853", "#a142f4", "#7b61ff", "#ff7043", "#1a73e8"];

interface Dash { x: number; y: number; vx: number; vy: number; a: number; va: number; len: number; c: string; o: number; ox: number; oy: number }

export default function ParticleBackground() {
  const ref = useRef<HTMLCanvasElement>(null);

  useEffect(() => {
    const canvas = ref.current!;
    const ctx = canvas.getContext("2d")!;
    const reduce = window.matchMedia("(prefers-reduced-motion: reduce)").matches;
    let w = 0, h = 0, dpr = 1, raf = 0;
    let dashes: Dash[] = [];
    const mouse = { x: -9999, y: -9999 };

    const make = (): Dash => ({
      x: Math.random() * w, y: Math.random() * h,
      vx: (Math.random() - 0.5) * 0.12, vy: -0.04 - Math.random() * 0.12,
      a: Math.random() * Math.PI, va: (Math.random() - 0.5) * 0.004,
      len: 5 + Math.random() * 7, c: COLORS[Math.floor(Math.random() * COLORS.length)],
      o: 0.45 + Math.random() * 0.45, ox: 0, oy: 0,
    });

    const resize = () => {
      dpr = Math.min(2, window.devicePixelRatio || 1);
      w = window.innerWidth; h = window.innerHeight;
      canvas.width = w * dpr; canvas.height = h * dpr;
      canvas.style.width = `${w}px`; canvas.style.height = `${h}px`;
      ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      const target = Math.round((w * h) / 5500); // ~2× the original density
      while (dashes.length < target) dashes.push(make());
      dashes.length = target;
    };

    const draw = () => {
      ctx.clearRect(0, 0, w, h);
      ctx.lineCap = "round";
      ctx.lineWidth = 2.2;
      for (const d of dashes) {
        const px = d.x + d.ox, py = d.y + d.oy;
        const dx = Math.cos(d.a) * d.len * 0.5, dy = Math.sin(d.a) * d.len * 0.5;
        ctx.globalAlpha = d.o;
        ctx.strokeStyle = d.c;
        ctx.beginPath();
        ctx.moveTo(px - dx, py - dy);
        ctx.lineTo(px + dx, py + dy);
        ctx.stroke();
      }
      ctx.globalAlpha = 1;
    };

    const step = () => {
      for (const d of dashes) {
        d.x += d.vx; d.y += d.vy; d.a += d.va;
        if (d.y < -20) { d.y = h + 20; d.x = Math.random() * w; }
        if (d.x < -20) d.x = w + 20; else if (d.x > w + 20) d.x = -20;
        // Ease away from the cursor, then spring back.
        const mx = d.x + d.ox - mouse.x, my = d.y + d.oy - mouse.y;
        const dist = Math.hypot(mx, my);
        if (dist < 140 && dist > 0.1) {
          const f = (140 - dist) / 140;
          d.ox += (mx / dist) * f * 2.2; d.oy += (my / dist) * f * 2.2;
        }
        d.ox *= 0.94; d.oy *= 0.94;
      }
      draw();
      raf = requestAnimationFrame(step);
    };

    const onMove = (e: MouseEvent) => { mouse.x = e.clientX; mouse.y = e.clientY; };
    const onLeave = () => { mouse.x = -9999; mouse.y = -9999; };
    const onVis = () => {
      cancelAnimationFrame(raf);
      if (!document.hidden && !reduce) raf = requestAnimationFrame(step);
    };

    resize();
    draw();
    if (!reduce) raf = requestAnimationFrame(step);
    window.addEventListener("resize", resize);
    window.addEventListener("mousemove", onMove);
    document.addEventListener("mouseleave", onLeave);
    document.addEventListener("visibilitychange", onVis);
    return () => {
      cancelAnimationFrame(raf);
      window.removeEventListener("resize", resize);
      window.removeEventListener("mousemove", onMove);
      document.removeEventListener("mouseleave", onLeave);
      document.removeEventListener("visibilitychange", onVis);
    };
  }, []);

  return <canvas ref={ref} aria-hidden className="pointer-events-none fixed inset-0 z-0" />;
}
