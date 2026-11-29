// "AI prompt for sources": a Markdown file personalised for one domain that any AI chat
// (ChatGPT, Gemini, Claude, a local model…) can answer with a table of source URLs,
// plus the parser that reads that table back into the app ("Paste table").
import type { DomainDef, SourceDef } from "./api";

/** Type labels exactly as shown in the app's "Type" dropdown, with the internal kind. */
export const TYPE_LABELS: [string, string][] = [
  ["RSS / Atom feed", "rss"],
  ["arXiv query (Atom)", "arxiv"],
  ["GitHub repo search API", "github"],
  ["Hacker News search API", "hn"],
  ["Hugging Face papers API", "hf_papers"],
  ["Custom JSON API", "json"],
];

export function buildSourcePrompt(domain: DomainDef, allDomains: DomainDef[], sources: SourceDef[]): string {
  const desc = domain.description.trim() || "(no description given; use the name)";
  const have = sources.length
    ? sources.map((s) => `- ${s.name}: ${s.url}`).join("\n")
    : "- (none yet)";
  const names = allDomains.map((d) => d.name).join(", ");
  return `# Find news and research sources for: ${domain.name}

This file was created by **R.TechnoSprint**, a desktop app that collects new articles, papers and code repositories from public feeds, sorts them into the user's domains with AI, and explains them.

**How to use it:** copy everything below the line "PROMPT START" into any AI chat (ChatGPT, Gemini, Claude, a local model…). The AI answers with a table. Then, in R.TechnoSprint, open **Settings → Sources pipeline → Add with AI → Paste table**, paste the table, and click **Check rows**. The app tests every URL and adds the ones that work. You can also add rows one by one with **Add source**.

---

PROMPT START

You are helping me set up sources in a news-reader app called R.TechnoSprint. The app can only read public URLs (no logins, no API keys). I need sources for this field:

- **Field (domain name):** ${domain.name}
- **What belongs in it:** ${desc}
- **My other domains (for context only):** ${names}

## Source types the app understands

Use exactly one of these type names in the "Type" column:

| Type | What it is | URL format |
| :--- | :--- | :--- |
| RSS / Atom feed | Any RSS or Atom feed: news sites, magazines, journals, blogs, YouTube channels, Reddit, Google News searches | The feed URL itself, e.g. \`https://example.com/feed\`. Google News search: \`https://news.google.com/rss/search?q=<keywords>&hl=en-US&gl=US&ceid=US:en\` |
| arXiv query (Atom) | New papers in arXiv categories | \`https://export.arxiv.org/api/query?search_query=cat:<category>&sortBy=submittedDate&sortOrder=descending&max_results=40\` (only real arXiv category codes, e.g. eess.SY, q-bio.GN; combine with \`+OR+\`) |
| GitHub repo search API | New GitHub repositories on a topic | \`https://api.github.com/search/repositories?q=topic:<topic>+created:%3E{since}&sort=stars&order=desc&per_page=15\` (keep \`{since}\` exactly; the app fills in a date) |
| Hacker News search API | Popular Hacker News stories on a keyword | \`https://hn.algolia.com/api/v1/search_by_date?query=<keyword>&tags=story&numericFilters=points%3E15&hitsPerPage=30\` |
| Hugging Face papers API | Hugging Face daily AI papers (only for AI fields) | \`https://huggingface.co/api/daily_papers\` |
| Custom JSON API | A public JSON API that returns a list of items with title and link | The API URL (the app detects the fields) |

## Sources I already have (do not repeat these)

${have}

## What I want from you

Suggest **12 to 20 sources** for "${domain.name}". Include:
1. Well-known **news sites, trade magazines, journals and professional-society publications** for this field that post new content at least weekly, with their **exact RSS/Atom feed URL**.
2. One **Google News search** feed with 2 to 3 keywords for the field.
3. **arXiv categories**, only if arXiv really covers this field.
4. One **GitHub topic** and one **Hacker News keyword**, if the field has software or tech news.

Rules:
- Give only URLs you are confident exist. If you can browse the web, open each URL and keep only the ones that return a feed. Do not invent feed paths.
- Public URLs only, with no login, paywall or API key.
- Write each URL as plain text, not as a Markdown link.

Answer with **only one Markdown table**, no other text, with exactly these four columns:

| Name | URL | Type | Domain |
| :--- | :--- | :--- | :--- |
| (short readable name) | (full URL) | (one type name from the list above) | ${domain.name} |

PROMPT END
`;
}

export interface PastedRow {
  name: string;
  url: string;
  typeText: string;
  kind: string | null;
  domain: string;
  problem: string | null;
}

function kindFromText(t: string): string | null {
  const x = t.toLowerCase();
  if (x.includes("json")) return "json";
  if (x.includes("arxiv")) return "arxiv";
  if (x.includes("github")) return "github";
  if (x.includes("hacker")) return "hn";
  if (x.includes("hugging")) return "hf_papers";
  if (x.includes("rss") || x.includes("atom") || x.includes("feed")) return "rss";
  return null;
}

/** Pulls the URL out of plain text, <url>, or a Markdown link [text](url). */
function extractUrl(cell: string): string {
  const m = cell.match(/https?:\/\/[^\s<>()|"'`]+(?:\([^\s)]*\))?[^\s<>()|"'`]*/);
  return m ? m[0].replace(/[.,;]+$/, "") : "";
}

/**
 * Reads the AI's answer: a Markdown table (| a | b |) or a table copied from a chat window
 * (tab-separated). Header and separator rows are skipped.
 */
export function parseSourceTable(text: string, domains: string[], fallbackDomain: string): PastedRow[] {
  const rows: PastedRow[] = [];
  for (const raw of text.split(/\r?\n/)) {
    const line = raw.trim();
    if (!line) continue;
    let cells: string[];
    if (line.includes("|")) cells = line.replace(/^\|/, "").replace(/\|$/, "").split("|").map((c) => c.trim());
    else if (line.includes("\t")) cells = line.split("\t").map((c) => c.trim());
    else continue;
    if (cells.every((c) => /^:?-{2,}:?$/.test(c) || c === "")) continue; // separator
    if (/^name$/i.test(cells[0]) && cells.some((c) => /^url$/i.test(c))) continue; // header
    const urlIdx = cells.findIndex((c) => /https?:\/\//.test(c));
    if (urlIdx < 0) continue;
    const url = extractUrl(cells[urlIdx]);
    const name = (urlIdx === 0 ? "" : cells[0]).replace(/\*\*/g, "").trim() || url.replace(/^https?:\/\//, "").split("/")[0];
    const typeText = cells[urlIdx + 1] ?? "";
    const domainText = (cells[urlIdx + 2] ?? "").replace(/\*\*/g, "").trim();
    const kind = kindFromText(typeText) ?? (url.includes("export.arxiv.org") ? "arxiv" : url.includes("api.github.com") ? "github" : url.includes("hn.algolia.com") ? "hn" : "rss");
    const domain = domains.find((d) => d.toLowerCase() === domainText.toLowerCase()) ?? fallbackDomain;
    rows.push({ name, url, typeText, kind, domain, problem: url ? null : "no URL found" });
  }
  // drop duplicate URLs inside the paste
  const seen = new Set<string>();
  return rows.filter((r) => (seen.has(r.url) ? false : (seen.add(r.url), true)));
}
