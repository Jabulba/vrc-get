# ALCOM GPUI development builds

Open the [GPUI runs](https://github.com/Jabulba/vrc-get/actions/workflows/ci-gpui.yml?query=branch%3Anative%2Fgpui) and choose a successful run for the commit you want. Download the artifact for your computer and extract it. GitHub keeps each artifact for 14 days.

**Back up projects you plan to change.** GPUI shares your ALCOM settings and project database. Close the other app before editing a project. These builds have their own application ID, leave file and URL handlers alone and have no update feed.

| Artifact | What to open |
| --- | --- |
| `gpui-linux-x86_64` or `gpui-linux-aarch64` | Make the AppImage executable with `chmod +x *.AppImage`. Run it with `--appimage-extract-and-run` if FUSE is unavailable. |
| `gpui-windows-x86_64` or `gpui-windows-aarch64` | Run the per-user setup program or extract the portable ZIP and run `alcom-gpui.exe`. |
| `gpui-macos-universal` | Open the DMG and drag the app to Applications. The app contains both Intel and Apple Silicon code. |

These builds have no publisher signature. The Mac app uses an ad hoc signature and has no notarization. Your OS may block it. Each package includes a source link. The accompanying SHA-256 file lets you check the download for corruption.

## Build locally

Use a Git checkout, Python 3.11 or later and Rust 1.100.0. Run `python packaging/build.py` in `alcom-gpui` on the target OS. The script builds with the GPUI lockfile and writes packages and checksums to `target/packages/<commit>`.

* Linux needs the GPUI development libraries in [the workflow](../../.github/workflows/ci-gpui.yml), curl, desktop-file-utils and squashfs-tools. The script downloads the AppImage runtime and checks its SHA-256 digest. CI builds on Ubuntu 22.04. Building on a newer distribution can raise the minimum glibc version.
* Windows needs the MSVC toolchain, a Windows SDK with `fxc.exe` and Inno Setup 6. CI also runs `--test-install` on a disposable runner. This option installs and removes the app for the current user.
* macOS needs Xcode with the Metal toolchain. Install both Rust targets with `rustup target add aarch64-apple-darwin x86_64-apple-darwin`. The Intel-only helper lets macOS offer Rosetta when an older Unity editor needs it.

## What CI checks

Pushes to `native/gpui` and pull requests that touch GPUI or its inputs run the tests on Linux, Windows and Intel Macs. Linux also checks formatting and Clippy. It renders the [approved windows](../tests/visual/run.sh) in a Fedora container with the reference fonts and Mesa driver. If a screen changes, extract `gpui-visual-diff` and open `index.html` to compare the images.

The packaging jobs run `--check-package` on the built binary and again through each packaged copy. This checks the embedded translations, build identity, registration policy and updater configuration without opening a window or loading your profile. Windows also tests uninstallation. macOS mounts the DMG and verifies the signatures and architectures. No job publishes a release.
