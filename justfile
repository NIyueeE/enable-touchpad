# Task runner for the enable-touchpad repo.
# `just` (no arguments) lists all recipes.

default:
    @just --list

# One-time setup per clone: activate git hooks + install missing check tools.
setup:
    #!/usr/bin/env bash
    set -euo pipefail
    cd "$(git rev-parse --show-toplevel)"
    git config core.hooksPath githooks
    echo "hooksPath -> githooks"
    for tool in cargo-machete cargo-audit cargo-outdated cargo-deny; do
        if command -v "$tool" >/dev/null 2>&1; then
            echo "ok:      $tool"
        else
            echo "install: $tool"
            cargo install "$tool" --locked
        fi
    done
    if ! command -v node >/dev/null 2>&1; then
        echo "setup: Node.js 22.12 or newer is required for the Tauri UI" >&2
        exit 1
    fi
    if ! node -e 'const [major, minor] = process.versions.node.split(".").map(Number); process.exit(major > 22 || (major === 22 && minor >= 12) ? 0 : 1)'; then
        echo "setup: Node.js 22.12 or newer is required; found $(node --version)" >&2
        exit 1
    fi
    echo "ok:      node $(node --version)"
    if ! command -v pnpm >/dev/null 2>&1; then
        echo "setup: pnpm 11 is required (corepack enable pnpm)" >&2
        exit 1
    fi
    pnpm_version="$(pnpm --version)"
    if [ "${pnpm_version%%.*}" != "11" ]; then
        echo "setup: pnpm 11 is required; found $pnpm_version (corepack enable pnpm)" >&2
        exit 1
    fi
    echo "ok:      pnpm $pnpm_version"
    echo "==> frontend dependencies"
    pnpm --dir app/ui install --frozen-lockfile
    echo "setup complete"

# Auto-fix formatting across the workspace.
fmt:
    cargo fmt --all
    pnpm --dir app/ui run format

# Install the frontend dependencies exactly as locked.
ui-install:
    pnpm --dir app/ui install --frozen-lockfile

# Strict frontend checks: svelte-check, ESLint, Prettier.
ui-check:
    pnpm --dir app/ui run check

# Build the embedded frontend bundle consumed by the Windows app.
ui-build:
    pnpm --dir app/ui run build

# Run the frontend unit tests.
ui-test:
    pnpm --dir app/ui run test

# Run the product app with a freshly built frontend.
run:
    pnpm --dir app/ui run build
    cargo run -p enable-touchpad

# Run tests (cargo-nextest when installed, otherwise cargo test).
test:
    #!/usr/bin/env bash
    set -euo pipefail
    cd "$(git rev-parse --show-toplevel)"
    pnpm --dir app/ui run build
    pnpm --dir app/ui run test
    if command -v cargo-nextest >/dev/null 2>&1; then
        cargo nextest run --workspace
    else
        cargo test --workspace
    fi

# Run only the release review (githooks/pre-tag) without creating a tag.
tag-check:
    githooks/pre-tag

# Release review + create the local annotated v* tag for the workspace version.
# Pushing the tag is the deliberate release act — the review fires again inside
# pre-push; see AGENTS.md §5 and docs/release.md.
tag:
    #!/usr/bin/env bash
    set -euo pipefail
    cd "$(git rev-parse --show-toplevel)"
    version=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -1)
    githooks/pre-tag --tag "v${version}"
    git tag -a "v${version}" -m "v${version}"
    echo "tagged v${version} — push it deliberately: git push origin v${version}"

# Deterministic gates for CI and release preflight: no Git context, no network audit.
verify:
    cargo fmt --all -- --check
    githooks/check-docs
    pnpm --dir app/ui run check
    pnpm --dir app/ui run build
    pnpm --dir app/ui run test
    cargo clippy --workspace --all-targets --all-features -- -D warnings
    cargo test --locked --workspace

# Build the release profile (LTO/panic=abort/strip are exercised here).
build-release:
    pnpm --dir app/ui run build
    cargo build --release --locked -p enable-touchpad

# Build the static musl binary and the scratch GHCR image, then smoke-test it.
# Linux only: requires musl-gcc (musl-tools) and docker or podman.
# IMAGE overrides the image tag (default: <package>:dev); CONTAINER_ENGINE picks
# docker/podman; SOURCE_URL sets the OCI source label.
image:
    #!/usr/bin/env bash
    set -euo pipefail
    cd "$(git rev-parse --show-toplevel)"

    if ! command -v musl-gcc >/dev/null 2>&1; then
        echo "image: musl-gcc not found; install musl-tools (Linux)" >&2
        exit 1
    fi

    engine="${CONTAINER_ENGINE:-}"
    if [ -z "$engine" ]; then
        if command -v docker >/dev/null 2>&1; then
            engine=docker
        elif command -v podman >/dev/null 2>&1; then
            engine=podman
        else
            echo "image: neither docker nor podman found" >&2
            exit 1
        fi
    fi

    package="$(sed -n 's/^name = "\([^"]*\)"/\1/p' app/Cargo.toml | head -1)"
    image="${IMAGE:-${package}:dev}"

    rustup target add x86_64-unknown-linux-musl
    cargo build --release --locked -p "$package" --target x86_64-unknown-linux-musl
    mkdir -p bin/amd64
    cp "target/x86_64-unknown-linux-musl/release/${package}" bin/amd64/

    "$engine" build --build-arg TARGETARCH=amd64 \
        --build-arg "BIN=${package}" \
        --build-arg "SOURCE_URL=${SOURCE_URL:-}" \
        -f Containerfile -t "$image" .
    "$engine" run --rm "$image" | grep -q 'no touchpad backend'
    echo "image ok: $image"

# Dependency policy: unused dependencies + advisories/licenses in both ecosystems.
deps:
    cargo machete
    cargo audit
    cargo deny check
    pnpm --dir app/ui audit --audit-level high

# Advisory-only freshness check; not part of the blocking chain.
freshness:
    cargo outdated --root-deps-only
    pnpm --dir app/ui outdated || true

# Self-test the docs-alignment gate: a broken mirror must fail.
docs-gate-selfcheck:
    tests/check-docs.sh

# Run the full local check chain (pre-commit + pre-push hooks).
check:
    #!/usr/bin/env bash
    set -euo pipefail
    cd "$(git rev-parse --show-toplevel)"
    githooks/pre-commit
    githooks/pre-push
