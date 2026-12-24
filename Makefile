PREFIX  ?= $(HOME)/.local
BIN     := $(PREFIX)/bin/ai-notch
UNITDIR ?= $(HOME)/.config/systemd/user
APPDIR  ?= $(HOME)/.local/share/applications
ICONDIR ?= $(HOME)/.local/share/icons/hicolor/scalable/apps
# `app-<id>` (id without dashes) is what makes KDE System Monitor list it under Applications.
UNIT    := app-ainotch.service

.PHONY: build install enable uninstall test dist dist-windows glass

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
	@echo "Installed $(BIN). Open AI Notch from your app menu (or run $(BIN)) to connect the agents and start it."

VERSION := $(shell sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml)
DIST    := ai-notch-$(VERSION)-x86_64-linux

# Prebuilt release tarball (binary + unit + desktop entry + installer) and its checksum.
# The folders of whoever builds it are not in the released programs.
dist: export RUSTFLAGS += --remap-path-prefix=$(HOME)=~
dist: build
	rm -rf target/dist/$(DIST)* && mkdir -p target/dist/$(DIST)
	tools/third_party.py x86_64-unknown-linux-gnu > target/dist/$(DIST)/THIRD-PARTY-LICENSES.txt
	cp target/release/ai-notch contrib/install.sh contrib/$(UNIT) contrib/ainotch.desktop contrib/ainotch.svg \
		README.md LICENSE target/dist/$(DIST)/
	tar -C target/dist -czf target/dist/$(DIST).tar.gz $(DIST)
	cd target/dist && sha256sum $(DIST).tar.gz > $(DIST).tar.gz.sha256
	@echo "Built target/dist/$(DIST).tar.gz"

# The program for Windows, built here on Linux (windows/build.sh tells what that needs).
TOOLS ?= $(HOME)/.local/share/ai-notch-windows-tools
dist-windows:
	TOOLS=$(TOOLS) windows/build.sh
	mkdir -p target/dist
	cp target/x86_64-pc-windows-gnullvm/release/ai-notch.exe target/dist/
	tools/third_party.py x86_64-pc-windows-gnullvm $(TOOLS) > target/dist/THIRD-PARTY-LICENSES-windows.txt
	cd target/dist && sha256sum ai-notch.exe > ai-notch.exe.sha256

# The KWin effect behind the "Glass" theme. It fits only the KWin it was built on: build it again after an update of KWin.
glass:
	cmake -S kwin-glass -B target/kwin-glass
	cmake --build target/kwin-glass
	@echo "Built. Install it with: sudo cmake --install target/kwin-glass"

enable:
	systemctl --user enable --now $(UNIT)

uninstall:
	-systemctl --user disable --now $(UNIT)
	rm -f $(BIN) $(UNITDIR)/$(UNIT) $(APPDIR)/ainotch.desktop $(ICONDIR)/ainotch.svg
	systemctl --user daemon-reload
	@echo "The agents' hooks were left in place; README.md (Uninstall) tells how to remove them."
