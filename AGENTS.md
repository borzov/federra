# Federra for macOS

For intermediate builds the user will install, always use
`bash scripts/package-macos.sh --signed-local` with a new `BUILD_NUMBER`
and the existing Developer ID Application identity in `MACOS_SIGN_IDENTITY`.
Keep the direct-download bundle ID `org.example.ElementNative` and the same
signing team. Verify the app in the DMG against the previous signed build's
designated requirement when available.

If signing is unavailable, report the blocker. Never substitute an ad hoc
or Sandbox build. Use `--sandbox` only for explicit sandbox testing.
