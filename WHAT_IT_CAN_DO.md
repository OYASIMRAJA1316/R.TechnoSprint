# What R.TechnoSprint can do for you

**R.TechnoSprint is a free desktop app that tells you what is new in the fields you follow, sorts it into clear topics, and explains any article in plain words.**

It comes ready for **Robotics, Physical AI and AI**, and you can switch it to any fields you like, such as Biotech, Climate Tech or Space.

---

## The problem it solves

Every week brings hundreds of new papers, blog posts, news stories and code projects. Nobody can read them all, and most news apps either show everything in one long list or need a paid subscription.

R.TechnoSprint does the sorting for you:

```
 Hundreds of new papers, posts, news and repos
                     │
                     ▼
     Sorted into YOUR fields and clear topics
                     │
                     ▼
   "What's new since you last looked?"  +  "Explain this to me"
```

---

## What you can do

### 1. See what is new, at a glance
- Press **Refresh** and the app collects the latest items from trusted places: arXiv papers, Hugging Face, IEEE Spectrum, The Robot Report, NVIDIA, DeepMind, OpenAI, GitHub, Hacker News and more.
- The **Updates** page shows the **new topics** that appeared since your last visit, marked **NEW**, plus the top stories and a short history of each refresh.
- Want just one field today? Use **Refresh ▾** to update only the fields you pick. It's quicker.

### 2. Follow technologies, not just headlines
- Every article is placed in one of your **fields** (for example *Robotics*) and tagged with **topics** (for example *Humanoid Robots* or *Robot Learning*).
- The **Topics** page shows one card per technology, with how much news it is getting.
- The **Timeline** shows which topics were busy on which days.
- The **Topic Map** shows how technologies connect: topics that appear in the same articles are joined by lines.

### 3. Get any article explained
Click **Explain** on any paper, post or code project. The app opens the link itself and writes a short explainer:

| Section | What you get |
| :--- | :--- |
| What it is | The idea in two or three sentences |
| Key points | The main facts |
| Why it matters | Why people in the field care |
| Who it helps | Which kinds of people or companies can use it |
| How to try it | First steps if you want to use it |
| Links | Where to read more |
| Limitations | What's missing or uncertain |

Explainers are saved, so opening one again is instant and free. If a page can't be read (for example a login page), the explainer says so and offers **Read page again**.

### 4. Find exactly what you need
The **Feed** lists every article. You can:
- search by words, or filter by source, topic, date, importance and read/unread;
- tick **Papers only** to see just research papers;
- sort by newest, most important, or **For you** (what you are most likely to want, see below);
- see each story **once**: when several sites report the same news, it appears as one article with **+N sources** to see the others;
- mark articles **Done** to keep them, or delete the ones you don't need.

### 5. Keep what matters
- **Mark done** saves an article to **My Bucket**, your personal reading list. It stays there until you remove it.
- Everything else is cleaned up automatically after 60 days (you can change this), so the app never gets cluttered.
- Articles you delete never come back.

### 6. Make it yours
- **Your own fields:** add up to 8, each with a colour and a one-line description of what belongs there.
- **Your own sources:** add any website feed in a visual map of your sources, grouped by field.
- **Let any AI find sources for you:** the app writes a ready-made request you paste into ChatGPT, Gemini or Claude. Paste the answer back, and the app checks every link and adds the ones that work.
- **Clean up in one go:** remove many sources at once, picked from a list grouped by field.

### 7. Let it learn what you like
- Press **👍** or **👎** on any article. The app also notices what you keep (**Done**), explain and open.
- After about 5 liked articles, every article gets a **For you** score from 0 to 100, with a short reason such as *"Similar to an article you liked"*.
- The **Updates** page shows your **Top for you this week**, and the Feed can be sorted **For you**.
- It all happens on your computer, with no AI cost. Newest and Most important stay available, so you still see things outside your usual interests.

---

## Which AI does the work, and what it costs

You choose. The app works with any of these:

| Option | Cost | Good to know |
| :--- | :--- | :--- |
| **Gemini** | Free tier available | Easiest free start; the free tier has daily limits |
| **Groq** | Free tier available | Very fast; free tier has per-minute limits |
| **DeepSeek** | Low cost (a refresh of ~150 articles cost about 7¢ in a test) | Pay in advance; servers are in China |
| **Claude** | Paid (about 1–2¢ per refresh) | Best quality |
| **Your own computer** (Ollama) | Free | Private: nothing leaves your computer. Needs a graphics card for good speed |

You can also choose how articles are sorted:

| Method | Speed | Notes |
| :--- | :--- | :--- |
| **Fast** | Seconds | A small model on your computer sorts articles. Free |
| **Hybrid** (default) | A few minutes | Fast for most articles; the AI checks the unsure ones |
| **AI** | Slowest | The AI sorts every article; best topic names |

The **Updates** page shows how much each AI has cost so far, and **Clear usage** resets the counter.

---

## A typical day

1. Open the app and press **Refresh** (or **Refresh ▾** for one field).
2. Look at **New topics since you last looked** on the Updates page.
3. Click a new topic, or a top story, and press **Explain**.
4. **Mark done** anything worth keeping. It goes to **My Bucket**. Press **👍 / 👎** on articles you like or don't, so **Top for you** gets better.
5. Once a week, check the **Timeline** and **Topic Map** to see which technologies are rising.

---

## Your data stays with you

- Everything is stored **on your own computer**. There's no account and no cloud sync.
- Only article titles, short summaries and, for explainers, the article text are sent to the AI you choose. With a model on your own computer, nothing is sent anywhere.
- API keys are stored in files only your user account can read.

---

## Good to know

- It is a **Linux** desktop app for now (Ubuntu, Debian, Fedora, or any Linux with the portable AppImage).
- **Refresh is manual.** Nothing runs in the background.
- **Explainers are a starting point, not a source to cite.** Always open the original before relying on it.
- **Google News links** can't be read by the explainer (they are redirect pages). Prefer a site's own feed.

For installation and setup, see [`README.md`](README.md). For how to use every feature, see [`USER_GUIDE.md`](USER_GUIDE.md).

Questions, bugs or ideas: **[oyasimraja1316@gmail.com](mailto:oyasimraja1316@gmail.com)** (see *Help and feedback* in [`README.md`](README.md#help-and-feedback)).
