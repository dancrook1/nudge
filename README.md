# Nudge

A small, fast task list for macOS that your agents can write to. Agents add
tasks and reminders through a local MCP server, and Nudge sends a macOS
notification when each one is due.

Rust, [GPUI](https://gpui.rs) and SQLite. No accounts and no network.

The app is dark only and bundles Inter and Geist Mono, both under the SIL
Open Font License. The licences sit next to the fonts in `assets/fonts`.

## Build and run

```sh
./scripts/bundle.sh          # builds target/Nudge.app
open target/Nudge.app
```

Reminders only fire while Nudge is running. Closing the window keeps it
running. Press ⌘Q to quit. To start it at login, add it in System Settings,
under General > Login Items.

Reminders stay on screen until you dismiss them and play your alert sound.
macOS only applies that default the first time it sees the app. If Nudge was
installed before, set its alert style to Alerts in System Settings, under
Notifications > Nudge.

The project pins Rust 1.100.1 in `rust-toolchain.toml`. rustup installs it on
first build.

## Connect your agents

The MCP server is the `nudge-mcp` binary inside the bundle. It speaks stdio.

Claude Code:

```sh
claude mcp add --scope user nudge -- "$PWD/target/Nudge.app/Contents/MacOS/nudge-mcp"
```

Codex (`~/.codex/config.toml`):

```toml
[mcp_servers.nudge]
command = "/path/to/Nudge.app/Contents/MacOS/nudge-mcp"
```

Tools:

| Tool | Does |
| --- | --- |
| `add_task` | Adds a task. `remind_at` takes `in 30m`, `3pm`, `tomorrow 9am`, `fri 2pm`, or ISO 8601. `steps` adds a checklist. |
| `list_tasks` | Open tasks, soonest first. `done: true` for finished ones. |
| `update_task` | Changes the title, notes or reminder. `remind_at: "none"` clears it. `add_steps` appends steps. |
| `complete_task` | Marks a task done. |
| `complete_step` | Ticks off one step. |

Nudge records which agent added each task, using the client name the agent
sends when it connects, and shows it on the row.

## Keys

| Where | Key | Does |
| --- | --- | --- |
| Anywhere | ⌘1 ⌘2 | Tasks or Notes |
| Anywhere | ⌘, | Settings |
| Anywhere | ⌘N | Focus quick add |
| Quick add | ⏎ | Add. End the text with a time to set a reminder. |
| Quick add | ⌘⏎ | Add, then open the task to type its steps |
| Quick add | ↓ or esc | Go to the list |
| List | j k or ↑ ↓ | Move |
| List | x or space | Done or undone |
| List | s | Snooze: 1 to 4 for presets, t to type a time |
| List | ⏎ | Edit. A time at the end reschedules. |
| List | ⌘⌫ | Delete. ⌘Z within 10 seconds brings it back. |
| List | ? | Show every key in the footer, or just the main four |
| List | n or / | Quick add |
| List | ⌘⏎ | Open or close the task's notes and steps |
| Open task | j k, x, ⏎, ⌘⌫ | Move through, tick, edit and delete steps |
| Open task | a | Add steps. ⏎ adds each one, ⏎ on an empty line or esc stops. |
| Open task | esc | Close |
| Notes | n or / | New note. Type a title and press ⏎. |
| Notes | j k or ↑ ↓ | Move |
| Notes | ⏎ | Open |
| Notes | ⌘⌫ | Delete. ⌘Z within 10 seconds brings it back. |
| Open note | ⌘R | Make a task from the note and pick its reminder time |
| Open note | esc | Leave the text, then close the note |

## Shortcuts that work in any app

| Default | Does |
| --- | --- |
| ⌃⇧4 | Capture an area. Draw a box and it lands in a new note. |
| ⌃⇧3 | Capture the display under the pointer into a new note. |
| ⌃⇧R | Remind me about the selected text. Pick a time and it becomes a task. |

Change or turn them off in Settings (⌘,). They need two macOS permissions:

- Screen Recording, for the captures.
- Accessibility, so Nudge can copy your selection. Without it Nudge uses
  whatever is already on the clipboard.

`./scripts/bundle.sh` signs with the first Developer ID Application or Apple
Development certificate in your keychain, so the permissions survive
rebuilds. Set `NUDGE_SIGN_IDENTITY` to pick another. With no certificate it
signs ad hoc, and macOS forgets both permissions each time you rebuild.

## Data

`~/Library/Application Support/Nudge/nudge.db`. Set `NUDGE_DB` to use another
file, which is how the tests and experiments stay off your real list.

Screenshots live in a `shots` folder next to the database. A deleted note
keeps its files until the next launch, so ⌘Z can bring them back.

## Layout

- `crates/core` holds the task model, the SQLite store and the time grammar. The app and the MCP server share it.
- `crates/mcp` is the stdio MCP server.
- `crates/app` is the GPUI app. `input.rs` is a port of GPUI's text input example.
- `site` is the landing page, a Next.js app. Its hero runs a working copy of
  the window in the browser. `site/src/components/demo/when.ts` ports
  `crates/core/src/when.rs`, and its tests are the Rust ones, so change both
  together.

The app and the MCP server never talk directly. Both write the same SQLite
file. The app polls SQLite's `data_version` once a second to see agent writes.
It fires reminders with a single `UPDATE … RETURNING`, so a reminder can't fire
twice.

## Site

```sh
cd site
pnpm install
pnpm dev        # http://localhost:3000
pnpm test       # time grammar and the demo's model
pnpm preview    # the Cloudflare build, served locally by wrangler
pnpm deploy     # builds with OpenNext and deploys the nudge-site Worker
```

It deploys to Cloudflare Workers through OpenNext, like the other sites. With
Workers Builds, set the root directory to `site` and the build watch path to
`site/*`, so commits that only touch the Rust app don't redeploy it.
