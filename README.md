# ai-notch

A small "dynamic island" for **KDE Plasma 6 on Wayland** that shows what your AI coding agents are doing — **Claude Code, ChatGPT / Codex, Grok Build (Cursor) and Antigravity** — at the top centre of the screen.

<p align="center"><img src="assets/showcase-notch.gif" alt="The notch: four agents working, two asking for approval, then results arriving as green and red dots" width="560"></p>

- **Compact pill:** one animated icon per agent that is open. It moves while its agent works, calls for you when it needs your approval, and holds still when idle.
- **Status dots that wait for you:** green = finished, red = error. They stay until you've seen them (open and close the drawer, or send that agent a new prompt), so nothing is missed while you were on another tab.
- **Click for details:** the drawer shows each session's project folder, current tool (`Bash`, `Edit`, `exec_command`, …) and elapsed time.
- **Never in the way:** above normal windows but hidden under fullscreen video and games, doesn't reserve screen space, never takes keyboard focus, and clicks next to the pill go straight through.
- **Cheap:** event-driven, no polling. 0% CPU and ~30 MB of memory when idle; animations only run while something is happening (about 2–3% of one core with four agents busy at once).

<p align="center"><img src="assets/showcase-icons.gif" alt="Every agent icon working, asking for approval, done, failed and idle" width="650"></p>

| Icon | Agent | Working | Needs approval | Idle |
|---|---|---|---|---|
| **Clawd**, a little terracotta robot | Claude Code | scuttles and hops while its `...` types, a glow beating behind it | claws up with `!`, hops, pulsing amber ring | asleep with `zZ`, dimmed |
| your **ChatGPT pet**, or a blue terminal-faced bot | ChatGPT / Codex | walks and swings its arms, `>_` typing on its face | waves, with `!` | eyes closed |
| hexagon cube | Grok Build (Cursor) | rocks, with a light sweeping its facet | hops with `!` | dimmed |
| rainbow arch | Antigravity | the rainbow streams across the arch | hops with `!` | dimmed |

When Claude finishes, it hops once with a green ring; on an error it shakes and turns red. Then it holds still until you've seen it.

**Pets:** any sprite sheet in the ChatGPT pets layout (8 columns of 192×208 cells; rows 0 idle, 6 waiting, 7 running) works as an icon. Pets you download in the ChatGPT app (`~/.codex/pets`) are used for ChatGPT automatically. To give any agent a pet, drop the sheet in `~/.config/ai-notch/pets/<agent>.png` (`claude`, `codex`, `cursor`, `antigravity`, `custom`) and restart the daemon. WebP sheets need `webp-pixbuf-loader`.

## Requirements

- Linux with a Wayland compositor that supports `wlr-layer-shell` — developed on **Arch Linux + KDE Plasma 6 (KWin)**.
- GTK 4 and [gtk4-layer-shell](https://github.com/wmww/gtk4-layer-shell):
  ```bash
  sudo pacman -S gtk4 gtk4-layer-shell
  ```
- To build from source: Rust (stable), `make` and `git`:
  ```bash
  sudo pacman -S rust make git
  ```

## Install

### Arch Linux package (recommended on Arch)

Installs ai-notch system-wide like any other app: launcher entry, icon and systemd user unit, and `pacman -R ai-notch` removes it cleanly.

```bash
sudo pacman -U https://github.com/7zedd7/ai-notch/releases/download/v0.1.1/ai-notch-0.1.1-1-x86_64.pkg.tar.zst
```

Or build the package yourself from source:

```bash
git clone https://github.com/7zedd7/ai-notch.git
cd ai-notch/packaging/arch
makepkg -si                     # builds from the release source, runs the tests, installs with pacman
```

Then, once, as your own user:

```bash
systemctl --user enable --now app-ainotch.service   # start the notch now and at every login
ai-notch install-hooks                              # connect Claude Code, Grok Build / Cursor and Antigravity
```

If you installed an earlier copy into `~/.local`, remove it first (`rm ~/.local/bin/ai-notch ~/.config/systemd/user/app-ainotch.service`) so it doesn't shadow the package.

### Prebuilt binary (x86_64)

Needs `gtk4` and `gtk4-layer-shell` (above) and glibc 2.39 or newer (Arch, Fedora 40+, Ubuntu 24.04+).

```bash
curl -LO https://github.com/7zedd7/ai-notch/releases/latest/download/ai-notch-0.1.1-x86_64-linux.tar.gz
tar -xzf ai-notch-0.1.1-x86_64-linux.tar.gz
./ai-notch-0.1.1-x86_64-linux/install.sh   # installs to ~/.local, starts the notch, connects the agents
```

### From source

```bash
git clone https://github.com/7zedd7/ai-notch.git
cd ai-notch
make install                    # builds, installs to ~/.local/bin, adds the systemd user unit + desktop entry
make enable                     # start the notch now and at every login
~/.local/bin/ai-notch install-hooks   # connect Claude Code, Grok Build / Cursor and Antigravity
```

Then restart any running Claude Code / Grok Build / Antigravity sessions so they load the hooks. The notch appears at the top centre of the screen.

To update later: `git pull && make install` (the running notch restarts on the new build).

`install-hooks` connects the agents. It always backs a file up (`*.ai-notch-bak.<time>`) before changing it, keeps your existing hooks, and refuses to touch a file that isn't valid JSON:

| Agent | How it is detected |
|---|---|
| Claude Code | hooks merged into `~/.claude/settings.json` |
| Grok Build / Cursor | native hooks in `~/.cursor/hooks.json` (only if `~/.cursor` exists); Grok Build on Linux is a Cursor build and reads the same file |
| Antigravity | hooks in `~/.gemini/config/hooks.json` (only if Antigravity is installed) |
| ChatGPT desktop / Codex CLI | no setup needed: the daemon watches Codex's own session logs (`~/.codex/sessions`) |

Which desktop apps are *open* comes from the lock file each one keeps while running, so an app shows up as soon as you start it — still without polling.

Hooks are fail-open: if the daemon isn't running, `ai-notch hook` / `emit` give up after 50 ms and exit 0, so your agent never waits on the notch.

## Using it

- **Glance at the pill.** Each open agent app has an icon. A moving icon means that agent is working; a dimmed, still one means it is idle.
- **It needs you:** the icon hops with an orange `!` when the agent is waiting for your approval.
- **Finished while you were away:** a green dot means a turn finished, a red dot means it failed. Dots stay until you've seen them.
- **Click the pill** to open the drawer: one row per active session with its project folder, what it is doing and how long it has been at it. Click again to close it; closing clears the green dots.
- Nothing to do when you're not using an agent: idle, the notch uses no CPU.

## Configuration

`~/.config/ai-notch/config.toml` (created on first run):

```toml
top_margin = 0          # pixels between the screen edge and the notch
hide_when_idle = false  # hide completely when no agent is active
layer = "top"           # "top": hidden under fullscreen apps; "overlay": above everything
```

## Other commands

```bash
ai-notch run --agent custom -- cargo build    # show any long command in the notch
ai-notch emit --agent claude --session demo --state thinking   # send a raw event
```

Events are newline-delimited JSON on `/run/user/$UID/ai-notch.sock`:

```json
{"agent":"claude","session_id":"abc","state":"tool_running","tool_name":"Bash","cwd":"/path","pid":123}
```

`state` is one of `idle`, `thinking`, `tool_running`, `needs_approval`, `done`, `error`.

## Uninstall

```bash
sudo pacman -R ai-notch         # Arch package
make uninstall                  # from-source / prebuilt install in ~/.local
```

Hooks are left in place; restore the `*.ai-notch-bak.*` backup next to each settings file to remove them.

## Acknowledgments

- **[CodeIsland](https://github.com/wxtsky/CodeIsland)** by [@wxtsky](https://github.com/wxtsky) (MIT) — the macOS app this project is modelled on. Its source showed us how to classify tool calls into operations (command / edit / read / search / web / delegate) with per-operation animations, how Cursor's and Antigravity's hook systems are shaped, and the idea of a mascot per agent. ai-notch's code is our own; no CodeIsland artwork is included.
- **[claude-island](https://github.com/farouqaldori/claude-island)** by [@farouqaldori](https://github.com/farouqaldori) — the original idea of putting AI agent status in a notch, credited by CodeIsland.
- **[gtk4-rs](https://github.com/gtk-rs/gtk4-rs)** and **[gtk4-layer-shell](https://github.com/wmww/gtk4-layer-shell)** (and its [Rust bindings](https://github.com/pentamassiv/gtk4-layer-shell-gir)), which make a layer-shell overlay possible.
- **[clap](https://github.com/clap-rs/clap)**, **[serde](https://github.com/serde-rs/serde)** / **[serde_json](https://github.com/serde-rs/json)**, **[toml](https://github.com/toml-rs/toml)** and **[libc](https://github.com/rust-lang/libc)** — the Rust crates everything else stands on.
- The hook documentation of [Claude Code](https://docs.anthropic.com/en/docs/claude-code/hooks), [Cursor](https://cursor.com/docs/agent/hooks) and [Codex](https://github.com/openai/codex), whose session-log format made hook-free ChatGPT detection possible.

Thank you to all of these authors.

## Trademarks

Claude, Claude Code, ChatGPT, Codex, Grok, Cursor and Antigravity are trademarks of their respective owners. ai-notch is an independent project, not affiliated with or endorsed by any of them; the names and marks are used only to show which tool each icon stands for.

## License

[MIT](LICENSE)
