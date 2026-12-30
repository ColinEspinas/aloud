# Releasing

A release is made by pushing a tag that names the version the workspace has in
`Cargo.toml`:

1. Set `version` under `[workspace.package]` in `Cargo.toml`, commit and push.
2. Tag that commit `v<version>` and push the tag: `git tag v0.2.0`, then
   `git push origin v0.2.0`.

The [build workflow](../.github/workflows/build.yml) then builds and tests Aloud,
refuses a tag that isn't the version in `Cargo.toml`, and publishes:

| File | For |
| --- | --- |
| `Aloud-windows-x64-setup.exe` | Installing on Windows, for the user alone. |
| `Aloud-windows-x64.zip` | Those already installed on Windows, which update themselves from it, and people who would rather unzip it. |
| `Aloud-macos-arm64.dmg` | Installing on a Mac. |
| `Aloud-macos-arm64.zip` | Those already installed on a Mac: the application alone. |
| `aloud-release.json` | What the release says of itself: its version, and the address, size and SHA-256 of each `.zip`. |
| `aloud-release.json.sig` | Its Ed25519 signature. |

What people read on the release's page is [release-notes.md](release-notes.md),
then the list of what changed that GitHub makes.

## How it updates itself

Aloud reads `aloud-release.json` of the newest release half a minute after it
starts, then every six hours. It follows it only when it is signed with the key
whose public half is built in (`RELEASE_KEY` in `crates/app/src/updating.rs`),
fetches the `.zip` of its system, checks its SHA-256, and unpacks it in the
`updates` folder of the user's profile. The next start puts it in the place of
the version there is, all or nothing, and starts it.

When nothing has gone on for ten minutes and no window is opened, it starts
again by itself for that, with the same conversation, microphone and pill as
before. "Update by itself", in the settings, turns that off, and looking for new
versions with it.

One that is built on the computer it runs on, from Cargo's folder, isn't updated.

## The keys

Three secrets of the repository sign a release:

| Secret | What it is |
| --- | --- |
| `UPDATE_SIGNING_KEY` | The Ed25519 private key, in PEM, that signs `aloud-release.json`. Without it, nothing is released. |
| `MAC_IDENTITY` | The certificate the Mac's application is signed with, a `.p12` in base64. |
| `MAC_IDENTITY_PASSWORD` | Its password. |

Keep a copy of them elsewhere: GitHub never shows them again. With another
`UPDATE_SIGNING_KEY`, every version already installed refuses the next ones.
With another certificate, macOS asks everyone again for what they had allowed.

The certificate is our own, not Apple's: it makes macOS take each version for
the same application, and doesn't keep it from warning the first time.

## Trying an update

`ALOUD_UPDATE_FROM=<folder>` takes a release from a folder instead of GitHub. It
has to hold the `.zip` files, and what `scripts/release-manifest.sh` makes of
them with the real key. Use it on a copy of the application, with `--profile`.
