Relay for Windows x64

Extract the ZIP and open relay-desktop.exe. Relay opens in Shared using
the Microsoft Edge WebView2 Runtime.

Shared projects and Obsidian

Click Open project, then Choose project folder. Use a trusted folder
without secrets. The selected model can read, create and directly edit
files there. Switch models and ask the next one to continue. Relay saves
the folder with this chat. For a fresh chat, choose the same folder again.

Click the folder name to review or edit memory and open it in Obsidian.
Save a note before switching notes. If Obsidian changed it on disk, copy
your edits before reloading.

Relay writes plain Markdown under Documents\Relay Brain\Projects.
If needed, open Relay Brain as a vault in Obsidian. Obsidian can be closed
while Relay works. Disconnecting or deleting a chat keeps files and notes.
Moving a project to another path gives it separate memory.

Each project turn sends recent chat, excerpts from this project's notes,
up to 800 filtered paths and requested file contents to the chosen client.
Hidden names, common secret names and build folders are filtered, but
ordinary source files may contain secrets. A turn can use up to ten
requests. Direct edits handle UTF-8 text up to 128 KiB per file. Check the
changes on disk, especially after an interrupted turn. Summaries can
contain mistakes. Save lasting guidance in Preferences or Memory.

Context and cache hits

Context opens on the latest request with usage data in this chat.
Choose Input, Total or Cache and click a timeline bar to inspect an
earlier request. Click an input block or row for details. A project
turn can have several requests. A client may combine internal calls
in one report.

Cache hit is the share of all input tokens read from the prompt cache.
Claude input includes new tokens, cache reads and cache writes. Total
is input plus output. Thinking is already included in output. The top
bar compares input with the recorded model window when available.
A dash means the value is unavailable. A zero is a reported count.
Older replies without usage data stay unmeasured.

Expand the next request preview to review messages, your draft, tools,
notes, instructions and file paths. Raw shows the prompt Relay assembles
before the client adds its own instructions. Refresh after changing
files outside Relay. The preview has no token estimates.

Terminal commands and tests

Attach a project and ask the selected model to run tests or a command.
By default, each command asks first. Click the attached project name and
enable auto-approval, or select Run & auto-approve project in a
command prompt. The setting persists across chats and
restarts for that project. Click Turn off below the composer to restore prompts.
Stop interrupts a running command. Enable only for trusted projects.

Review the command, working directory and any earlier edits. Run once
approves just that command. Decline skips it. Direct edits already made
remain in place. Check scripts before running them. Commands run with
your Windows permissions and can change or delete files outside the
project, access the network and read secrets. File filters do not apply
to commands. Avoid commands that print credentials or personal data.

Each command starts a fresh, noninteractive Windows PowerShell session
in the project folder. Use Stop to interrupt it. Commands time out after
10 minutes. Relay sends exit status and up to the last 12,000 bytes of
each output stream to the selected model for diagnosis and follow-up.
The chat records commands and outcomes. Project notes include outcomes
and model summaries. Review changes after a stopped or failed command.

Chat history

Relay saves messages, replies, usage reports and drafts locally under
%LOCALAPPDATA%\Relay\Conversations. Windows Data Protection protects
each chat for your current Windows user. No cloud sync is included.
The app restores the most recently active saved chat at startup.

Right-click a sidebar chat to rename, pin, unpin or delete it. Pinned
chats appear first. Deleting a chat requires confirmation.
Click a chat to return to it. Ctrl + F searches names, messages and
drafts. Ctrl + N starts a new chat. Ctrl + B toggles the sidebar.
Each Usage bar shows when that limit resets. Click Usage to make more
room for history. Use the three dots in the
top bar to rename, pin or delete the current chat.

Clearing a local chat does not delete a client's own history. Previous
versions kept Shared conversations in memory, so closed sessions from
those versions cannot be recovered. The old browser profiles are unused.

Shared conversation

New chats start with the last model and effort you explicitly selected.
Opening an older chat leaves that default unchanged.
Relay remembers the provider, model and thinking effort separately for
each chat, even before you send a message. If the saved choice becomes
unavailable, refresh the model list or choose a replacement.

Click the model below the message box to adjust reasoning effort.
On ChatGPT models the lightning bolt toggles Fast for the current chat.
Fast requests priority service and may increase usage. It starts off in
new chats. Replies sent with Fast show what the server delivered: Fast,
Fast not delivered, or Fast unverified when it could not be confirmed.
Context lists the requested and delivered tier for each request.
Only GPT-6.3 Astra offers the Persistent infinity button.
The reset arrow restores the default.
Click the model name inside the picker to browse all clients. Default
selects the first model listed by the active client at its default effort.
Press Escape to go back one step or click outside to close the picker.
Send with Enter; Shift + Enter adds a new line. Only that model receives the
current thread, including replies from earlier models. Switching models
does not send anything. Wait for a reply before closing Relay.

Shared uses subscription sign-ins for Codex, Claude Code and Antigravity.
If a client is signed out, click Sign in next to it under Usage or in the
model picker. Its own sign-in opens in a console window; refresh when it
finishes. Install opens the client's setup guide. The clients run in
temporary folders.
Their own tools and history policies still apply.

Usage bars show remaining client quota. Hover for reset times. Refresh
checks Codex and Antigravity. Claude updates its bars when a reply includes
usage. Each selected client consumes its own quota.
