# R.TechnoSprint

A Linux desktop app that collects the latest papers, posts, news and code repos for the fields you follow (**Robotics, Physical AI and AI** by default), sorts them into technology topics, shows what is new, and explains any article in plain words.

This page covers **installation, setup and troubleshooting**. For a 5-minute demo walkthrough, see [`USER_GUIDE.md`](USER_GUIDE.md#your-first-demo-5-minutes). What it can do: [`WHAT_IT_CAN_DO.md`](WHAT_IT_CAN_DO.md) · How to use every feature: [`USER_GUIDE.md`](USER_GUIDE.md)

## Step 0: What you need

| Need | Details |
| :--- | :--- |
| Computer | Linux, 64-bit (Ubuntu 22.04+ / Debian / Mint / Fedora / openSUSE, or any distribution for the AppImage) |
| Internet | To collect articles and to use a cloud AI |
| An AI (pick one in Step 2) | A free **Gemini** or **Groq** key, a paid **Claude** or **DeepSeek** key, **or** a model on your own computer (needs an NVIDIA GPU with 8 GB+ for good speed) |
| Optional | **Ollama** for Fast grouping (Step 3) |

## Step 1: Install

Download the package for your system from the **[latest release](../../releases/latest)** (under *Assets*):

| Your system | File |
| :--- | :--- |
| Ubuntu, Debian, Mint | `R.TechnoSprint_0.2.7_amd64.deb` |
| Fedora, RHEL, openSUSE | `R.TechnoSprint-0.2.7-1.x86_64.rpm` |
| Any other Linux desktop | `R.TechnoSprint_0.2.7_amd64.AppImage` |

Then install it:

```bash
sudo apt install ./R.TechnoSprint_0.2.7_amd64.deb          # Ubuntu / Debian / Mint
sudo dnf install ./R.TechnoSprint-0.2.7-1.x86_64.rpm       # Fedora / RHEL / openSUSE (zypper)
# or the portable file (any distribution, no install):
chmod +x R.TechnoSprint_0.2.7_amd64.AppImage && ./R.TechnoSprint_0.2.7_amd64.AppImage
```

Use the full path if the file isn't in your current folder, e.g. `sudo apt install ~/Downloads/R.TechnoSprint_0.2.7_amd64.deb`. Then start **R.TechnoSprint** from the app menu.

The packages are not signed yet, so `dnf` may warn about skipped OpenPGP checks. The AppImage needs a normal desktop system; on a minimal install, use the `.deb` / `.rpm` or first run `sudo apt install libgbm1 libegl1`. Tested on clean Ubuntu 22.04, Ubuntu 24.04 and Fedora 41.

## Step 2: Connect an AI

Open **Settings → AI provider**, click a card, paste its key and click **Save key**. The app tests the key before saving.

| Provider | Cost | Setup | Notes |
| :--- | :--- | :--- | :--- |
| **Claude** | Paid (roughly 1–2¢ per refresh, a few cents per explainer) | Key from platform.claude.com | Best quality |
| **Gemini** | Free tier or paid | Key from aistudio.google.com/apikey | The free tier has daily limits |
| **Local / OpenAI-compatible** | Free on your own computer | Install Ollama or LM Studio, download a model (e.g. `ollama pull qwen3:8b`), enter the server URL | Private: runs on your own GPU. Also works with hosted OpenAI-compatible services (e.g. Kimi, OpenRouter): enter their base URL, model and key. |
| **Groq** | Free tier or paid (gpt-oss-20b: $0.075 / $0.30 per 1M tokens in / out) | Key from console.groq.com/keys | Very fast. Free tier has per-minute limits; a big refresh may stop with "rate limit (429)" and the rest wait for the next refresh |
| **DeepSeek** | Paid, low cost (deepseek-flash: $0.30 / $1.20 per 1M tokens at peak, half off-peak) | Key from platform.deepseek.com/api_keys, prepaid balance | Servers in China. Grouping runs with thinking off; explainers use thinking |

Then check **Settings → Prices**: the price per model is pre-filled. Local models not in the list count as $0; Claude, Gemini, Groq and DeepSeek models fall back to built-in prices. Gemini has a "free tier" switch.

### Local model setup (free, private)

A local model runs on your own computer: no API key, no cost, and nothing leaves your machine. This example uses **Ollama** with a **Qwen** model on Linux; LM Studio or vLLM work the same way through their OpenAI-compatible URL.

**1. Install Ollama** (it installs as a background service and detects an NVIDIA GPU automatically):

```bash
curl -fsSL https://ollama.com/install.sh | sh
ollama --version
curl http://localhost:11434/api/tags      # prints {"models":[]} when the server is running
```

**2. Download a model.** Pick the largest one that fits in your graphics memory (GPU VRAM), leaving 1–2 GB spare:

| Model | Download | GPU memory needed | Notes |
| :--- | :-: | :-: | :--- |
| `qwen3.5:4b` | 3.3 GB | ~6 GB | Fastest, lowest quality |
| `qwen3:8b` | 5.2 GB | ~8 GB | Good starting point |
| `qwen3.5:9b` | 6.6 GB | ~10 GB | Newer generation, good balance |
| `qwen3:14b` | 9.3 GB | ~12–16 GB | Better quality, slower |
| `qwen3.5:27b` | 17.5 GB | 24 GB+ | Too big for a 16 GB GPU (it spills onto the CPU and is very slow) |

Sizes were checked in Ollama's library on 2026-11-28; newer models may exist at ollama.com/library.

```bash
ollama pull qwen3:8b
ollama run qwen3:8b "Say hello in one line"
ollama ps          # PROCESSOR should show "100% GPU"
```

**3. Give the model a bigger context window.** The app sends 8 articles per request, and Ollama's default window is small:

```bash
sudo systemctl edit ollama
```

Add these lines in the editor, then save:

```
[Service]
Environment="OLLAMA_CONTEXT_LENGTH=16384"
```

```bash
sudo systemctl daemon-reload && sudo systemctl restart ollama
systemctl show ollama -p Environment     # should now list OLLAMA_CONTEXT_LENGTH=16384
ollama ps                                # after the next request, CONTEXT should read 16384 (not 4096)
```

If `ollama ps` still shows `CONTEXT 4096`, the setting was not applied, and Ollama silently cuts off long prompts, which makes grouping worse.

**4. Connect R.TechnoSprint:** **Settings → AI provider → Local / OpenAI-compatible**:
- **Server URL:** `http://localhost:11434/v1` (LM Studio usually uses `http://localhost:1234/v1`).
- **Model for grouping items** and **Model for article explainers:** the name you pulled, e.g. `qwen3:8b`.
- Click **Save & test connection**, then **Refresh**.

**What to expect:** $0 cost and full privacy. Grouping 150 articles takes about 19 requests, so a refresh takes a few minutes. Topic grouping and explainers are a bit less precise than with Claude.

**GPU use is normal.** If you use a local model, the GPU runs at high load while a refresh groups articles. This is expected and stops when the refresh ends. To use the GPU less:

| Option | Effect |
| :--- | :--- |
| **Settings → Refresh → Fast** grouping | The small embedding model groups ~100 articles in ~10 s; the chat model is used only for **Explain** |
| **Hybrid** | Only the least certain ~30% of articles go to the chat model |
| **Refresh ▾** with fewer domains, or fewer **items per refresh** | Fewer articles per refresh |
| **Groq** or **DeepSeek** as AI provider | The work runs in the cloud; the GPU stays idle |

**Troubleshooting**

| Message in the app | Fix |
| :--- | :--- |
| "Can't reach the model server" | `sudo systemctl start ollama` and check the URL |
| "Model '…' not found" | `ollama pull <exact model name>`; check the name with `ollama list` |
| "The model's answer was cut off" | Step 3 was not applied, or use a smaller model |
| Very slow | `ollama ps` shows CPU instead of GPU: pick a smaller model |
| GPU at ~100% and hot during Refresh | Normal while the AI groups articles (see *GPU use is normal* above). Use Fast or Hybrid grouping to shorten it |
| `ollama ps` shows `CONTEXT 4096` | `OLLAMA_CONTEXT_LENGTH` was not applied: redo step 3 and restart Ollama |
| Which program is using Ollama? | `ss -tnp \| grep 11434` lists the connected programs (R.TechnoSprint shows as `r-technosprint`) |

## Step 3 (optional): Fast grouping

Grouping with an embedding model takes seconds instead of minutes. It needs Ollama (install it as in *Local model setup*, step 1), then:

```bash
ollama pull embeddinggemma      # 622 MB
```

In the app: **Settings → Refresh → How new articles are grouped** → choose **Fast** or **Hybrid** (default) → **Save & test**. Without it, the app uses your AI for grouping and says so in the update log.

## Step 4: First refresh

Click **Refresh** (top right). The app starts with three domains (**Robotics, Physical AI, AI**) and 19 built-in sources; topics appear only after this first refresh.

The **first refresh** uses your AI to create the first topics (up to 150 articles): about 1–2 minutes with a cloud AI, a few minutes with a local model. From the second refresh on, **Hybrid** grouping (the default) takes over and is much faster. Without an AI, Fast grouping still sorts articles, with simpler keyword topic names. The progress bar shows each stage.

## Troubleshooting

| Problem | Fix |
| :--- | :--- |
| `E: Unsupported file … given on commandline` | apt can't find the file: use the full path to the `.deb` |
| "No … API key" when refreshing | Step 2: add and save a key for the selected provider |
| "rate limit (429)" or "quota reached" | Free-tier limit: wait, refresh fewer domains (Refresh ▾), or use Fast grouping |
| "insufficient balance (402)" (DeepSeek) | Top up your DeepSeek account |
| Explain says "the page couldn't be read" | Click **Read page again**. Google News links and login or PDF pages can't be read |
| "Fast grouping unavailable" in the update log | Ollama isn't running or `embeddinggemma` isn't pulled (Step 3) |
| Local model problems | See the troubleshooting table in *Local model setup* above |

## Update or uninstall

- **Update:** install the newer package the same way. A higher version upgrades in place, and your data and settings are kept.
- **Uninstall:** `sudo apt remove r-techno-sprint` (or `sudo dnf remove r-techno-sprint`). Your data stays in `~/.local/share/com.rtechnosprint.app/` until you delete it.

**Coming from TechnoUpdates (the old name)?** R.TechnoSprint is installed as a separate package with its own data folder, so it starts fresh: set up the AI provider, domains and sources again. Remove the old app so the menu shows only one:

```bash
sudo apt remove techno-updates
# optional, deletes the old app's articles, API key and sources:
rm -rf ~/.local/share/com.technoupdates.app
```

## Build from source

R.TechnoSprint is open source (MIT). To build the packages yourself:

1. System packages (once, Ubuntu 22.04+ or similar):
   ```bash
   sudo apt update
   sudo apt install -y libwebkit2gtk-4.1-dev build-essential curl wget file \
     libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev
   ```
2. Rust (once): `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh`
3. Node.js 20 or newer.
4. Build:
   ```bash
   git clone https://github.com/OYASIMRAJA1316/R.TechnoSprint.git
   cd R.TechnoSprint
   npm install
   npm run tauri build
   ```
   The packages are written to `src-tauri/target/release/bundle/deb/`, `.../rpm/` and `.../appimage/`.

For development: `npm run tauri dev` runs the app with live reload, and `cd src-tauri && cargo test --no-default-features` runs the core tests.

## More

| Document | For |
| :--- | :--- |
| [`WHAT_IT_CAN_DO.md`](WHAT_IT_CAN_DO.md) | A plain-language overview for new users |
| [`USER_GUIDE.md`](USER_GUIDE.md) | A 5-minute demo, then every feature: screens, grouping, domains, daily use, sources, Custom JSON, privacy |

## Help and feedback

Found a bug, stuck during setup, or have an idea? Email **[oyasimraja1316@gmail.com](mailto:oyasimraja1316@gmail.com)**.

Please include:
- the app version (in your package file name, e.g. `0.2.7`) and your Linux version (e.g. Ubuntu 24.04);
- what you did, what you expected, and what happened;
- a screenshot, and any message from the **Update log** (Updates page) or the error shown in the app.

**Never send your API keys.** If a message shows a key, blank it out first.

## Licence

MIT. See [`LICENSE`](LICENSE).
