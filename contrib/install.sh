#!/bin/sh
# Installs a prebuilt ai-notch release for the current user (no root needed).
# Run from the unpacked release folder:  ./install.sh
set -eu
cd "$(dirname "$0")"
install -Dm755 ai-notch "$HOME/.local/bin/ai-notch"
install -Dm644 app-ainotch.service "$HOME/.config/systemd/user/app-ainotch.service"
install -Dm644 ainotch.desktop "$HOME/.local/share/applications/ainotch.desktop"
install -Dm644 ainotch.svg "$HOME/.local/share/icons/hicolor/scalable/apps/ainotch.svg"
systemctl --user daemon-reload
systemctl --user enable app-ainotch.service
systemctl --user restart app-ainotch.service
"$HOME/.local/bin/ai-notch" install-hooks
echo
echo "Done. Restart running Claude Code / Grok Build / Antigravity sessions to load the hooks."
