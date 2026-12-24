# ai-notch (Arch Linux / KDE Plasma 6 Wayland)

## Target Environment
- OS: Arch Linux
- Compositor: KWin (KDE Plasma 6 Wayland) with `zwlr_layer_shell_v1`
- Stack: Rust + `gtk4` + `gtk4-layer-shell` + `serde` / `serde_json`
- Single binary with subcommands:
  - `ai-notch daemon` (GTK4 overlay UI + Unix socket listener)
  - `ai-notch emit ...` (fast, fail-open CLI event sender)
  - `ai-notch install-hooks` (safe backup + hook installer)

## Hard Constraints
1. **Low resources & zero polling:** Never poll `ps`, `/proc`, or terminal output in a loop. The daemon must stay event-driven on `/run/user/$UID/ai-notch.sock` and stop all GTK tick callbacks / animation timers when all sessions are `idle` (target: <25 MB RSS, ~0% idle CPU).
2. **KDE Wayland window rules:**
   - Use `Layer::Top` (above normal/maximized windows, automatically hidden under fullscreen games/videos in KWin); `Layer::Overlay` only when the user turns on "Show Over Full-Screen Apps".
   - Anchor to exactly ONE edge, the user's `position` (default `Edge::Top`), so KWin centers the pill on that edge. Only a pill that was dragged off the middle (`offset`) is also anchored to the nearer end of that edge, with a margin. Bent around a corner, it is anchored to both edges there, and its input region is the L (also how the glass effect knows the outline). Never anchor it to two opposite edges: that stretches the window, and clicks outside the pill must pass straight through.
   - Namespace `dock`: KWin hides any other window when it shows the desktop (Win+D).
   - `exclusive_zone(0)` so normal windows are not pushed down.
   - `KeyboardMode::None` by default so the notch NEVER steals focus while typing.
   - Transparent GTK4 window (`background: transparent`) with a crisp, minimal dark pill (no heavy drop shadows or cluttered gradients); frosted or liquid glass only when the user picks that theme. Liquid glass (`kwin-glass/`, a KWin effect the notch loads and unloads over D-Bus) bends what is behind the notch; without it that theme must fall back to frosted. Drawer and menu match the theme.
3. **Fail-open hooks:** `ai-notch emit` must enforce a strict 50ms socket connect/write timeout and always exit `0` if the daemon is not running so Claude Code / Codex never hang.
4. **No `libwayland-client` link-order traps:** Rely on `gtk4` and `gtk4-layer-shell` crates without pulling direct `libwayland-client` ahead of `gtk4-layer-shell`. Verify `gtk4_layer_shell::is_supported()` at startup and print a clear diagnostic if false.

## Windows
The same program for Windows 11, without GTK: a plain Win32 window (`src/window.rs`, `src/menu.rs`, `src/sheet.rs`) with the shared drawing code, its own glass (`src/lens.rs`) and an installer and uninstaller (`src/setup.rs`). Built on Linux with `make dist-windows`. Constraints 1 and 3 hold there too.

## Shared Event JSON Schema (newline-delimited JSON over Unix socket)
```json
{
  "agent": "claude | codex | antigravity | custom",
  "session_id": "string",
  "state": "idle | thinking | tool_running | needs_approval | done | error",
  "tool_name": "optional string (e.g. Bash, Edit)",
  "cwd": "optional project path",
  "pid": 12345,
  "timestamp": 1734600000
}
