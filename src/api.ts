// Typed wrappers over the Rust commands (see src-tauri/src/lib.rs).
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";

/** Domain names are user-defined (Settings → Domains). */
export type Domain = string;

export interface TopicRef { id: number; name: string }
export interface Item {
  id: number; url: string; title: string; source: string;
  publishedAt: number | null; fetchedAt: number; domain: string | null;
  summary: string | null; snippet: string; importance: number | null;
  refreshId: number | null; readAt: number | null; doneAt: number | null; explainedAt: number | null; topics: TopicRef[];
  /** Near-duplicates: id of the story's main copy, and how many other copies this article has. */
  dupOf: number | null; dupCount: number;
  /** 👍 1 / 👎 -1 / 0, and the learned "For you" score 0–100 with its reason (null until personalised). */
  rating: number; score: number | null; scoreWhy: string | null;
}
export interface ItemPage { items: Item[]; total: number }
export type ItemStatus = "unread" | "read" | "done" | "notdone";
export interface ItemQuery {
  domain?: Domain | null; topicId?: number; query?: string; refreshId?: number; source?: string;
  sinceDays?: number; minImportance?: number; status?: ItemStatus; sort?: "newest" | "importance" | "done" | "foryou";
  /** Only research papers (arXiv, Hugging Face papers, DOI pages…). */
  papers?: boolean;
  limit?: number; offset?: number;
}
export interface TopicSummary {
  id: number; name: string; domain: Domain; itemCount: number;
  firstSeen: number; lastSeen: number; isNew: boolean;
  firstRefreshId: number | null; spark: number[];
}
export interface WhereToGet { name: string; url: string; kind: string; note: string }
export interface TopicCard {
  tagline: string; whatIsIt: string; howItHelps: string[]; areas: string[];
  howToUse: string[]; whereToGet: WhereToGet[];
  maturity: "research" | "emerging" | "production"; whatsNew: string; relatedTopics: string[];
  /** Added by the app: which AI wrote it, and whether it used live web search. */
  _provider?: string; _webVerified?: boolean;
}
export interface TopicDetail { topic: TopicSummary; items: Item[] }
export interface ExplainerLink { name: string; url: string; kind: string; note: string }
/** Article / repo explainer written by the AI. Keys starting with _ are added by the app. */
export interface ItemCard {
  headline: string; whatIsIt: string; keyPoints: string[]; whyItMatters: string; whoItHelps: string[];
  howToTry: string[]; links: ExplainerLink[]; maturity: "research" | "emerging" | "production"; limitations: string[];
  _provider?: string; _readFrom?: string; _readNote?: string | null;
}
export interface ItemExplainer { item: Item; card: ItemCard | null }
export interface DomainDef { name: string; color: string; description: string }
/** What deleting a domain removes. */
export interface DomainUsage { sources: number; articles: number; keptInBucket: number; topics: number }
export interface RefreshLog {
  id: number; startedAt: number; finishedAt: number | null; newItems: number;
  newTopics: number; tagged: number; costUsd: number; errors: string[]; newTopicList: TopicRef[];
  /** Domains this refresh covered (empty = all). */
  scope: string[];
}
export interface Dashboard {
  hasKey: boolean; totalItems: number; totalTopics: number; untaggedItems: number;
  unseenNewTopics: TopicSummary[]; latestItems: Item[]; history: RefreshLog[];
  domainCounts: [string, number][]; perDay: [string, number][]; totalCostUsd: number;
  spend: SpendRow[]; activeAi: ActiveAi;
  /** Best "For you" articles of the last 7 days (empty until personalised) and [liked, disliked] counts. */
  forYou: Item[]; ratings: [number, number];
}
export interface Timeline { days: string[]; series: { topicId: number; name: string; domain: Domain; counts: number[] }[] }
export interface Graph {
  nodes: { id: number; name: string; domain: Domain; count: number; isNew: boolean }[];
  links: { source: number; target: number; weight: number }[];
}
export interface Progress { stage: string; message: string; done: number; total: number; finished: boolean }
export interface RefreshSummary { refreshId: number; newItems: number; newTopics: number; tagged: number; costUsd: number; errors: string[]; cleaned: number; duplicates: number }
/** Mapping for the Custom JSON API type. Paths use dots; `link` may be a template like https://site/p/{id}. */
export interface JsonMap { items: string; title: string; link: string; date: string; summary: string }
export interface JsonInspect { suggested: JsonMap; itemCount: number; preview: [string, string][] }
export interface SourceDef {
  id: string; name: string; kind: string; url: string; domain_hint: string; enabled: boolean;
  x?: number; y?: number; json_map?: JsonMap;
}
export interface SourceStatus { id: string; at: number; items: number; error: string | null }
export interface SourceTest { ok: boolean; count: number; sample: string[]; error: string | null }
export interface SpendRow { provider: string; model: string; calls: number; inputTokens: number; outputTokens: number; costUsd: number }
export interface ActiveAi { provider: ProviderId; label: string; tagModel: string; cardModel: string; ready: boolean; free: boolean }
export type ProviderId = "claude" | "gemini" | "local" | "groq" | "deepseek";
export interface KeyStatus { hasKey: boolean; fromEnv: boolean; hint: string | null }
export interface ModelPrice { model: string; input: number; output: number }
export interface Settings {
  maxItemsPerRefresh: number; provider: ProviderId; geminiTagModel: string; geminiCardModel: string;
  geminiFreeTier: boolean; localBaseUrl: string; localTagModel: string; localCardModel: string;
  groqTagModel: string; groqCardModel: string; deepseekTagModel: string; deepseekCardModel: string; prices: ModelPrice[]; retentionDays: number;
  domains: DomainDef[]; explainerPrompt: string;
  /** How new articles are grouped: fast (embeddings), hybrid (embeddings + AI for the least certain), ai. */
  groupingMode: "fast" | "hybrid" | "ai"; embedBaseUrl: string; embedModel: string; hybridAiShare: number; aiNoThink: boolean;
  /** Domains the Refresh button covers (empty = all). */
  refreshDomains: string[];
}
export interface SettingsView {
  settings: Settings; hasKey: boolean; providerLabel: string; claudeKey: KeyStatus; geminiKey: KeyStatus; localKey: KeyStatus; groqKey: KeyStatus; deepseekKey: KeyStatus;
  groqModels: string[]; deepseekModels: string[];
  geminiModels: string[]; defaultExplainerPrompt: string; palette: string[]; maxDomains: number; sources: SourceDef[]; dataDir: string; tagModel: string; cardModel: string; totalCostUsd: number;
}

const d = (domain: Domain | null) => domain ?? undefined;

export const api = {
  dashboard: () => invoke<Dashboard>("get_dashboard"),
  topics: (domain: Domain | null, query?: string) => invoke<TopicSummary[]>("list_topics", { domain: d(domain), query }),
  topic: (id: number) => invoke<TopicDetail>("get_topic", { id }),
  findTopic: (name: string) => invoke<number | null>("find_topic", { name }),
  markAllSeen: () => invoke<void>("mark_all_seen"),
  clearUsage: () => invoke<number>("clear_usage"),
  items: (q: ItemQuery) => invoke<ItemPage>("list_items", { filter: { ...q, domain: q.domain ?? undefined } }),
  itemSources: () => invoke<string[]>("item_sources"),
  setRead: (id: number, read: boolean) => invoke<void>("set_item_read", { id, read }),
  setDone: (id: number, done: boolean) => invoke<void>("set_item_done", { id, done }),
  deleteItems: (ids: number[]) => invoke<number>("delete_items", { ids }),
  deleteMatching: (q: ItemQuery) => invoke<number>("delete_matching", { filter: { ...q, domain: q.domain ?? undefined, limit: undefined, offset: undefined } }),
  timeline: (domain: Domain | null, days = 45) => invoke<Timeline>("get_timeline", { domain: d(domain), days }),
  graph: (domain: Domain | null) => invoke<Graph>("get_graph", { domain: d(domain) }),
  refresh: () => invoke<RefreshSummary>("refresh"),
  rateItem: (id: number, value: -1 | 0 | 1) => invoke<void>("rate_item", { id, value }),
  itemDups: (id: number) => invoke<Item[]>("item_dups", { id }),
  splitDup: (id: number) => invoke<void>("split_dup", { id }),
  explainItem: (id: number, force = false) => invoke<ItemExplainer>("explain_item", { id, force }),
  itemExplainer: (id: number) => invoke<ItemExplainer>("item_explainer", { id }),
  saveDomains: (domains: DomainDef[], renames: [string, string][], deletes: string[]) => invoke<SettingsView>("save_domains", { domains, renames, deletes }),
  domainUsage: (name: string) => invoke<DomainUsage>("domain_usage", { name }),
  settings: () => invoke<SettingsView>("get_settings"),
  saveSettings: (settings: SettingsView["settings"]) => invoke<SettingsView>("save_settings", { settings }),
  saveKey: (provider: ProviderId, key: string) => invoke<SettingsView>("save_api_key", { provider, key }),
  testKey: (provider: ProviderId, key?: string) => invoke<void>("test_api_key", { provider, key }),
  setSourceEnabled: (id: string, enabled: boolean) => invoke<SettingsView>("set_source_enabled", { id, enabled }),
  resetSources: () => invoke<SettingsView>("reset_sources"),
  addSource: (source: SourceDef) => invoke<SourceDef[]>("add_source", { source }),
  updateSource: (source: SourceDef) => invoke<SourceDef[]>("update_source", { source }),
  deleteSource: (id: string) => invoke<SourceDef[]>("delete_source", { id }),
  deleteSources: (ids: string[]) => invoke<SourceDef[]>("delete_sources", { ids }),
  testSource: (source: SourceDef) => invoke<SourceTest>("test_source", { source }),
  inspectJson: (url: string) => invoke<JsonInspect>("inspect_json", { url }),
  addSources: (sources: SourceDef[]) => invoke<SourceDef[]>("add_sources", { sources }),
  saveTextFile: (name: string, content: string) => invoke<string>("save_text_file", { name, content }),
  testEmbedder: (base: string, model: string) => invoke<string>("test_embedder", { base, model }),
  sourceStatuses: () => invoke<SourceStatus[]>("source_statuses"),
  onProgress: (cb: (p: Progress) => void): Promise<UnlistenFn> => listen<Progress>("refresh-progress", (e) => cb(e.payload)),
  open: (url: string) => openUrl(url),
};

// ---------- formatting helpers ----------
export function ago(ts: number | null | undefined): string {
  if (!ts) return "";
  const s = Math.max(0, Date.now() / 1000 - ts);
  if (s < 60) return "just now";
  if (s < 3600) return `${Math.floor(s / 60)}m ago`;
  if (s < 86400) return `${Math.floor(s / 3600)}h ago`;
  if (s < 86400 * 30) return `${Math.floor(s / 86400)}d ago`;
  return new Date(ts * 1000).toLocaleDateString();
}
export const fmtDate = (ts: number) =>
  new Date(ts * 1000).toLocaleString(undefined, { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
export const usd = (n: number) => (n < 0.01 && n > 0 ? "<$0.01" : `$${n.toFixed(2)}`);
export const errText = (e: unknown) => (typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e));
