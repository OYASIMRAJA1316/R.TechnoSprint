import { create } from "zustand";
import type { Domain, DomainDef, Progress } from "./api";

export type View = "dashboard" | "topics" | "timeline" | "map" | "feed" | "bucket" | "settings";

interface AppState {
  view: View;
  domain: Domain | null;
  /** User-defined domains (Settings → Domains), loaded at start. */
  domains: DomainDef[];
  openTopicId: number | null;
  /** Article whose explainer panel is open. */
  openItemId: number | null;
  /** Bumped after a refresh or card generation so views reload. */
  version: number;
  refreshing: boolean;
  progress: Progress | null;
  toast: string | null;
  setView: (v: View) => void;
  setDomain: (d: Domain | null) => void;
  setDomains: (d: DomainDef[]) => void;
  openTopic: (id: number | null) => void;
  openItem: (id: number | null) => void;
  bump: () => void;
  setRefreshing: (r: boolean) => void;
  setProgress: (p: Progress | null) => void;
  showToast: (t: string | null) => void;
}

export const useApp = create<AppState>((set) => ({
  view: "dashboard",
  domain: null,
  domains: [],
  openTopicId: null,
  openItemId: null,
  version: 0,
  refreshing: false,
  progress: null,
  toast: null,
  setView: (view) => set({ view }),
  setDomain: (domain) => set({ domain }),
  setDomains: (domains) => set((s) => ({ domains, domain: s.domain && !domains.some((d) => d.name === s.domain) ? null : s.domain })),
  openTopic: (openTopicId) => set({ openTopicId }),
  openItem: (openItemId) => set({ openItemId }),
  bump: () => set((s) => ({ version: s.version + 1 })),
  setRefreshing: (refreshing) => set({ refreshing }),
  setProgress: (progress) => set({ progress }),
  showToast: (toast) => set({ toast }),
}));
