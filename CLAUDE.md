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
   - Use `Layer::Top` (above normal/maximized windows, automatically hidden under fullscreen games/videos in KWin).
   - Anchor ONLY to `Edge::Top` (do not anchor Left/Right) so KWin centers the pill horizontally and clicks outside the pill pass straight through.
   - `exclusive_zone(0)` so normal windows are not pushed down.
   - `KeyboardMode::None` by default so the notch NEVER steals focus while typing.
   - Transparent GTK4 window (`background: transparent`) with a crisp, minimal dark pill (no heavy drop shadows or cluttered gradients).
3. **Fail-open hooks:** `ai-notch emit` must enforce a strict 50ms socket connect/write timeout and always exit `0` if the daemon is not running so Claude Code / Codex never hang.
4. **No `libwayland-client` link-order traps:** Rely on `gtk4` and `gtk4-layer-shell` crates without pulling direct `libwayland-client` ahead of `gtk4-layer-shell`. Verify `gtk4_layer_shell::is_supported()` at startup and print a clear diagnostic if false.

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
