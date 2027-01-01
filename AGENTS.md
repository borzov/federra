# Federra for macOS

For intermediate builds the user will install, always use
`bash scripts/package-macos.sh --signed-local` with a new `BUILD_NUMBER`
and the existing Developer ID Application identity in `MACOS_SIGN_IDENTITY`.
Use the registered bundle ID `com.borzov.Federra` and signing team `4C524G83X7`.
Verify the app in the DMG against the previous signed build's designated
requirement when available. For the one-time transition from the placeholder
ID, verify the same Developer ID requirement with only the identifier updated.
Keep a verified copy of the previous installation for rollback.

If signing is unavailable, report the blocker. Never substitute an ad hoc
or Sandbox build. Use `--sandbox` only for explicit sandbox testing.

## Finishing a version task in Orca

Follow [CONTRIBUTING.md](CONTRIBUTING.md) and [docs/releases.md](docs/releases.md).
For an approved implementation task, complete the local handoff below before
reporting the task finished, unless the maintainer asks to leave it uncommitted
or unmerged. Reviews and advice alone do not authorize changes.

1. Identify the version and its existing `release/X.Y.Z` worktree with
   `git worktree list`. Start separate task branches from that release branch.
   Orca's recorded base can be `origin/main`. Keep local `main` unchanged.
2. Review the diff, new files and ignored outputs. Run the relevant checks.
   Include required media, documentation, tests and metadata. Stage explicit
   paths or hunks, inspect `git diff --cached` and make focused local commits.
   Preserve unrelated user edits. Keep secrets and build products out of Git.
3. If working on a task branch, verify the release worktree is clean and on
   the intended branch. From that worktree run `git merge --ff-only <task-branch>`.
   If histories diverge or the target is unclear, preserve both worktrees and
   report the blocker. Never reset, force or discard changes to make a merge fit.
4. Verify the task tip with `git merge-base --is-ancestor <task-tip> release/X.Y.Z`.
   Check the expected files in the release tree, rerun checks there and inspect
   `git status --porcelain -uall` in both worktrees.
5. Before closing, copy installers, finished apps, archives and matching symbols
   to a unique versioned directory outside Orca and Cargo's `target`, e.g.
   `<primary-checkout>-artifacts/X.Y.Z/<task>-<build>/`. Verify checksums against
   the originals and retain a manifest. Never overwrite an earlier build.
6. Report commit IDs, the release worktree, artifact paths, checks and any
   remaining risks. Mark the task workspace safe to remove only after all
   required files are accounted for. Leave removal to Orca and the maintainer
   unless explicitly asked. Never force removal.

Keep the release branch and worktree through release verification. Wait for
explicit publication approval before pushing, opening a PR, starting remote
builds, tagging or uploading. Integrate into `main` through the reviewed release
PR and then fast-forward the primary checkout.
