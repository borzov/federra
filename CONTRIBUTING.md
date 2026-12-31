# Contributing to Federra

## Branches and pull requests

Start with a clean working tree. Use the same name, `main`, locally and on GitHub.
Set these options once per clone to remove stale remote references on fetch and
stop a pull if local and remote history have diverged.

```sh
git config --local fetch.prune true
git config --local pull.ff only
git fetch origin
git switch main
git merge --ff-only origin/main
git switch --no-track -c fix/chat-scroll origin/main
```

For work assigned to a version, use `release/X.Y.Z` from the first task through
release verification. Reuse the version branch if it already exists.
For work outside a planned version, choose `feature/` for new functionality,
`fix/` for bugs, `refactor/` for internal changes, `ci/` for automation and
`docs/` for documentation. Follow the [release process](docs/releases.md)
for `release/X.Y.Z`, including the maintainer's approval before any remote work.

Keep each commit focused. Use an imperative subject, add a regression test for
a bug fix and describe user-visible changes under [Unreleased](CHANGELOG.md).
Review `git diff`, stage explicit paths and review `git diff --cached`.

Submit changes to `main` through a pull request. Review the diff and wait for
applicable checks to pass. Do not push directly to `main` or rewrite its history.
GitHub removes merged branches. After updating local `main`, use `git branch -d`
for merged local branches. If Git refuses, inspect the remaining commits first.
Keep local release branches until the published files have been verified.

## Checks

For ordinary pull requests, mark a draft ready for review to start the builds.
CI skips heavy jobs for changes limited to Markdown under `docs/` and the root
README, CONTRIBUTING and CHANGELOG. Known desktop-only paths skip iOS.
Each workflow records its decision in the PR scope summary. Unknown changes,
pull requests from `release/*` (including drafts) and manual runs use all
jobs in the requested workflows.

- Run the [development checks](README.md#development) before submitting code.
  CI checks formatting, dependency policy, localization, the Windows installer,
  desktop builds and tests on Windows and macOS, Clippy and macOS packaging.
- For iOS, shared Rust or localization changes, run the [simulator tests](README.md#ios-simulator).
  CI prepares the Swift bindings and runs the Federra scheme on an iPhone simulator.
- Matrix integration tests run on Mondays, on pull requests, and on manual dispatch.
  Run the Synapse, federation and MatrixRTC scripts locally for changes to sync, encryption, federation or calls.

To prime the macOS dependency cache, run the macOS workflow manually on
`main`. Both Apple jobs can restore the same Cargo and SwiftPM downloads. Leave the Actions
variable `CI_MACOS_CACHE_TARGETS` unset unless measuring compiled Rust
dependencies. Check cache usage before enabling it with `true` and compare
restore, build and save times against the download-only run. The Apple and
Windows workflows keep Cargo timing reports for seven days. The Windows
desktop summary records the Git tree, runner image, Rust version and cache
hit for comparison across PR and push runs. Both runs still execute the tests.

Pin Actions to full commit hashes and keep the release version in a comment.
Review the repository allowlist before adding another action. Dependabot checks
Cargo and GitHub Actions weekly. Review dependency changes and their tests before merging.

Report sensitive findings through the [security policy](SECURITY.md).
