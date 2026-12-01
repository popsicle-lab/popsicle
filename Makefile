# DevOps entry points (migrated from legacy/popsicle Makefile, ADR-014).
# Differences from legacy: no UI bundle (build-ui dropped), golden/intent
# targets added for the IDD verification chain.

.PHONY: check fmt fmt-fix clippy test build build-ui ui-dev build-dmg install-intent golden intent install install-hooks

check: fmt clippy test

fmt:
	cargo fmt --all -- --check

fmt-fix:
	cargo fmt --all

clippy:
	RUSTFLAGS="-Dwarnings" cargo clippy --all-targets

test:
	RUSTFLAGS="-Dwarnings" cargo test --all-targets

build:
	cd ui && npm ci && npm run build
	cargo build --release -p cli-ux

build-ui:
	cd ui && npm ci && npm run build
	cargo build -p cli-ux

ui-dev:
	@echo "run \`popsicle serve --port 4100\` in another terminal"
	cd ui && POPSICLE_API_URL=http://127.0.0.1:4100 npm run dev

build-dmg:
	bash packaging/macos/build-dmg.sh

# Install pinned intent-lang to ~/.local/bin/intent (macOS; see packaging/intent-lang-pin.toml).
install-intent:
	bash packaging/macos/install-intent.sh

# Full golden-baseline chain (self-host regression; ADR-031).
golden:
	bash docs/baseline/2026-06-11/cli-ux-sqlite-phase2/run-all.sh

# Intent validation over product specs (requires intent >= 0.3 on PATH or INTENT_BIN).
intent:
	cargo build -p cli-ux
	./target/debug/popsicle tool run intent-validate path=products

install:
	scripts/install.sh

install-hooks:
	@mkdir -p .git/hooks
	@cp hooks/pre-commit .git/hooks/pre-commit
	@chmod +x .git/hooks/pre-commit
	@echo "Git hooks installed."
