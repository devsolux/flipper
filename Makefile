# Flipper MCP. Version truth is [workspace.package].version in Cargo.toml.
APP_NAME ?= Flipper MCP
APP_ID   ?= com.devsolux.flipper
VERSION  ?= 1.0.1

# -----------------------------------------------------------------------------
# GitHub — CLI auth, local repo init, gh repo create, push (override as needed)
# -----------------------------------------------------------------------------

GITHUB_ORG  ?= devsolux
GITHUB_REPO ?= flipper
GITHUB_FULL ?= $(GITHUB_ORG)/$(GITHUB_REPO)
# Fallback if you add origin by hand instead of gh repo create:
GIT_REMOTE_SSH ?= git@github.com:$(GITHUB_FULL).git

.PHONY: git-check github-check github-auth git-init git-main github-initial-commit \
	github-repo-create github-remote-ssh github-verify github-pull github-push github-bootstrap

git-check:
	@command -v git >/dev/null 2>&1 || { echo "error: git is required"; exit 1; }

github-check: git-check
	@command -v gh >/dev/null 2>&1 || { echo "error: GitHub CLI (gh) is required — https://cli.github.com"; exit 1; }

# Interactive: authenticate gh with GitHub (run once per machine)
github-auth: github-check
	gh auth login

git-init:
	@if test -d .git; then \
		echo "Git repository already initialized (.git exists)."; \
	else \
		git init -b main; \
		echo "Initialized empty Git repository (branch: main)."; \
	fi

# Ensure current branch is named main (no-op if already main)
git-main:
	@git rev-parse --git-dir >/dev/null 2>&1 || { echo "error: not a git repository (run: make git-init)"; exit 1; }
	@BRANCH=$$(git symbolic-ref --short HEAD 2>/dev/null || true); \
	if [ -z "$$BRANCH" ]; then \
		git symbolic-ref HEAD refs/heads/main && echo "Default branch set to main (no commits yet)."; \
	elif [ "$$BRANCH" != "main" ]; then \
		git branch -M main && echo "Renamed branch to main."; \
	else \
		echo "Already on branch main."; \
	fi

# First commit only when there is no history yet
github-initial-commit:
	@git rev-parse --git-dir >/dev/null 2>&1 || { echo "error: not a git repository (run: make git-init)"; exit 1; }
	@if git rev-parse HEAD >/dev/null 2>&1; then \
		echo "Repository already has commits; skipping initial commit."; \
	else \
		git add -A && \
		if git diff --cached --quiet; then \
			echo "Nothing staged to commit; add files or adjust .gitignore, then commit manually."; \
			exit 1; \
		fi && \
		git commit -m "Initial commit" && \
		echo "Created initial commit."; \
	fi

# Create private repo on GitHub and set origin (skips if origin already exists)
github-repo-create: github-check
	@if git remote get-url origin >/dev/null 2>&1; then \
		echo "Remote origin already exists:"; \
		git remote -v; \
		echo "Skipping gh repo create. Run: make github-push"; \
	else \
		gh repo create $(GITHUB_FULL) --private --source=. --remote=origin --push; \
	fi

# Optional: add SSH remote by hand (only if origin is missing)
github-remote-ssh: github-check
	@if git remote get-url origin >/dev/null 2>&1; then \
		echo "Remote origin already set:"; git remote -v; exit 1; \
	fi
	git remote add origin "$(GIT_REMOTE_SSH)"
	@echo "Added origin $(GIT_REMOTE_SSH) — run: git push -u origin main"

github-verify:
	@echo "=== git remote -v ==="
	@git remote -v
	@echo ""
	@echo "=== git branch ==="
	@git branch -a

# Fetch origin/main and update the local main branch only when GitHub has a newer commit.
# - Same commit: no-op.
# - Local commits ahead of origin/main: no-op; use github-push when ready.
# - Remote commits ahead of local main: fast-forward only.
# - Diverged history or a dirty worktree during an update: stop without changing files.
github-pull: git-check
	@git rev-parse --git-dir >/dev/null 2>&1 || { echo "error: not a git repository"; exit 1; }
	@git remote get-url origin >/dev/null 2>&1 || { echo "error: no origin remote (run: make github-repo-create or github-remote-ssh)"; exit 1; }
	@BRANCH=$$(git symbolic-ref --quiet --short HEAD 2>/dev/null || true); \
	if [ "$$BRANCH" != "main" ]; then \
		echo "error: github-pull expects branch main (current: $${BRANCH:-detached})"; \
		exit 1; \
	fi
	@# Guard against a stale lock left by an interrupted git operation.
	@if test -f .git/index.lock; then \
		echo "warning: found .git/index.lock; removing stale lock"; \
		rm -f .git/index.lock; \
	fi
	@git fetch origin main
	@REMOTE=$$(git rev-parse --verify refs/remotes/origin/main 2>/dev/null || true); \
	LOCAL=$$(git rev-parse --verify HEAD 2>/dev/null || true); \
	if [ -z "$$REMOTE" ]; then \
		echo "No commit found on origin/main; nothing to pull."; \
	elif [ -z "$$LOCAL" ]; then \
		if [ -n "$$(git status --porcelain)" ]; then \
			echo "error: local repository has no commit and the worktree is not clean; refusing to overwrite files"; \
			exit 1; \
		fi; \
		git checkout -B main origin/main && \
		echo "Updated main to remote commit $$REMOTE."; \
	elif [ "$$LOCAL" = "$$REMOTE" ]; then \
		echo "Already up to date ($$LOCAL); no committed change on GitHub."; \
	elif git merge-base --is-ancestor "$$REMOTE" "$$LOCAL"; then \
		echo "Local main contains origin/main and has committed changes; nothing to pull."; \
	elif git merge-base --is-ancestor "$$LOCAL" "$$REMOTE"; then \
		if [ -n "$$(git status --porcelain)" ]; then \
			echo "error: origin/main has a newer commit, but the worktree is not clean; commit or stash local changes first"; \
			exit 1; \
		fi; \
		git merge --ff-only origin/main && \
		echo "Updated main: $$LOCAL -> $$REMOTE"; \
	else \
		echo "error: local main and origin/main have diverged; resolve with an explicit merge or rebase"; \
		exit 1; \
	fi

# Stages all changes, commits with message = short local datetime (YYYYMMDD-HHMMSS) if needed, then pushes.
# Custom message: make github-push GITHUB_COMMIT_MSG='wip'
GITHUB_COMMIT_MSG ?=

github-push: github-check
	@git rev-parse --git-dir >/dev/null 2>&1 || { echo "error: not a git repository"; exit 1; }
	@git remote get-url origin >/dev/null 2>&1 || { echo "error: no origin remote (run: make github-repo-create or github-remote-ssh)"; exit 1; }
	@# Guard against a stale lock left by an interrupted git operation.
	@if test -f .git/index.lock; then \
		echo "warning: found .git/index.lock; removing stale lock"; \
		rm -f .git/index.lock; \
	fi
	@STAMP=$$(date +%Y%m%d-%H%M%S); \
	git add -A; \
	if git diff --cached --quiet; then \
		echo "No changes to commit; pushing."; \
	else \
		if [ -n "$(GITHUB_COMMIT_MSG)" ]; then \
			git commit -m "$(GITHUB_COMMIT_MSG)" && echo "Committed (custom message)."; \
		else \
			git commit -m "$$STAMP" && echo "Committed: $$STAMP"; \
		fi; \
	fi
	git push -u origin main

# Full flow (sequential — safe with make -j): init → main → commit → gh create → verify
github-bootstrap:
	@$(MAKE) github-check
	@$(MAKE) git-init
	@$(MAKE) git-main
	@$(MAKE) github-initial-commit
	@$(MAKE) github-repo-create
	@$(MAKE) github-verify

# -----------------------------------------------------------------------------
# Local CI and security gates. GitHub Actions runs no CI for this repository.
#   make ci        rustfmt + ruff/mypy checks, structural + C sanitizer tests, Rust tests,
#                  Clippy (-D warnings), relay build
#   make security  gitleaks (git history), trivy fs (HIGH/CRITICAL), workflow linters
#   make audit     security + RustSec advisories + full-severity trivy report
# None of these targets flashes hardware, publishes, deploys, commits or pushes.
# -----------------------------------------------------------------------------

# Homebrew's keg-only rustup keeps its `+toolchain` proxies off PATH, where a
# Homebrew `rust` formula can shadow them; the scripts need `cargo +stable`.
RUSTUP_PROXY_DIR ?= $(firstword $(wildcard /opt/homebrew/opt/rustup/bin /usr/local/opt/rustup/bin))
ifneq ($(RUSTUP_PROXY_DIR),)
export PATH := $(RUSTUP_PROXY_DIR):$(PATH)
endif
# make 3.81 resolves directly executed recipe commands with its original PATH.
CARGO ?= $(if $(RUSTUP_PROXY_DIR),$(RUSTUP_PROXY_DIR)/cargo,cargo)

TRIVY_SEVERITY ?= HIGH,CRITICAL
TRIVY_FLAGS    ?= --skip-dirs target --skip-dirs firmware/.embuild
WORKFLOWS      := $(wildcard .github/workflows/*.yml .github/workflows/*.yaml)

need = @command -v $(1) >/dev/null 2>&1 || { echo "error: $(1) is required for make $@"; exit 1; }

.PHONY: ci test-static fmt fmt-check py-lint security secrets vuln workflow-lint audit \
	hooks-install hooks-check audit-schedule audit-unschedule

test-static:
	./scripts/test.sh --static

fmt:
	$(CARGO) +stable fmt --all

fmt-check:
	$(CARGO) +stable fmt --all -- --check

# Python helper scripts: ruff + strict mypy from the uv dev group (pyproject.toml).
py-lint:
	$(call need,uv)
	uv run --locked ruff check
	uv run --locked ruff format --check
	uv run --locked mypy

ci: fmt-check py-lint
	./scripts/test.sh
	./scripts/build-relay.sh

secrets:
	$(call need,gitleaks)
	gitleaks git --redact -v .

vuln:
	$(call need,trivy)
	trivy fs --exit-code 1 --severity $(TRIVY_SEVERITY) $(TRIVY_FLAGS) .

workflow-lint:
	@if [ -z "$(WORKFLOWS)" ]; then \
		echo "No GitHub workflows present; nothing for actionlint/zizmor to check."; \
	else \
		actionlint $(WORKFLOWS) && \
		GH_TOKEN="$${GH_TOKEN:-$$(gh auth token 2>/dev/null)}" zizmor --persona auditor $(WORKFLOWS); \
	fi

security: secrets vuln workflow-lint

audit: security
	@test -f Cargo.lock || { echo "error: Cargo.lock is missing; run make ci first"; exit 1; }
	$(call need,cargo-audit)
	$(CARGO) audit
	trivy fs --exit-code 0 $(TRIVY_FLAGS) .

# Git gates from .pre-commit-config.yaml: pre-commit = fast checks, pre-push = ci + security.
hooks-install:
	$(call need,pre-commit)
	pre-commit install --hook-type pre-commit --hook-type pre-push

hooks-check:
	pre-commit run --all-files

# Optional weekly `make audit` via a per-user launchd agent (never GitHub `schedule`).
AUDIT_LABEL ?= $(APP_ID).audit
AUDIT_PLIST := $(HOME)/Library/LaunchAgents/$(AUDIT_LABEL).plist
AUDIT_LOG   ?= $(HOME)/Library/Logs/$(AUDIT_LABEL).log

audit-schedule:
	@mkdir -p "$(dir $(AUDIT_PLIST))" "$(dir $(AUDIT_LOG))"
	sed -e 's|@LABEL@|$(AUDIT_LABEL)|g' -e 's|@ROOT@|$(CURDIR)|g' \
		-e 's|@PATH@|$(PATH)|g' -e 's|@LOG@|$(AUDIT_LOG)|g' \
		scripts/launchd/audit.plist.in > "$(AUDIT_PLIST)"
	plutil -lint "$(AUDIT_PLIST)"
	-launchctl bootout gui/$$(id -u) "$(AUDIT_PLIST)" 2>/dev/null
	launchctl bootstrap gui/$$(id -u) "$(AUDIT_PLIST)"
	@echo "Weekly audit scheduled (Mondays 09:30); log: $(AUDIT_LOG)"

audit-unschedule:
	-launchctl bootout gui/$$(id -u) "$(AUDIT_PLIST)"
	rm -f "$(AUDIT_PLIST)"

# -----------------------------------------------------------------------------
# Desktop tray, Mac app and cleanup
#   make tray       run the relay with its desktop tray (status, Restart, Quit);
#                   settings come from RELAY_ENV (copy config/relay.env.example, chmod 600)
#   make app        build "Flipper MCP.app" and its package for SoluxHub in dist/ (Apple silicon),
#                   signed without a name; installs nothing
#   make clean      remove everything builds and tools generate: build output (target/,
#                   build/), release archives (dist/), firmware/FAP artifacts, caches, OS junk
#   make clean-all  clean, plus everything installed for this repository: .venv (uv), ESP-IDF
#                   (.embuild), ESP managed components, Flipper SDK (.ufbt), generated
#                   sdkconfig, the git hooks from make hooks-install and the launchd agent
#                   from make audit-schedule
# Both keep source, lock files (Cargo.lock, uv.lock, ESP dependencies.lock), local
# configuration (config/config.txt, config/relay.env, .env) and logs. Shared per-user
# toolchains (rustup, the esp toolchain, ~/.cargo, the uv cache) are never touched.
# -----------------------------------------------------------------------------

RELAY_ENV ?= config/relay.env

CLEAN_DIRS     := target firmware/target relay/target build firmware/build flipper-app/build \
	dist flipper-app/dist .ruff_cache .mypy_cache .pytest_cache .hypothesis htmlcov
CLEAN_FILES    := .coverage
INSTALLED_DIRS := .venv .embuild firmware/.embuild .ufbt flipper-app/.ufbt \
	managed_components firmware/managed_components
GENERATED      := firmware/sdkconfig firmware/sdkconfig.old
# Installed trees hold their own .bin/.elf files; make clean leaves them to make clean-all.
CLEAN_PRUNE    := \( -path ./.git -o -path ./.venv -o -path ./.embuild -o -path ./firmware/.embuild \
	-o -path ./.ufbt -o -path ./flipper-app/.ufbt -o -path ./managed_components \
	-o -path ./firmware/managed_components \)

.PHONY: tray app clean clean-all

tray:
	@test -f "$(RELAY_ENV)" || { echo "error: $(RELAY_ENV) not found; copy config/relay.env.example, fill it in and chmod 600"; exit 1; }
	$(CARGO) +stable run --release --locked --package flipper-mcp-relay --features tray -- \
		--tray --env-file "$(RELAY_ENV)"

app: export RUST_TOOLCHAIN ?= stable
app: export FEATURES := tray
app:
	@set -e; target=aarch64-apple-darwin; version="$$(scripts/release/version.sh)"; \
	binary="$$(scripts/release/build-relay.sh $$target)"; \
	app="$$(scripts/release/bundle.sh "$$binary" "$$version" dist)"; \
	scripts/release/apple.sh adhoc "$$app"; \
	scripts/release/package.sh "$$app" $$target "$$version" dist

clean:
	rm -rf $(CLEAN_DIRS) $(CLEAN_FILES)
	find . $(CLEAN_PRUNE) -prune -o -type d \( -name __pycache__ -o -name __MACOSX \) -prune \
		-exec rm -rf {} +
	find . $(CLEAN_PRUNE) -prune -o -type f \( -name '*.elf' -o -name '*.bin' -o -name '*.fap' \
		-o -name '*.map' -o -name '*.pyc' -o -name '*.profraw' -o -name .DS_Store \) -exec rm -f {} +
	@echo "Removed build output, release archives, firmware/FAP artifacts and caches."

clean-all: clean
	rm -rf $(INSTALLED_DIRS) $(GENERATED)
	@if command -v pre-commit >/dev/null 2>&1; then \
		pre-commit uninstall --hook-type pre-commit --hook-type pre-push; \
	else \
		hooks="$$(git rev-parse --git-path hooks 2>/dev/null)"; \
		for hook in pre-commit pre-push; do \
			if [ -n "$$hooks" ] && [ -f "$$hooks/$$hook" ] && grep -q "pre-commit.com" "$$hooks/$$hook"; then \
				rm -f "$$hooks/$$hook" && echo "Removed the $$hook git hook"; \
			fi; \
		done; \
	fi
	@if [ -f "$(AUDIT_PLIST)" ]; then $(MAKE) --no-print-directory audit-unschedule; fi
	@echo "Removed installed environments, SDKs, managed components, git hooks and the audit agent."
	@echo "Kept lock files and local configuration. Restore with: uv sync, ./scripts/build.sh,"
	@echo "ufbt, make hooks-install, make audit-schedule."
