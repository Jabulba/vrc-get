# Build ALCOM with GPUI

**Back up projects you plan to change.** Both versions of ALCOM share your settings and project database. Close the other version before editing a project. The GPUI build has its own application ID, leaves file and URL handlers alone and has no update feed.

## Build requirements

Install Git, [Rust](https://rustup.rs/) 1.100 or later and the tools for your system. Then run the [commands in the main README](../../README.md).

* **Windows** needs the MSVC Rust toolchain, Visual Studio's "Desktop development with C++" workload and a Windows SDK that includes `fxc.exe`.
* **macOS** needs Xcode with the Metal toolchain. If the Metal compiler is missing, use `cargo run --release --locked --features gpui_platform/runtime_shaders` for the last command. The app will compile shaders at startup.
* **Linux** needs a Vulkan driver and development libraries for fonts, Wayland and X11. On Ubuntu, install the build dependencies with the following command.

```sh
sudo apt install build-essential cmake pkg-config libfontconfig1-dev libwayland-dev \
  libx11-xcb-dev libxcb-xkb-dev libxkbcommon-x11-dev
```

## Build a local package

For an installable copy, install Python 3.11 or later and run `python packaging/build.py` in `alcom-gpui` on the target OS. The script builds with the GPUI lockfile and writes packages and checksums to `target/packages/<commit>`.

* Linux also needs curl, desktop-file-utils and squashfs-tools. The script downloads the AppImage runtime and checks its SHA-256 digest. CI builds on Ubuntu 22.04. Building on a newer distribution can raise the minimum glibc version.
* Windows also needs Inno Setup 6. CI runs `--test-install` on a disposable runner. This option installs and removes the app for the current user.
* macOS needs Xcode with the Metal toolchain. Install both Rust targets with `rustup target add aarch64-apple-darwin x86_64-apple-darwin`. The Intel-only helper lets macOS offer Rosetta when an older Unity editor needs it.

| System | How to run the package |
| --- | --- |
| Linux | Make the AppImage executable with `chmod +x *.AppImage`. Run it with `--appimage-extract-and-run` if FUSE is unavailable. |
| Windows | Run the per-user setup program or extract the portable ZIP and run `alcom-gpui.exe`. |
| macOS | Open the DMG and drag the app to Applications. The app runs on Intel and Apple Silicon. |

These builds have no publisher signature. The Mac app uses an ad hoc signature and has no notarization. Your OS may block it.

## Refresh the credits

After changing dependencies, run `cargo fetch --locked` and `python3 packaging/licenses.py` from the GPUI workspace. Use `python3 packaging/licenses.py --check` to check for drift. Regular builds use the checked-in inventory.

The script reads the runtime dependencies for each desktop target. It keeps the notices that ship with each crate. For crates that omit license files, it uses the shared repository license or standard terms allowed by the crate's metadata. Update the separate asset entries when replacing icons or the bundled libxml2.

## What CI checks

Pushes to `native/gpui` and pull requests that touch GPUI or its inputs run the tests on Linux, Windows and Intel Macs. Linux also checks formatting and Clippy. It renders the [approved windows](../tests/visual/run.sh) in a Fedora container with the reference fonts and Mesa driver. If a screen changes, extract `gpui-visual-diff` and open `index.html` to compare the images.

The packaging jobs run `--check-package` on the built binary and again through each packaged copy. This checks the embedded translations, build identity, registration policy and updater configuration without opening a window or loading your profile. Windows also tests uninstallation. macOS mounts the DMG and verifies the signatures and architectures.

Each [GPUI run](https://github.com/Jabulba/vrc-get/actions/workflows/ci-gpui.yml?query=branch%3Anative%2Fgpui) removes the packages after testing. CI never uploads the packages or publishes a release.
