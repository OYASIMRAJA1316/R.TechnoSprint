import { ArrowDown, ArrowUp } from "lucide-react";

/** The app's scroll container is <main>; these jump to its top or bottom. */
function scrollMain(to: "top" | "bottom") {
  const main = document.querySelector("main");
  if (main) main.scrollTo({ top: to === "top" ? 0 : main.scrollHeight, behavior: "smooth" });
}

export function ScrollButtons() {
  return (
    <div className="fixed bottom-8 right-8 z-30 flex flex-col gap-2">
      <button className="grid h-11 w-11 place-items-center rounded-full bg-ink text-white shadow-lg transition hover:bg-[#33353a]"
        onClick={() => scrollMain("top")} title="Go to top" aria-label="Go to top"><ArrowUp size={17} /></button>
      <button className="grid h-11 w-11 place-items-center rounded-full border border-line bg-white text-ink shadow-lg transition hover:bg-panel-2"
        onClick={() => scrollMain("bottom")} title="Go to bottom" aria-label="Go to bottom"><ArrowDown size={17} /></button>
    </div>
  );
}

/** Small in-app confirmation dialog (used before permanent deletes). */
export function ConfirmDialog({ title, body, confirmLabel, onConfirm, onCancel }: {
  title: string; body: React.ReactNode; confirmLabel: string; onConfirm: () => void; onCancel: () => void;
}) {
  return (
    <div className="fixed inset-0 z-50 grid place-items-center bg-black/25" onClick={onCancel}>
      <div className="w-[min(440px,92vw)] rounded-3xl border border-line bg-white p-6 shadow-2xl" onClick={(e) => e.stopPropagation()}>
        <div className="text-[18px] font-semibold tracking-tight">{title}</div>
        <div className="mt-2 text-sm text-ink-2">{body}</div>
        <div className="mt-5 flex justify-end gap-2">
          <button className="btn" onClick={onCancel}>Cancel</button>
          <button className="btn btn-primary !bg-bad !border-bad" onClick={onConfirm}>{confirmLabel}</button>
        </div>
      </div>
    </div>
  );
}

export function Select<T extends string | number>({ value, onChange, options, label }: {
  value: T; onChange: (v: T) => void; options: [T, string][]; label: string;
}) {
  return (
    <label className="flex items-center gap-1.5 text-[12px] text-ink-3">
      {label}
      <select className="input !rounded-full !py-1.5 text-[13px]" value={String(value)}
        onChange={(e) => {
          const raw = e.target.value;
          const found = options.find(([v]) => String(v) === raw);
          if (found) onChange(found[0]);
        }}>
        {options.map(([v, l]) => <option key={String(v)} value={String(v)}>{l}</option>)}
      </select>
    </label>
  );
}
