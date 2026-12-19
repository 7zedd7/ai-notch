PREFIX  ?= $(HOME)/.local
BIN     := $(PREFIX)/bin/ai-notch
UNITDIR ?= $(HOME)/.config/systemd/user
APPDIR  ?= $(HOME)/.local/share/applications
ICONDIR ?= $(HOME)/.local/share/icons/hicolor/scalable/apps
# `app-<id>` (id without dashes) is what makes KDE System Monitor list it under Applications.
UNIT    := app-ainotch.service

.PHONY: build install enable uninstall test dist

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
	systemctl --user try-restart $(UNIT)
	@echo "Installed $(BIN). Next: make enable && $(BIN) install-hooks"

VERSION := $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)
DIST    := ai-notch-$(VERSION)-x86_64-linux

# Prebuilt release tarball (binary + unit + desktop entry + installer) and its checksum.
dist: build
	rm -rf target/dist && mkdir -p target/dist/$(DIST)
	cp target/release/ai-notch contrib/install.sh contrib/$(UNIT) contrib/ainotch.desktop contrib/ainotch.svg \
		README.md LICENSE target/dist/$(DIST)/
	cp assets/pets/LICENSE-claude-sheet target/dist/$(DIST)/
	tar -C target/dist -czf target/dist/$(DIST).tar.gz $(DIST)
	cd target/dist && sha256sum $(DIST).tar.gz > $(DIST).tar.gz.sha256
	@echo "Built target/dist/$(DIST).tar.gz"

enable:
	systemctl --user enable --now $(UNIT)

uninstall:
	-systemctl --user disable --now $(UNIT)
	rm -f $(BIN) $(UNITDIR)/$(UNIT) $(APPDIR)/ainotch.desktop $(ICONDIR)/ainotch.svg
	systemctl --user daemon-reload
	@echo "Hooks in ~/.claude/settings.json were left in place: restore a settings.json.ai-notch-bak.* backup to remove them."
