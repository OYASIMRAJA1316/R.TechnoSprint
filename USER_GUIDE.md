# R.TechnoSprint: User Guide

A demo walkthrough, then how to use every part of the app after it is installed. For installing and a first demo, see [`README.md`](README.md). For a plain overview, see [`WHAT_IT_CAN_DO.md`](WHAT_IT_CAN_DO.md).

## ▶ Demo video

<video src="assets/demo.mp4" controls width="100%"></video>

[▶ Watch the demo (`assets/demo.mp4`)](assets/demo.mp4)

> The video follows **Your first demo** below. If the player above is empty, open the link. GitHub only plays videos that were uploaded through its web editor; a VS Code preview or a local file viewer plays `assets/demo.mp4` directly.

## Your first demo (5 minutes)

Do this after installing and setting up (see [`README.md`](README.md)). It is also the shot list for the demo video.

| # | Do this | You see | Time |
| :---: | :--- | :--- | :---: |
| 1 | Open the app on **Updates** | Stats, the update log, AI provider and usage | 0:00 |
| 2 | Click **Refresh** | Progress: fetching → grouping → done, with a toast like "+140 items, +12 new topics" | 0:15 |
| 3 | Look at **New topics since you last looked** | NEW topic chips, coloured by domain | 0:45 |
| 4 | Click a domain filter (e.g. **Robotics**) at the top right | Every number and list narrows to that domain | 1:00 |
| 5 | Click a **top story → Explain** | The app reads the link: what it is, key points, why it matters, who it helps, how to try it, links, limitations | 1:15 |
| 6 | Click **Mark done**, then open **My Bucket** | The article is saved in your reading list | 2:00 |
| 7 | Open **Feed**, tick **Papers only**, type a word in search | Only research papers matching your word | 2:20 |
| 8 | Open **Topics**, then **Timeline**, then **Topic Map** | Topic cards with activity lines; the heatmap by day; the graph of connected technologies | 2:50 |
| 9 | **Settings → Sources pipeline** | Sources grouped by domain, connected to the app and the AI; switch **2D / 3D** | 3:40 |
| 10 | **Add with AI → Copy prompt** | A ready request for ChatGPT, Gemini or Claude to find new sources | 4:15 |
| 11 | Click **Refresh ▾**, tick one domain, **Refresh selected** | A faster refresh of just that domain | 4:40 |

## Screens

| Screen | What it shows |
| :--- | :--- |
| **Updates** | New topics since you last looked (for the selected domain; open **Topics** for the full list when there are more than 40), the update log for each refresh, items per day, a domain split, the AI provider and spend per provider and model (**Clear usage** resets it), and top stories |
| **Topics** | One card per technology with a NEW tag, an 8-week activity line and its article count |
| **Timeline** | Heatmap: topics by day (darker = more news) |
| **Topic Map** | Graph of topics. Bigger = more news, lines = topics that share articles. |
| **Feed** | Every article. Filter by search, source, topic, date, importance, status (unread / read / done) and **Papers only**, sort, select and delete, load more, jump to top or bottom. |
| **My Bucket** | Articles you marked **Done**. Kept until you remove them. |
| **Settings** | **Sources pipeline** (node graph grouped by domain or arranged by hand, 2D/3D, Add with AI, Remove sources), **Domains** (with AI prompt for sources), **AI provider**, **Explainer** prompt, **Prices**, **Refresh** (grouping method Fast / Hybrid / AI, items per refresh, article retention) |

## What's new in 0.2.7 (since 0.2.5)

- **Same story, one row:** when several sources report the same news (including one Google News feed carrying it from many publishers), the Feed shows it once with **+N sources ▾**. The publisher's link is preferred, so **Explain** can read it. **Not a duplicate** undoes a merge.
- **For you:** **👍 / 👎** on every article; the app also learns from Done, Explain and opening. After 5 liked articles, each article gets a **For you** score with a reason, the Feed can sort **For you**, and Updates shows **Top for you this week**. No AI cost.
- Your earlier Done, read and explained articles count from the first start, and existing duplicates are merged once at the first start.

## What's new in 0.2.5 (since 0.2.0)

- **New AI providers:** **Groq** (fast, free tier) and **DeepSeek** (low cost), each with its own card, key and model choice in **Settings → AI provider**.
- **Sources pipeline grouped by domain:** each domain is its own labelled section by default; switch to **Manual** to arrange nodes by hand.
- **Remove sources:** delete many sources at once, picked from a list grouped by domain.
- **Better first refresh:** the AI creates the first topics; without an AI, Fast grouping keeps first topics small (up to 15 articles) instead of one giant topic.
- **Fewer one-article topics:** AI grouping now reuses existing topics instead of creating a narrow new one per story.
- **Explain retries** a page that fails to load, shows the real reason, and has a **Read page again** button.
- **Deleting a domain deletes its sources, articles and topics** (My Bucket is kept). Before, they were moved into another domain.
- **Fixes:** "New topics since you last looked" now shows every unseen topic for the selected domain (it stopped at 40 before), and the AI spend table shows the right provider (DeepSeek and Groq were listed as Local).
- **Packages:** `.deb`, `.rpm` and AppImage, MIT licence.

## How new articles are grouped (Fast / Hybrid / AI)

**Settings → Refresh → "How new articles are grouped"** decides how each Refresh sorts new articles into domains and topics:

| Method | How | Speed (tested, 100 articles) | Agreement with AI grouping (tested) |
| :--- | :--- | :-: | :-: |
| **Fast** | A small local embedding model compares each article with already-grouped ones, the domain descriptions and its source's domain | ~10 seconds | ~80–90% |
| **Hybrid** (default) | Fast for the articles it is sure about; the least certain share (default 30%) goes to your AI | ~2–4 minutes | ~79–93% |
| **AI** | Your chat model groups every article; best topic names | slowest with local models | reference |

Fast and Hybrid need **Ollama** with an embedding model (one time):

```bash
ollama pull embeddinggemma      # 622 MB; fastest and most accurate in our tests
```

Then click **Save & test** in that card. Without a working embedding model, the app falls back to AI grouping and says so in the update log.

- **Faster AI grouping** (on by default): local Qwen3-type models skip their hidden "thinking" when grouping. It was about 1.4× faster in tests; explainers keep thinking.
- The **source's domain** matters: when you add a source, pick the right domain. Fast grouping uses it as a strong hint.
- **First refresh:** while no topics exist yet, your AI groups the whole first refresh, so the first topics are good starting points. Fast / Hybrid take over from the second refresh. Without an AI, Fast grouping uses stricter rules on the first refresh (new topics of up to 15 articles).
- Topics made by Fast grouping get keyword-style names (e.g. "Smart Grid").
- **AI grouping reuses your existing topics** whenever an article fits one, and does not create narrower copies (an article about robotaxi vandalism joins "Robotaxi Safety"). New topics are made only for techniques or areas no topic covers yet, so topics collect articles over weeks instead of one topic per story.

## For you: ratings and personal ranking

The app learns what you like and ranks articles for you. It uses no AI and costs nothing: it compares articles by meaning, using the stored embedding vectors, and by topic and source.

- **👍 / 👎** on every article (Feed, Updates, topic lists and the explainer). Click again to clear.
- The app also learns from what you do: **Done** (strong), **Explain** and **opening** an article (weak), and **deleting a single article** (weak "not interested"). Bulk deletes don't count.
- After **5 liked articles**, every article gets a **✦ For you** score from 0 to 100. Hover over it to see why, e.g. *"Similar to 'DexLink…', which you liked"* or *"You liked 4 articles about Robot Manipulation"*.
- **Feed → Sort → For you** lists the best matches first. **Updates → Top for you this week** shows the best unread picks of the last 7 days.
- Ratings are kept even after an article is deleted or cleaned up, so the app doesn't forget.
- Newest and Most important stay available, so you still see things outside your usual interests.

Test on the author's data (30 liked articles): for each Done article, the app was trained without it and ranked it at the **80th percentile on average** (median); random would be about 50.

## Your own domains

**Settings → Domains** lists the fields the app follows (default: Robotics, Physical AI, AI).

- **Add** up to 8 domains, each with a colour and a one-line description. The AI reads the description to decide which articles belong there, so write what the field covers (e.g. *"Gene editing, protein design, lab automation, synthetic biology."*).
- **Rename** a domain, and its existing articles, topics and sources follow.
- **Delete** a domain, and its **sources, articles and topics are deleted too** (the dialog shows how many). Articles in **My Bucket** are kept, and articles from its sources that were sorted into another domain stay there. It can't be undone.
- Then add sources for the new field in **Sources pipeline** (most sites have an RSS feed).

New articles are sorted into the new domains from the next **Refresh**. Filters, colours, charts and page titles all follow your domains.

## Daily use

- **Refresh** whenever you want news; nothing runs in the background.
- **Refresh only some domains:** click **▾** next to Refresh, tick the domains you want, and click **Refresh selected**. Only those domains' sources are fetched and their articles grouped, which is faster; other domains' waiting articles stay queued. Your choice is saved, so the button then reads e.g. "Refresh 2 of 4". Choose **All** to go back. Example on real data: all 38 sources in 14 s, Robotics only (17 sources) in 7 s, with Fast grouping.
- **Opening** an article (it opens in your browser) dims it as *read*.
- **Mark done** saves an article to **My Bucket**. **🗑** deletes it. Deleted articles never come back on later refreshes, even when you refresh the same domain again. The app remembers their (normalized) links: tracking tags, `www.`, trailing `/`, and arXiv versions or pdf/abs links count as the same article. The same story at a **different link** (e.g. another news site) can still arrive once. Deleting a *source* does not delete its articles. There is no undo for deletes yet.
- **Same story, several sources:** when the same story arrives from different sources within 5 days (for example *The Robot Report* and a Google News copy, or one Google News feed carrying the same news from Reuters, Forbes and others), the Feed shows it **once**, with **+N sources ▾** to see the other copies. The publisher's own link is preferred over Google News, so **Explain** can read it. Counts, charts and topics count each story once. If two articles were merged by mistake, open **+N sources** and click **Not a duplicate**. Deleting a story deletes all its copies.
- **Feed → Select** deletes many articles at once; **Delete all matching** removes everything the current filters show (it asks first).
- **Settings → Refresh → Keep articles for N days** (default 60, 0 = forever). Older articles not in My Bucket are removed at start-up and after each refresh.

## Adding sources with any AI (easiest)

Don't know which URLs to use for a field? Let any AI chat find them:

1. Open **Settings → Domains** and click **AI prompt for sources** under a saved domain, or **Settings → Sources pipeline → Add with AI**.
2. **Copy prompt** (or **Download .md**, which saves `Sources prompt - <Domain>.md` to your Downloads folder). The prompt is written for that domain: it explains the app, the source types and URL formats, your domain description and the sources you already have, and asks the AI for a table.
3. Paste it into **any AI chat**: ChatGPT, Gemini, Claude or your local model. It answers with a table: **Name | URL | Type | Domain**.
4. Back in the app, paste the whole answer into **Paste the AI's table** and click **Check rows**. The app tests every URL (Custom JSON rows are auto-detected). Working rows are ticked; broken or duplicate ones show why.
5. Click **Add all N working sources to graph**, right below Check rows, to add every working row at once. Or untick rows and use **Add N sources** at the bottom. They appear connected in the pipeline, ready for the next **Refresh**.

AIs sometimes invent feed URLs, so the app only adds what passes its test.

## Adding your own sources

**Settings → Sources pipeline** shows every source as a node connected to the **R.TechnoSprint** hub, which connects to your **AI provider**.

1. Click **Add source**, enter a name and URL, pick the type (usually *RSS / Atom feed*; most sites have one at `/feed`, `/rss` or `/feed.xml`) and a domain.
2. Click **Test this source** to see how many articles it finds and a few titles.
3. Click **Add node**, then drag from the node's right dot to **R.TechnoSprint** to connect it.
4. To pause a source, click its line and press **Delete**; to remove it, open the node and press 🗑.
   To remove **many at once**, click **Remove sources**: sources are listed by domain, tick them (or a whole domain), and click **Delete N sources**. Articles already collected are kept. There is no undo (**Reset** only restores the default sources).
5. **3D** shows the whole pipeline in 3D. Rotate with the mouse, scroll to zoom, click a source to edit it.
6. **Layout:** **By domain** (default) shows each domain as its own labelled section, so sources are easy to tell apart, and new sources land in the right section automatically. **Manual** lets you drag nodes anywhere; positions are saved.

Each node shows its last fetch result: ✓ articles found or ✕ the error.

**Tip: prefer the publisher's own feed over Google News.** Google News feeds work for collecting headlines, but their links are redirect pages, so **Explain** can only use the title and summary for those articles. Most news sites have their own feed (`/feed`, `/rss`).

**Source types and what URL to use**

| Type | Use it for | URL |
| :--- | :--- | :--- |
| RSS / Atom feed | News sites, blogs, journals, YouTube, Reddit, Substack | The site's feed, e.g. `…/feed`, `https://www.reddit.com/r/robotics/.rss` |
| arXiv query | New papers in an arXiv category | `https://export.arxiv.org/api/query?search_query=cat:cs.RO&sortBy=submittedDate&sortOrder=descending&max_results=40` |
| GitHub repo search API | New repos on a topic | `https://api.github.com/search/repositories?q=topic:robotics+created:%3E{since}&sort=stars&order=desc&per_page=15` |
| Hacker News search API | Popular discussions on a keyword | `https://hn.algolia.com/api/v1/search_by_date?query=robot&tags=story&numericFilters=points%3E15&hitsPerPage=30` |
| Hugging Face papers API | Hugging Face daily papers | `https://huggingface.co/api/daily_papers` |
| **Custom JSON API** | Any public JSON API (no API key) | The API's URL, then map its fields (below) |

`{since}` in any URL is replaced with the date 21 days ago.

**Custom JSON API: use any JSON API without code**

1. Choose **Type → Custom JSON API** and paste the API URL, e.g. `https://dev.to/api/articles?tag=robotics&per_page=30`.
2. Click **Auto-detect**. The app finds the list of entries and fills in the mapping. A table shows the fields of the first entry.
3. Check the five fields:

   | Field | Meaning | Example |
   | :--- | :--- | :--- |
   | List of entries | Where the list is (dots for nesting; empty = the JSON itself is the list) | `hits`, `data.articles` |
   | Title * | Key holding the title | `title`, `full_name`, `paper.title` |
   | Link * | Key holding the web link, **or** a template | `html_url`, `https://news.ycombinator.com/item?id={objectID}` |
   | Date | Key holding the date (ISO, `YYYY-MM-DD`, Unix seconds or milliseconds) | `published_at`, `created_at_i` |
   | Summary | Key holding a short description | `description`, `abstract` |

4. **Test this source** → **Add node** → connect, as for any source.

Limits: public APIs only (no API-key headers yet), GET requests only, one list per source. Entries without a title or an `http(s)` link are skipped.

## Data and privacy

Everything stays on your computer in `~/.local/share/com.rtechnosprint.app/`:

| File | Holds |
| :--- | :--- |
| `rtechnosprint.sqlite` | Articles (with their explainers and embedding vectors), topics, update log (with the domains each refresh covered), AI usage, deleted-article list |
| `api_key`, `gemini_key`, `local_key`, `groq_key`, `deepseek_key` | API keys, readable only by your user (mode 0600). Env vars `ANTHROPIC_API_KEY`, `GEMINI_API_KEY`, `GROQ_API_KEY`, `DEEPSEEK_API_KEY`, `OPENAI_COMPAT_API_KEY` also work. |
| `settings.json` | Provider, models, prices, refresh limit, retention days, your domains, explainer prompt |
| `sources.json` | Sources, their on/off state and node positions |

Only article titles and short snippets (and, for explainers, the text the app read from that article's link) are sent to the AI provider you choose. Nothing is sent when you use a local model. Cloud providers (Claude, Gemini, Groq, DeepSeek) handle that text under their own terms; Gemini's free tier may use prompts to improve Google's products, and DeepSeek's servers are in China.

Questions, bugs or ideas: **[oyasimraja1316@gmail.com](mailto:oyasimraja1316@gmail.com)** (see *Help and feedback* in [`README.md`](README.md#help-and-feedback)).
