![Something Potentially Absolute — local-first coding agent](assets/readme-banner.png)

<div align="center">
  <p><strong>Something Potentially Absolute</strong> is a desktop coding agent built with Rust and Tauri 2.</p>
  <p>
    <img src="https://img.shields.io/badge/version-0.1.0-d4d4d8?style=flat-square&labelColor=18181b" alt="Version 0.1.0">
    <img src="https://img.shields.io/badge/Rust-agent%20core-d4d4d8?style=flat-square&labelColor=18181b" alt="Rust agent core">
    <img src="https://img.shields.io/badge/Tauri-2-d4d4d8?style=flat-square&labelColor=18181b" alt="Tauri 2">
  </p>
</div>

Explore a workspace, discuss changes with a local or cloud model, and review proposed edits and commands before they run. The desktop interface keeps project sessions on the left and a collapsible file explorer on the right.

## Features

- **Local and cloud models** — Ollama native chat and OpenAI-compatible Chat Completions, with streaming responses.
- **Thinking view** — reasoning tokens (Ollama thinking models, or `reasoning_content` deltas) stream into a collapsible “Thinking” block, ChatGPT-style.
- **Formatted while streaming** — the answer renders as Markdown (headings, lists, tables, code) live as tokens arrive, and the top bar shows the model’s token generation speed in tokens/sec.
- **Workspace tools** — list and read text files, propose writes, exact-text edits, file deletion, and run approved commands.
- **Antigravity-style permission modes** — Request Review (ask before every file change and command, the default), Auto (file changes run on their own; commands and downloads still ask), or Turbo (everything runs without asking), picked from a popover above the composer; it applies to the active conversation. Approval cards also offer **Always allow** to stop asking for that tool for the rest of the chat.
- **Permission rules** — `deny`/`allow` lines in Settings (`deny command(sudo)`, `deny write_file(*.env)`, `allow command(git status)` — `*` matches everything, `*.env` matches any name ending in .env), applied in every mode with Deny > Ask > Allow precedence — a deny rule blocks even in Turbo.
- **Web access** — the agent can `fetch_url` (read a public page or text resource as plain text; GET only) and `download_file` (save a public asset into the workspace, approval-gated like file writes, ≤ 25 MiB). Both refuse non-HTTP(S) URLs and loopback/private/link-local hosts, including after redirects. Fetched content is wrapped and labeled as untrusted data. `deny download_file(*.exe)`-style rules apply in every mode.
- **Automatic context compaction** — when the transcript nears the model's context window (~75% of the configured size), the oldest turns are summarized by the model (PLAN.md is kept verbatim, recent turns untouched), so long sessions keep working instead of overflowing or stalling mid-thought. If summarization fails, older turns are dropped cleanly.
- **Plan mode** — a composer toggle: the agent drafts a numbered plan in `PLAN.md` and changes nothing else (enforced in the core, not just the prompt); a “Plan ready” card then offers one-click execution with the plan approved.
- Deletions always end up in the Recycle Bin. In Request Review, a delete approval lists the whole workspace as tickable checkboxes (proposed files pre-ticked), so one click deletes exactly the ticked files.
- **Project sessions** — persistent conversations grouped by workspace.
- **Desktop interface** — light and dark modes, four color themes, formatted Markdown replies, and a startup logo shimmer.
- **File references** — attach local file paths to a prompt using the plus button.
- **Model cleanup** — on normal exit, request that Ollama unload models used by the app.

## Getting started

### Prerequisites

- Rust with Cargo
- Node.js 22 and npm
- [Tauri 2 platform prerequisites](https://v2.tauri.app/start/prerequisites/) for your operating system
- Ollama or an OpenAI-compatible provider with tool-calling support

### Run from source

~~~powershell
npm ci
npm run dev
~~~

Open a project with the folder button. In **Settings**, select a provider and enter its model details.

### Local Ollama

1. Start Ollama and download a tool-capable model, for example with `ollama pull qwen3:8b`.
2. Select **Ollama · local** in Settings.
3. Set the server URL to `http://127.0.0.1:11434`, detect installed models, and select your model.
4. Start with an 8,192-token context or choose 4,096 if memory is limited.

Local Ollama does not require an API key. Model unloading is best effort and affects other clients using the same model on that server. The Ollama service stays running.

### Cloud providers

Select **OpenAI-compatible · cloud** and enter the provider's base URL, model ID, and API key. A typical base URL is `https://api.openai.com/v1`. The key is held in the app's memory and must be entered again after restarting. Requests and selected workspace content are sent to the configured provider.

## Build and test

~~~powershell
# Run the Rust tests
cargo test --locked -p spa-agent-core

# Build the frontend
npm run ui:build

# Create an optimized desktop build and platform installers
npm run build
~~~

For an optimized executable without installers, run `npm run tauri -- build --no-bundle`. Build outputs are under `target/release` and are excluded from Git.

Icons are [Lucide](https://lucide.dev) (ISC license).

## Project layout

~~~text
crates/agent-core/   Model loop, provider integration, and workspace tools
src-tauri/           Desktop commands, session storage, and native window
ui/                  React interface, styling, and Markdown rendering
assets/              Repository artwork
scripts/             Logo and banner generation
docs/                Architecture and implementation notes
licenses/            Third-party license notices
~~~

See [the architecture notes](docs/architecture.md) for the agent loop and workspace design.

## Version 0.1.0

This initial release focuses on the desktop coding workflow. Responses stream and render live, file operations handle UTF-8 text up to 512 KiB, and commands have a 60-second timeout. File attachments send paths only. Image understanding, terminal emulation, and full Pi extension parity are not implemented.

## Acknowledgements

The agent design references [Pi](https://github.com/earendil-works/pi). The interface uses [Magic UI](https://magicui.design/) components. Third-party notices are in [licenses](licenses/). Project instructions in `.agents/skills` are discovered by the app's skill reader.

## License

This project is licensed under the [MIT License](LICENSE). Third-party components retain their respective licenses.
