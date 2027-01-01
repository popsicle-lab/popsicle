# DevOps entry points (ADR-014). `check` is what CI runs; regression, intent and accept run locally.

.PHONY: check fmt fmt-fix clippy test build build-ui ui-dev install-intent regression intent accept accept-mutants install install-hooks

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

# Install the intent-lang release pinned in packaging/intent-lang-pin.toml to ~/.local/bin.
install-intent:
	bash scripts/install.sh --intent-only

# What `check` does not cover: the built binary, a new project, install, web pages, our requirements (ADR-054).
regression:
	tests/regression/run-all.sh

# Intent validation over product specs (requires intent >= 0.3 on PATH or INTENT_BIN).
intent:
	cargo build -p cli-ux
	./target/debug/popsicle tool run intent-validate path=products

# Executable acceptance of our own requirements (PDR-022): bindings in crates/accept/.
accept:
	scripts/accept.sh target/accept

# Plants mistakes one at a time; the acceptance has to notice each.
accept-mutants:
	scripts/accept-mutants.py

install:
	scripts/install.sh --from-source

install-hooks:
	@mkdir -p .git/hooks
	@cp hooks/pre-commit .git/hooks/pre-commit
	@chmod +x .git/hooks/pre-commit
	@echo "Git hooks installed."
