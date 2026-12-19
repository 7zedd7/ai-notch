PREFIX  ?= $(HOME)/.local
BIN     := $(PREFIX)/bin/ai-notch
UNITDIR ?= $(HOME)/.config/systemd/user
APPDIR  ?= $(HOME)/.local/share/applications
ICONDIR ?= $(HOME)/.local/share/icons/hicolor/scalable/apps
# `app-<id>` (id without dashes) is what makes KDE System Monitor list it under Applications.
UNIT    := app-ainotch.service

.PHONY: build install enable uninstall test

build:
	cargo build --release

test:
	cargo test

# Copies the binary and unit; restarts the daemon if it is already running so the new build takes over.
install: build
	install -Dm755 target/release/ai-notch $(BIN)
	install -Dm644 contrib/$(UNIT) $(UNITDIR)/$(UNIT)
	install -Dm644 contrib/ainotch.desktop $(APPDIR)/ainotch.desktop
	install -Dm644 contrib/ainotch.svg $(ICONDIR)/ainotch.svg
	systemctl --user daemon-reload
	@# migrate from the old unit name, keeping it enabled if it was
	@if [ -f $(UNITDIR)/ai-notch.service ]; then \
		systemctl --user disable --now ai-notch.service; rm -f $(UNITDIR)/ai-notch.service; \
		systemctl --user daemon-reload; systemctl --user enable --now $(UNIT); fi
	systemctl --user try-restart $(UNIT)
	@echo "Installed $(BIN). Next: make enable && $(BIN) install-hooks"

enable:
	systemctl --user enable --now $(UNIT)

uninstall:
	-systemctl --user disable --now $(UNIT)
	rm -f $(BIN) $(UNITDIR)/$(UNIT) $(APPDIR)/ainotch.desktop $(ICONDIR)/ainotch.svg
	systemctl --user daemon-reload
	@echo "Hooks in ~/.claude/settings.json were left in place: restore a settings.json.ai-notch-bak.* backup to remove them."
