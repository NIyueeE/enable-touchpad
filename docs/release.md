# Release

> English | [简体中文](release.zh.md)

The released baseline is `v0.1.0`. Cutting the next release is a review plus a
tag push:

```bash
just tag                 # release review, then create the local vX.Y.Z tag
git push origin vX.Y.Z   # the deliberate release act
```

`just tag` reads the workspace package version from `[workspace.package]` in
`Cargo.toml`, runs `githooks/pre-tag`, and only creates the annotated tag when
the review passes. The product package is `app/Cargo.toml` and inherits that
version; its name is the binary name. If you create the tag by hand,
`githooks/pre-push` still runs the review for every `v*` tag, and
`.github/workflows/release.yml` checks the same invariants again.

Create the tag on the commit that contains the final release state. A docs
commit pushed after the tag is outside that release.

Release targets live in `.github/targets.json`: Linux x86_64 and arm64 (static
musl), macOS arm64 and x86_64, and Windows x86_64. The product package and
binary name come from `app/Cargo.toml`; the release, SBOM and test-build
workflows read them there.

Only the Windows x86_64 archive contains the Tauri app. The Linux and macOS
archives, and the GHCR image, run the same package's stub, which reports that no
backend exists on that platform. The full five-target matrix is kept so the
shared template pipeline stays exercised until those adapters exist. The
frontend is built and embedded only for Windows; the Tauri dependency is absent
on the other targets.

## Tag review

`githooks/pre-tag` is a short review of the release state. It runs before
`just tag` creates the tag locally, and inside `githooks/pre-push` for every
`v*` tag in a push. The push path reviews the tag's commit, not the working
tree, so re-pushing an old tag reviews that tag's state. To run the review
without creating a tag, use `just tag-check`.

| Check | What it rejects |
|-------|-----------------|
| tag name ↔ `[workspace.package]` version; product inherits `version.workspace = true`; `Cargo.lock` in sync | a tag that names a version the product does not carry |
| exactly one dated `## [x.y.z] - YYYY-MM-DD` section in `CHANGELOG.md`, with prose, and an empty `[Unreleased]` | a missing, duplicated, undated or empty section |
| clean working tree and an absent tag (local `just tag` only) | a tag that would miss uncommitted state, or a tag that already exists |
| advisory checklist | no mechanical check; a human or agent audits the changelog, docs and the `just check` result |

A tag-only push stops after the local review. The tagged commit's heavy gates
ran when its branch was pushed, and the remote workflow does not rely on that
history. It proves the tag commit is on `main`, verifies `Cargo.lock` with
`--locked`, and reruns `just verify` and `just deps` before building anything.
A tag cut from an unmerged commit or a red tree fails there.

## Container image (GHCR)

The Linux release archive is built from a static musl binary, so it does not
depend on the runner's glibc. The release also builds a `linux/amd64` image
from the same static musl target. `just image` is the recipe used locally, in
CI and by the release image job: it builds the musl product stub, builds the
scratch image and smoke-tests it. [Containerfile](../Containerfile) is the
recipe; the build context contains only the binary under `bin/amd64` plus that
file. CI runs `just image` on every code change, so a broken Containerfile is
caught before a release.

The image is pushed to `ghcr.io/<owner>/<repo>` with the release tag and, for
stable releases only, `latest`. A pre-release tag (`vX.Y.Z-rc.N`) is marked as
a GitHub prerelease and does not move `latest`, matching the release itself.
The OCI `org.opencontainers.image.source` label links the package to the
repository.

GHCR package visibility is a repository setting: the first push creates a
private package. Make it public in the package settings if the template should
publish publicly. To add `linux/arm64`, build a second musl binary into
`bin/arm64` and extend the recipe with buildx.

The image job runs after every release binary and before the draft release is
published. If it fails, the GitHub Release stays a draft.

## Test builds (not releases)

`.github/workflows/test-build.yml` builds test artifacts for chosen platforms
from any commit. Dispatch it from the Actions tab (**Test build → Run
workflow**), choose a `ref` (full commit SHA, branch, or tag) and `targets`
(`linux`, `macos`, `windows`). Windows builds install Node/pnpm and build the
Vite frontend before compiling the Tauri app. Artifacts expire after 7 days and
are never published as a Release. Releases stay tag-driven.

## Notes

- Release notes come from `CHANGELOG.md` (Keep a Changelog format). Record
  changes under `## [Unreleased]`, then move that content into a dated
  `## [x.y.z] - YYYY-MM-DD` section before tagging. The release fails unless
  there is exactly one dated section with prose and `[Unreleased]` is empty.
  A duplicated empty section can publish empty notes, so the check requires
  exactly one section.
- The tag and the workspace version must agree. `githooks/pre-tag` checks it
  locally and `release.yml` checks it again on the tag; the version in
  `[workspace.package]` is the single source, and `app/Cargo.toml` inherits it.
- Archives and the image use the tuned release profile. The five targets are
  Linux `x86_64-unknown-linux-musl` and `aarch64-unknown-linux-musl`, macOS
  `aarch64-apple-darwin` and `x86_64-apple-darwin`, and Windows
  `x86_64-pc-windows-msvc`. Every binary is built with `--locked` and the
  `[profile.release]` settings (thin LTO, one codegen unit, abort on panic,
  stripped symbols).
- The Windows upload job builds the frontend bundle and passes
  `manifest-path: app/Cargo.toml` to the upload action. The SBOM job generates
  `app/sbom.cdx.json` for the product with `--target all` and uploads it as the
  release's `sbom.cdx.json`.
- The release is draft-first. A tag creates a draft release; binaries,
  SHA-256 checksums and the container image are attached while it is still a
  draft, and only the final `publish` job makes it public. A failed platform
  or image leaves a draft, not a partial public release.
- The workflow checks the changelog rules again. A local tag created with
  `git tag` instead of `just tag` is still reviewed on push, and a missing or
  malformed section fails the release rather than publishing empty notes.
- Permissions are per job. Release jobs need `contents: write`; the image job
  needs `packages: write`; the preflight job only reads. The attestation job
  needs `id-token: write` and `attestations: write`.
- The SBOM job generates `app/sbom.cdx.json` with CycloneDX for all targets and
  uploads it to the draft. The attestation job downloads every release asset
  and creates GitHub build provenance for the archives, checksums and SBOM.
- The `publish` job runs in the release environment, named `release`. That
  environment requires a reviewer before a public release; adjust the reviewer
  list in repository settings. The draft and all assets exist before the job
  starts.
- To retry a failed build, re-run the workflow from the Actions tab.
  `create-release` reuses the existing draft and the upload action replaces
  existing assets; a re-run does not modify a release that is already public.
  If the draft was never published and is gone, deleting and re-pushing the tag
  (`git push origin :vX.Y.Z`) is allowed only to repair that failed release.
  Once a release is published, never delete or rewrite its tag; publish a new
  patch release instead.
- Verify a commit without releasing with the test build above; do not use a
  release tag as a build test.
