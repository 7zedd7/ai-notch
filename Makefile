PREFIX  ?= $(HOME)/.local
BIN     := $(PREFIX)/bin/ai-notch
UNITDIR ?= $(HOME)/.config/systemd/user

.PHONY: build install enable uninstall test

build:
	cargo build --release

test:
	cargo test

# Copies the binary and unit; restarts the daemon if it is already running so the new build takes over.
install: build
	install -Dm755 target/release/ai-notch $(BIN)
	install -Dm644 contrib/ai-notch.service $(UNITDIR)/ai-notch.service
	systemctl --user daemon-reload
	systemctl --user try-restart ai-notch.service
	@echo "Installed $(BIN). Next: make enable && $(BIN) install-hooks"

enable:
	systemctl --user enable --now ai-notch.service

uninstall:
	-systemctl --user disable --now ai-notch.service
	rm -f $(BIN) $(UNITDIR)/ai-notch.service
	systemctl --user daemon-reload
	@echo "Hooks in ~/.claude/settings.json were left in place: restore a settings.json.ai-notch-bak.* backup to remove them."
