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
systemctl --user try-restart app-ainotch.service  # an upgrade: the running notch picks up the new binary
"$HOME/.local/bin/ai-notch"  # same as opening it from the app menu: connect the agents and start
echo
echo "Done. AI Notch is running and in your app menu."
echo "Drag the notch to any side of the screen; right-click it for more options, and to quit."
echo "Restart running agent sessions to load the hooks. Codex asks you once whether to trust its hook."
