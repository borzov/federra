# Releasing Federra

## Working on a version

Start each version from the latest `origin/main` following the [branch workflow](../CONTRIBUTING.md).
For example, run `git fetch origin --tags` and `git switch --no-track -c release/0.1.10 origin/main`
in a clean checkout. Keep all release work local until the maintainer has tested
the candidate locally and explicitly approved publication. Before approval, do
not push branches, commits or tags, open pull requests, trigger remote builds,
or upload files or drafts to GitHub.
Use one focused commit per task, with a short imperative subject and tests for changed behavior.
Review the diff, stage explicit paths and check the staged diff before committing.

Update [CHANGELOG.md](../CHANGELOG.md) with each user-visible change. Write in English
under **Unreleased**, grouped by **Added**, **Changed**, **Deprecated**, **Removed**,
**Fixed** or **Security** as defined by [Keep a Changelog](https://keepachangelog.com/en/1.1.0/).
Describe the effect on users. Omit empty categories, internal refactors and plans.
Keep sensitive security details private until coordinated disclosure.

During 0.x development, use 0.1.x for incremental improvements and fixes, and 0.2.0
or later minor versions for major milestones. Use a separate increasing build number
for each distributed platform build. Never replace a published tag or binary.

## App Store availability

For both macOS and iOS, select specific storefronts in App Store Connect and exclude Ukraine (`UKR`). Verify the saved availability before every submission. The list of interface languages does not control storefront availability.

Before running `scripts/asc-configure-appstore.sh`, check the Cargo version and both version localizations in App Store Connect. The script changes live settings. It disables UKR first, enables the remaining storefronts by ID and checks the saved list. A failed upload or validation stops the script. Inspect any changes already applied before retrying.

## Release checklist

1. Review the [roadmap](../ROADMAP.md) and outstanding issues. Before packaging, update
   the version in Cargo.toml, refresh the Federra entry in Cargo.lock and check the
   version and build number in every package. Document any upgrade steps.
2. Run the [Rust, Synapse and federation checks](../README.md#development),
   `bash scripts/test-package-macos.sh` and the [iOS simulator tests](../README.md#ios-simulator).
   Verify upgrades from the previous release with a test profile. Check signing,
   installation and launch on each target offered for download. Record untested platforms.
3. Keep changes under Unreleased until the release date is confirmed. Prepare the
   dated section and comparison links in the release PR. If publication slips,
   correct the date before tagging. Leave a fresh Unreleased heading.
4. Provide a local build and a written summary in Russian for the maintainer.
   Include user-visible changes, steps to test them, results, limitations and
   anything still unverified. Wait for local review and explicit publication approval.
5. After approval, open a pull request from the release branch to main. Review the full diff
   and all platform and Matrix checks. Run any skipped platform workflow manually on
   the release branch. Resolve failures and use a merge commit to preserve the task commits.
   GitHub deletes the remote branch on merge. Keep the local branch through verification.
6. Tag the reviewed merge commit with an annotated `vX.Y.Z` tag. Build from a clean
   checkout of that tag. Create a draft GitHub Release titled `Federra X.Y.Z`.
   Use the dated changelog section for the notes. Add platform requirements,
   installation and upgrade instructions, signing status and known limitations.
7. Attach verified installers, the source archive, third-party notices and SHA256SUMS.
   Compare uploaded digests with local files. Publish after release approval. Verify each
   download and the changelog links while signed in with repository access. Releases in
   this private repository require authentication. Check any separate public distribution
   channel while signed out. Then retire the merged local branch. Ship fixes in a new version.
