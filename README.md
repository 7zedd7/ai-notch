# ai-notch

A small "dynamic island" for **Windows 11** and **Linux (KDE Plasma 6 on Wayland)** that shows what your AI coding agents are doing — **Claude Code, ChatGPT / Codex, Grok Build (Cursor) and Antigravity** — on the edge of your screen: top, bottom, left or right.

<p align="center"><img src="assets/showcase-notch.gif" alt="The notch: four agents working, two asking for approval, then results arriving as green and red dots" width="560"></p>

**[Download for Windows](https://github.com/7zedd7/ai-notch/releases/latest/download/ai-notch.exe)** · [Arch Linux](#arch-linux) · [other Linux](#other-distros-x86_64) · [all files](https://github.com/7zedd7/ai-notch/releases/latest)

### Tutorial (1½ minutes)

<p align="center"><a href="https://cdn.jsdelivr.net/gh/7zedd7/ai-notch@v0.1.3/assets/tutorial.mp4"><img src="assets/tutorial.webp" alt="Video tutorial: what the icons mean, the drawer, dragging, the menu and themes, and how to install" width="800"></a></p>

<p align="center"><a href="https://cdn.jsdelivr.net/gh/7zedd7/ai-notch@v0.1.3/assets/tutorial.mp4">Open it as a video</a>, to pause it or go back.</p>

- **Compact pill:** one animated icon per agent that is open. It moves while its agent works, calls for you when it needs your approval, and holds still when idle.
- **Status dots that wait for you:** green = finished, red = error. They stay until you've seen them (open and close the drawer, or send that agent a new prompt), so nothing is missed while you were on another tab.
- **Click for details:** the drawer shows each session's project folder, current tool (`Bash`, `Edit`, `exec_command`, …) and elapsed time. Click an agent there and its window comes to the front.
- **Apps and command lines:** it sees the desktop apps as well as `claude`, `codex`, `grok` and `agy` in a terminal.
- **Yours to arrange:** drag it anywhere around the screen – in a corner it bends – or right-click it for a frosted or liquid glass look, larger icons, a sound when an agent needs you, and more.
- **Never in the way:** above normal windows but hidden under full-screen films and games (unless you want it there too), doesn't reserve screen space, never takes keyboard focus, and clicks next to the pill go straight through.
- **Cheap:** it waits for events instead of looking around all the time. 0% CPU while all agents are idle; animations only run while something is happening. (On Windows, the two glass themes look at what is behind them twice a second, about 0.25% of one core.)

<p align="center"><img src="assets/showcase-icons.gif" alt="Every agent icon working, asking for approval, done, failed and idle" width="650"></p>

| Icon | Agent | Working | Needs approval | Idle |
|---|---|---|---|---|
| **Clawd**, a little terracotta robot | Claude Code | hammers away with both claws, turning along the line it types, `...` over its head | waves both claws, wide-eyed | sits down, eyes shut |
| your **ChatGPT pet**, or a cloud-headed blue bot | ChatGPT / Codex | runs back and forth, `>_` typing on its face | wide amber eyes and a wave | eyes shut |
| hexagon cube | Grok Build (Cursor) | twists open in 3D: the top half pops up, spins and snaps shut | hops, amber light inside | closed |
| rainbow arch | Antigravity | swims like a jellyfish while its colours stream | hops and stretches | sags a little |

All four react the same way: an amber `!` bubble when they need you, a jump with confetti when they finish, and when they fail they fall over, fall apart or deflate in a puff of smoke. Then they hold still until you've seen it. Idle ones are dimmed, with a `zZ`.

**Pets:** any sprite sheet in the ChatGPT pets layout (8 columns of 192×208 cells; rows 0 idle, 6 waiting, 7 running) works as an icon. Pets you download in the ChatGPT app (`~/.codex/pets`) are used for ChatGPT automatically. To give any agent a pet, drop the sheet in `~/.config/ai-notch/pets/<agent>.png` (`claude`, `codex`, `cursor`, `antigravity`, `custom`), on Windows in `%APPDATA%\ai-notch\pets`, and restart the notch. On Linux, WebP sheets need `webp-pixbuf-loader`.

## Install

Install it and open **AI Notch**, like any other app. It connects the agents you have, appears at the top of the screen, and from then on starts by itself at every login; right-click it to [change either](#moving-it-and-other-options). Restart the agent sessions that were already running so they pick up the connection. If Codex asks whether to trust the notch's hook, say yes.

### Windows 11

1. Download **[ai-notch.exe](https://github.com/7zedd7/ai-notch/releases/latest/download/ai-notch.exe)**.
2. Double-click it and choose **Install**. It needs no administrator rights and nothing else to be installed.

The program isn't signed, so Windows may warn that it doesn't know it. To check that you have the real file, compare `Get-FileHash ai-notch.exe` in PowerShell with [ai-notch.exe.sha256](https://github.com/7zedd7/ai-notch/releases/latest/download/ai-notch.exe.sha256).

To **update**, double-click the newer ai-notch.exe. To **remove** it: Settings → Apps → AI Notch → Uninstall. That also takes its hooks out of your agents' settings.

Agents that run inside WSL are connected too. Windows 10 is untested; the glass themes need its version 2004 or newer.

### Arch Linux

```bash
sudo pacman -U https://github.com/7zedd7/ai-notch/releases/download/v0.1.3/ai-notch-0.1.3-1-x86_64.pkg.tar.zst
```

That's it: open AI Notch from the app menu. `sudo pacman -R ai-notch` removes it. If you installed an earlier copy into `~/.local`, remove it first (`rm ~/.local/bin/ai-notch ~/.config/systemd/user/app-ainotch.service`) so it doesn't shadow the package.

To build the package yourself instead: `git clone https://github.com/7zedd7/ai-notch.git && cd ai-notch/packaging/arch && makepkg -si`.

### Other distros (x86_64)

Needs a Wayland desktop with `wlr-layer-shell` (made for KDE Plasma 6), GTK 4, [gtk4-layer-shell](https://github.com/wmww/gtk4-layer-shell) and glibc 2.39 or newer (Fedora 40+, Ubuntu 24.04+).

```bash
curl -LO https://github.com/7zedd7/ai-notch/releases/latest/download/ai-notch-0.1.3-x86_64-linux.tar.gz
tar -xzf ai-notch-0.1.3-x86_64-linux.tar.gz
./ai-notch-0.1.3-x86_64-linux/install.sh   # installs to ~/.local (no root) and opens it once
```

### From source

Needs Rust (stable), `make`, `git`, GTK 4 and gtk4-layer-shell. On Arch: `sudo pacman -S rust make git gtk4 gtk4-layer-shell`.

```bash
git clone https://github.com/7zedd7/ai-notch.git
cd ai-notch
make install                    # builds and installs to ~/.local, with the app-menu entry
```

Then open AI Notch from the app menu (or run `ai-notch`). To update later: `git pull && make install` (the running notch restarts on the new build).

The .exe is built on Linux too, with `make dist-windows`; `windows/build.sh` and `windows/cairo.sh` tell which tools that needs.

### Moving it, and other options

**Drag** the notch to any side of the screen. It slides along the edge nearest to the mouse and bends around the corners; let go in a corner, and it stays there as an L. It snaps to the middle of each edge, and stays where you leave it. The icons keep their order clockwise around the screen.

**Right-click** it for the rest:

- **Top / Bottom / Left / Right** moves it to the middle of that edge of the screen. Pick another edge if your panel is at the top. On the left and right the icons stack in a column.
- **Dark / Frosted Glass / Glass** is what the notch, its drawer and this menu are made of. Frosted is dark and blurs what is behind it; Glass is clear and bends it like a lens. *On Linux*, the blur needs GTK 4.24 and a Plasma that supports it (6.8 does), otherwise it is just see-through, and Glass needs a small add-on for KWin (below); without it, you get frosted. *On Windows*, both work as they are, but the notch is then missing in screenshots and shared screens.
- **Customize**, below the themes, changes how the theme looks; you see each change at once. **Corners** rounds the corners where the notch touches the edge of the screen, from square to a pill; Glass has its own setting for that. For Glass there is also how much it bends, blurs, shines and is tinted, and the color of the tint: one of six, or any other from the color picker that the rainbow dot opens.
- **Large Icons** makes the agent icons a third larger.
- **Sound When an Agent Needs You** plays a soft sound: your system's own, as loud as its notifications (on Linux it needs `canberra-gtk-play`, which Plasma brings along).
- **Hide While No Agent Is Open** takes it off the screen until you start one. To get to the menu meanwhile, open **AI Notch** from the app menu.
- **Show Over Full-Screen Apps** keeps it in sight while you watch a film or play a game. Off, it is hidden under them. (On, the graphics card has a little more to do: the desktop then puts the picture together itself.)
- **Start at Login** turns that on or off. Only the very first launch turns it on for you; on Windows the installer asks.
- **Quit** closes it until you open **AI Notch** from the app menu again (or until the next login, if Start at Login is on).

On Linux, right-clicking **AI Notch** in the app menu also offers **Quit** and **Quit and Don't Start at Login**.

### The add-on for the Glass theme (Linux)

It runs inside KWin and is not part of the packages yet, so build it yourself (needs `cmake` and `extra-cmake-modules`):

```sh
make glass
sudo cmake --install target/kwin-glass
```

Then pick **Glass** in the right-click menu. The notch loads the add-on for that theme only. If you had an older build of it running, log out and in once: until then KWin keeps using the old one. KWin refuses an add-on built for another version, so after an update of KWin you see frosted glass until you repeat the two commands. To remove it: `sudo rm /usr/lib/qt6/plugins/kwin/effects/plugins/ai_notch_glass*.so`.

### What "connecting the agents" changes

Opening the app (or `ai-notch install-hooks`) adds the hooks for the agents you have. It always backs a file up (`*.ai-notch-bak.<time>`) before changing it, keeps your existing hooks, leaves a file alone when it is already set up, and refuses to touch a file that isn't valid JSON:

| Agent | How it is detected |
|---|---|
| Claude Code | hooks merged into `~/.claude/settings.json` |
| ChatGPT / Codex | the notch watches Codex's own session logs (`~/.codex/sessions`); one hook in `~/.codex/hooks.json` tells it when Codex needs your approval. Codex asks you once whether to trust that hook. |
| Grok Build / Cursor | hooks in `~/.cursor/hooks.json`; Grok Build on Linux is a Cursor build and reads the same file. For the `grok` command line: `~/.grok/hooks/ai-notch.json` |
| Antigravity | hooks in `~/.gemini/config/hooks.json`. It has none for waiting on your approval, so it shows as running then. |

Which desktop apps are *open* comes from the lock file each one keeps while running, and on Windows also from their windows, so an app shows up as soon as you start it. On Windows, `~` is your user folder, and the same files are also set up inside WSL.

Hooks are fail-open: if the daemon isn't running, `ai-notch hook` / `emit` give up after 50 ms and exit 0, so your agent never waits on the notch.

## Using it

- **Glance at the pill.** Each open agent app has an icon. A moving icon means that agent is working; a dimmed, still one means it is idle.
- **It needs you:** the icon hops with an amber `!` bubble when the agent is waiting for your approval.
- **Finished while you were away:** a green dot means a turn finished, a red dot means it failed. Dots stay until you've seen them.
- **Click the pill** to open the drawer: one row per active session with its project folder, what it is doing and how long it has been at it. Click again to close it; closing clears the green dots.
- **Click a row** to bring that agent's window to the front, even when it is minimized or on another desktop. If the app has several windows, you get the one with the project folder in its title. On Linux this needs KDE Plasma 6. It can't switch to a tab inside the window, and an agent running in tmux has no window it could find.
- **Drag the pill** to any side of the screen, and **right-click** it for [everything else](#moving-it-and-other-options).
- Nothing to do when you're not using an agent: idle, the notch uses no CPU.

## Configuration

`~/.config/ai-notch/config.toml`, on Windows `%APPDATA%\ai-notch\config.toml` (created on first run). Dragging the notch and its right-click menu change all of it; after editing the file yourself, quit the notch and open it again.

```toml
position = "top"        # screen edge: "top", "bottom", "left" or "right"
offset = 0              # where along that edge: 0 its middle, 300 / -300 pixels from its left / right (top / bottom) end;
                        # close to an end it bends around the corner there
margin = 0              # pixels between that edge and the notch
corners = 0             # how round its corners at that edge are: 0 square, 24 like a pill
glass_corners = 0       # the same for "glass"
theme = "dark"          # "dark", "frosted" or "glass" (clear, bends what is behind it)
glass_bend = 50         # 0 to 100, as the next three; all of this is only for "glass"
glass_blur = 20
glass_shine = 50
glass_tint = 0
glass_color = "black"   # of the tint: "black", "blue", "purple", "pink", "orange", "green" or any other, like "#ff8800"
large_icons = false
sound = false           # when an agent needs you
hide_when_idle = false  # hide completely while no agent is open
layer = "top"           # "top": hidden under full-screen apps; "overlay": above everything
```

## Other commands

```bash
ai-notch                                      # same as opening it from the app menu
ai-notch run --agent custom -- cargo build    # show any long command in the notch
ai-notch emit --agent claude --session demo --state thinking   # send a raw event
```

Events are newline-delimited JSON, on Linux on `/run/user/$UID/ai-notch.sock`:

```json
{"agent":"claude","session_id":"abc","state":"tool_running","tool_name":"Bash","cwd":"/path","pid":123}
```

`state` is one of `idle`, `thinking`, `tool_running`, `needs_approval`, `done`, `error`.

## Uninstall

**Windows:** Settings → Apps → AI Notch → Uninstall. Its hooks go with it; your settings stay unless you tick the box.

**Linux:**

```bash
sudo pacman -R ai-notch         # Arch package
make uninstall                  # from-source / prebuilt install in ~/.local
```

Hooks are left in place; restore the `*.ai-notch-bak.*` backup next to each settings file to remove them, and delete `~/.grok/hooks/ai-notch.json`.

## Acknowledgments

ai-notch stands on the work of others, all of it under free licenses. Thank you!

**Ideas and first versions**

- **[CodeIsland](https://github.com/wxtsky/CodeIsland)** by [@wxtsky](https://github.com/wxtsky) (MIT): the macOS app this project is modelled on. Its source showed us how to sort tool calls into kinds, how Cursor's and Antigravity's hooks are shaped, and the idea of a mascot per agent. ai-notch's code is our own; no CodeIsland artwork is included.
- **[vibe-notch](https://github.com/farouqaldori/vibe-notch)**, formerly claude-island, by [@farouqaldori](https://github.com/farouqaldori) (Apache-2.0): the original idea of putting AI agent status in a notch, credited by CodeIsland.
- **[ClaudeAnimationBase](https://github.com/JohnHeibel/ClaudeAnimationBase)** by [@JohnHeibel](https://github.com/JohnHeibel) (MIT): its hand-painted Clawd was the Claude icon of version 0.1.0. Today's icon is another drawing.
- **[liquid-glass](https://github.com/archisvaze/liquid-glass)** by [@archisvaze](https://github.com/archisvaze) (MIT): its demo gave us the idea to let you adjust the Glass theme. The glass itself is our own code.

**Built in**

- **[gtk4-rs](https://github.com/gtk-rs/gtk4-rs)** and **[gtk-rs-core](https://github.com/gtk-rs/gtk-rs-core)** (MIT), **[gtk4-layer-shell](https://github.com/wmww/gtk4-layer-shell)** (MIT) and its [Rust bindings](https://github.com/pentamassiv/gtk4-layer-shell-gir) (MIT): the window on Linux.
- **[windows-rs](https://github.com/microsoft/windows-rs)** (MIT or Apache-2.0): the window on Windows.
- **[cairo](https://cairographics.org)** (LGPL 2.1 or MPL 1.1) with [pixman](https://www.pixman.org) (MIT): draws everything, on both.
- **[clap](https://github.com/clap-rs/clap)**, **[serde](https://github.com/serde-rs/serde)**, **[serde_json](https://github.com/serde-rs/json)**, **[toml](https://github.com/toml-rs/toml)** and **[libc](https://github.com/rust-lang/libc)** (all MIT or Apache-2.0).
- **[llvm-mingw](https://github.com/mstorsjo/llvm-mingw)** by [@mstorsjo](https://github.com/mstorsjo) (Apache-2.0 with LLVM exceptions and others) builds the .exe on Linux.

The full license texts are in `THIRD-PARTY-LICENSES` with every [release](https://github.com/7zedd7/ai-notch/releases/latest).

**Read to connect the agents:** the hook documentation of [Claude Code](https://docs.anthropic.com/en/docs/claude-code/hooks), [Cursor](https://cursor.com/docs/agent/hooks), [Grok](https://docs.x.ai/build/features/hooks) and [Antigravity](https://antigravity.google/docs/hooks), and the source of [Codex](https://github.com/openai/codex) (Apache-2.0), whose session-log format makes it possible to follow ChatGPT.

## Trademarks

Claude, Claude Code, ChatGPT, Codex, Grok, Cursor, Antigravity and Windows are trademarks of their respective owners. ai-notch is an independent project, not affiliated with or endorsed by any of them; the names and marks are used only to show which tool each icon stands for.

## License

[MIT](LICENSE)
