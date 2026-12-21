<p align="center">
  <img src="docs/icon.png" alt="Relay icon" width="128" height="128">
</p>

<h1 align="center">Relay</h1>

<p align="center">
  <strong>One chat, three AI coding assistants.</strong><br>
  Switch between ChatGPT (Codex), Claude (Claude Code) and Gemini (Antigravity) in the same conversation,<br>
  using the subscriptions you already have.
</p>

<p align="center">
  <a href="../../releases/latest"><img alt="Latest release" src="https://img.shields.io/github/v/release/omnizito/relay?label=download&color=5ed6a8"></a>
  <img alt="Platform" src="https://img.shields.io/badge/platform-Windows%20x64-1f2933">
  <img alt="Built with" src="https://img.shields.io/badge/built%20with-Rust%20%2B%20Tauri%20%2B%20Solid-1f2933">
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-5ed6a8"></a>
</p>

<p align="center">
  <img src="docs/screenshot.png" alt="Relay main window with the model and effort picker open" width="860">
</p>

## What it is

Relay is a small Windows desktop app that puts the official command-line clients for **Codex**, **Claude Code** and **Antigravity** behind a single chat window. You pick a model for each message. The whole thread, including earlier replies from other models, goes to the one you chose. Ask Claude to review what GPT wrote, then hand the fix to Gemini, without copying anything between apps.

Relay doesn't use API keys. Each client signs in with your existing ChatGPT, Claude or Google subscription and uses its own quota.

## Features

- **One thread, any model.** Pick the client, model and reasoning effort per chat. Switching never sends anything; only the model you send to sees the thread.
- **Projects with memory.** Attach a folder and the selected model can read and edit files there. Relay keeps per-project notes (handoff, tasks, decisions, architecture) as plain Markdown that you can open as an Obsidian vault.
- **Approved terminal commands.** Models can ask to run PowerShell commands such as tests or builds. Each command waits for your approval unless you turn on auto-approve for a trusted project.
- **Usage you can trust.** Live quota bars per client with when each limit resets, plus a Context view with per-request input, output, cache hits and context-window use. Missing values show as missing, not as zero.
- **Fast, verified.** On ChatGPT models, Fast requests priority service per chat. Each reply shows whether the server actually delivered it, matched by response ID.
- **Private by default.** Chats, drafts and usage are stored locally and encrypted per chat with Windows Data Protection. No cloud sync.
- **Sign in from the app.** If a client is signed out, click **Sign in** and its own login opens in a console window.

## Requirements

- Windows 10 or 11, x64
- [Microsoft Edge WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) (preinstalled on Windows 11)
- At least one of these clients, installed and signed in with a subscription:
  - [Codex CLI](https://developers.openai.com/codex/cli/) (ChatGPT)
  - [Claude Code](https://code.claude.com/docs/en/setup) (Claude)
  - [Antigravity CLI](https://antigravity.google/docs/cli/) (Gemini)

## Install

1. Download `Relay-<version>-windows-x64.zip` from [Releases](../../releases/latest).
2. Optionally, check it against the `.sha256` file next to it:
   ```powershell
   (Get-FileHash .\Relay-0.10.2-windows-x64.zip).Hash.ToLower()
   ```
3. Extract it and run `relay-desktop.exe`. The ZIP includes `README.txt`, a full user guide.

## Quick tour

| Action | How |
|---|---|
| Send | <kbd>Enter</kbd> (<kbd>Shift</kbd> + <kbd>Enter</kbd> for a new line) |
| New chat | <kbd>Ctrl</kbd> + <kbd>N</kbd> |
| Search chats | <kbd>Ctrl</kbd> + <kbd>F</kbd> |
| Toggle sidebar | <kbd>Ctrl</kbd> + <kbd>B</kbd> |
| Change model or effort | Click the model name below the message box |
| Attach a project | **Open project** → choose a folder |
| Rename, pin or delete a chat | Right-click it in the sidebar |

## Build from source

You need Rust (2024 edition), Node.js and the Windows x64 build tools.

```powershell
npm --prefix ui ci            # install UI dependencies
cargo fmt --all -- --check    # formatting check
.\package.ps1 -SkipInstall    # build UI, run tests, build and package the release ZIP
node ui/tests/shared.mjs      # offline UI smoke test (Playwright)
```

The packaged ZIP and its checksum are written to `dist/`.

## Project layout

| Path | What it holds |
|---|---|
| `src/shared.rs` | Turn dispatch, client invocation, events |
| `src/shared/desktop.rs` | Bridge between the Rust backend and the UI |
| `src/shared/store.rs` | Encrypted chat storage |
| `src/shared/project.rs` | Projects and Markdown memory |
| `src/shared/usage.rs` | Usage parsing and Fast tier matching |
| `src/agents.rs` | Client discovery, sign-in status and sign-in launch |
| `ui/src` | Solid + TypeScript interface |
| `package.ps1` | Build, test and package script |

## Privacy and safety

- Relay runs the official clients on your machine. Their own data and history policies apply.
- Attached project folders are readable and editable by the chosen model. Use trusted folders without secrets.
- Approved commands run with your Windows permissions. Review each one before allowing it.
- API-key environment variables are removed before a client runs, so usage always goes to your subscription.

## License

Relay is released under the [MIT License](LICENSE).

## Disclaimer

Relay is an independent project. It is not affiliated with or endorsed by OpenAI, Anthropic or Google. ChatGPT, Codex, Claude, Claude Code, Gemini and Antigravity are trademarks of their respective owners.
