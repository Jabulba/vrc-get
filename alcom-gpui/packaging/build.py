"""Build and exercise a native ALCOM GPUI development package."""
# SPDX-License-Identifier: MPL-2.0

import argparse
import hashlib
import json
import os
import plistlib
import shutil
import subprocess
import sys
import tempfile
import zipfile
from pathlib import Path

WORKSPACE = Path(__file__).resolve().parents[1]
GUI = WORKSPACE.parent / "vrc-get-gui"
ICONS = GUI / "icons"
RUNTIMES = {
    "x86_64": "2fca8b443c92510f1483a883f60061ad09b46b978b2631c807cd873a47ec260d",
    "aarch64": "00cbdfcf917cc6c0ff6d3347d59e0ca1f7f45a6df1a428a0d6d8a78664d87444",
}


def run(*args, **kwargs):
    subprocess.run(args, check=True, **kwargs)


def output(*args, **kwargs):
    return subprocess.check_output(args, text=True, **kwargs).strip()


def digest(path):
    with path.open("rb") as file:
        return hashlib.file_digest(file, "sha256").hexdigest()


def probe(*command):
    return json.loads(output(*command, "--check-package", timeout=60))


def verify(expected, *command):
    actual = probe(*command)
    if actual != expected:
        raise RuntimeError(f"Expected {expected}, got {actual}")


def notices(folder, revision):
    repo = os.getenv("GITHUB_REPOSITORY", "Jabulba/vrc-get")
    shutil.copyfile(WORKSPACE.parent / "LICENSE", folder / "LICENSE.txt")
    (folder / "SOURCE.txt").write_text(
        f"ALCOM GPUI development build\nhttps://github.com/{repo}/tree/{revision}\n",
        encoding="utf-8",
    )


def linux(tmp, binary, info, revision, stem):
    arch = info["arch"]
    runtime = tmp / "runtime"
    run(
        "curl",
        "-fLsS",
        "--retry",
        "3",
        "-o",
        runtime,
        f"https://github.com/AppImage/type2-runtime/releases/download/20251108/runtime-{arch}",
    )
    if digest(runtime) != RUNTIMES[arch]:
        raise RuntimeError("AppImage runtime checksum mismatch")

    app = tmp / "AppDir"
    exe = Path("usr/bin/alcom-gpui")
    (app / exe).parent.mkdir(parents=True)
    shutil.copy(binary, app / exe)
    (app / "AppRun").symlink_to(exe)
    app_id = info["id"]
    shutil.copy(ICONS / "icon.png", app / f"{app_id}.png")
    (app / ".DirIcon").symlink_to(f"{app_id}.png")
    desktop = app / f"{app_id}.desktop"
    desktop.write_text(
        f"[Desktop Entry]\nType=Application\nName={info['name']}\n"
        f"Exec=alcom-gpui\nIcon={app_id}\nStartupWMClass={app_id}\n"
        "Terminal=false\nCategories=Development;\n",
        encoding="utf-8",
    )
    run("desktop-file-validate", desktop)
    notices(app, revision)

    image = tmp / f"{stem}.AppImage"
    run(
        "mksquashfs",
        app,
        image,
        "-noappend",
        "-all-root",
        "-no-xattrs",
        "-no-progress",
        "-comp",
        "zstd",
        "-offset",
        str(runtime.stat().st_size),
    )
    with image.open("r+b") as file:
        file.write(runtime.read_bytes())
    image.chmod(0o755)
    verify(info, image, "--appimage-extract-and-run")
    return [image]


def windows(tmp, binary, info, revision, stem, test_install):
    files = tmp / "portable"
    files.mkdir()
    shutil.copy(binary, files / binary.name)
    notices(files, revision)
    portable = tmp / f"{stem}.zip"
    with zipfile.ZipFile(portable, "w", zipfile.ZIP_DEFLATED) as archive:
        for file in sorted(files.iterdir()):
            archive.write(file, file.name)
    with zipfile.ZipFile(portable) as archive:
        archive.extractall(tmp / "unpacked")
    verify(info, tmp / "unpacked" / binary.name)

    iscc = shutil.which("iscc") or Path(os.environ["PROGRAMFILES(X86)"]) / "Inno Setup 6/ISCC.exe"
    arch = {"x86_64": "x64", "aarch64": "arm64"}[info["arch"]]
    run(
        iscc,
        "/Qp",
        f"/O{tmp}",
        f"/F{stem}-setup",
        f"/DSource={files}",
        f"/DName={info['name']}",
        f"/DIdentifier={info['id']}",
        f"/DVersion={info['version']}",
        f"/DArch={arch}",
        WORKSPACE / "packaging/windows.iss",
    )
    installer = tmp / f"{stem}-setup.exe"
    if test_install:
        # Only for a disposable Windows user. This writes an uninstall entry.
        dest = tmp / "Test installation"
        flags = ["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]
        run(installer, *flags, f"/DIR={dest}", timeout=120)
        try:
            verify(info, dest / binary.name)
        finally:
            run(dest / "unins000.exe", *flags, timeout=120)
        if (dest / binary.name).exists():
            raise RuntimeError("Uninstaller left the application in place")
    return [portable, installer]


def bundle(path, name, identifier, version, executable, **extra):
    contents = path / "Contents"
    (contents / "MacOS").mkdir(parents=True)
    with (contents / "Info.plist").open("wb") as plist:
        plistlib.dump(
            dict(
                CFBundleName=name,
                CFBundleDisplayName=name,
                CFBundleIdentifier=identifier,
                CFBundleExecutable=executable,
                CFBundlePackageType="APPL",
                CFBundleVersion=version,
                CFBundleShortVersionString=version,
                LSMinimumSystemVersion=os.environ["MACOSX_DEPLOYMENT_TARGET"],
                **extra,
            ),
            plist,
        )
    run("plutil", "-lint", contents / "Info.plist")
    return contents / "MacOS" / executable


def macos(tmp, binary, info, revision, stem):
    folder = tmp / "disk"
    app = folder / f"{info['name']}.app"
    exe = bundle(
        app,
        info["name"],
        info["id"],
        info["version"],
        binary.name,
        CFBundleIconFile="icon.icns",
        NSHighResolutionCapable=True,
    )
    shutil.copy(binary, exe)
    resources = app / "Contents/Resources"
    resources.mkdir()
    shutil.copy(ICONS / "icon.icns", resources)
    notices(resources, revision)

    # The dependency dialog launches this Intel-only helper on Apple Silicon.
    name = "ALCOM Rosetta Helper"
    helper = app / f"Contents/Helpers/{name}.app"
    tool = bundle(
        helper, name, info["id"] + ".rosetta-helper", info["version"], name, LSBackgroundOnly=True
    )
    run(
        "rustc",
        "--edition=2024",
        "-Cpanic=abort",
        "-O",
        "--target",
        "x86_64-apple-darwin",
        GUI / "rosetta-helper/src/main.rs",
        "-o",
        tool,
    )
    if output("lipo", "-archs", tool) != "x86_64":
        raise RuntimeError("The Rosetta helper must be Intel-only")
    for path in (helper, app):
        run("codesign", "--force", "--sign", "-", "--timestamp=none", path)
    (folder / "Applications").symlink_to("/Applications")
    dmg = tmp / f"{stem}.dmg"
    run("hdiutil", "create", "-volname", info["name"], "-srcfolder", folder, "-format", "UDZO", dmg)
    mount = tmp / "mounted"
    run("hdiutil", "attach", "-readonly", "-nobrowse", "-mountpoint", mount, dmg)
    try:
        run("codesign", "--verify", "--deep", "--strict", mount / app.name)
        installed = mount / exe.relative_to(folder)
        if set(output("lipo", "-archs", installed).split()) != {"arm64", "x86_64"}:
            raise RuntimeError("The Mac app must contain Intel and Apple Silicon code")
        verify(info, installed)
    finally:
        run("hdiutil", "detach", mount)
    return [dmg]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--test-install",
        action="store_true",
        help="install and uninstall on a disposable Windows runner",
    )
    args = parser.parse_args()
    os.chdir(WORKSPACE)
    revision = output("git", "rev-parse", "HEAD")
    metadata = json.loads(
        output("cargo", "metadata", "--locked", "--no-deps", "--format-version=1")
    )
    target = Path(metadata["target_directory"])
    version = next(p["version"] for p in metadata["packages"] if p["name"] == "alcom-gpui")
    host = output("rustc", "--print", "host-tuple")
    arch = host.split("-")[0]
    build = ["cargo", "build", "--locked", "--release", "-p", "alcom-gpui"]
    out = target / "packages" / revision
    out.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=target) as scratch:
        tmp = Path(scratch)
        if sys.platform == "darwin":
            os.environ["MACOSX_DEPLOYMENT_TARGET"] = "12.0"
            slices = []
            for triple in ("aarch64-apple-darwin", "x86_64-apple-darwin"):
                run(*build, "--target", triple)
                slices.append(target / triple / "release/alcom-gpui")
            binary = tmp / "alcom-gpui"
            run("lipo", "-create", *slices, "-output", binary)
            platform = "macos-universal"
        elif sys.platform == "win32":
            run(
                *build,
                "--target",
                host,
                env={**os.environ, "RUSTFLAGS": "-C target-feature=+crt-static"},
            )
            binary = target / host / "release/alcom-gpui.exe"
            platform = f"windows-{arch}"
        elif sys.platform == "linux":
            if arch == "x86_64":
                build += ["--features", "libxml2-arch-legacy-package,libxml2-dnf-compat-package"]
            run(*build)
            binary = target / "release/alcom-gpui"
            platform = f"linux-{arch}"
        else:
            parser.error("Build on Linux, macOS or Windows")

        info = probe(binary)
        if info["arch"] != arch or info["version"] != version or not info["id"].endswith(".dev"):
            raise RuntimeError(f"Unexpected GPUI binary: {info}")
        stem = f"ALCOM-GPUI-{version}-{revision[:10]}-{platform}"
        if sys.platform == "darwin":
            packages = macos(tmp, binary, info, revision, stem)
        elif sys.platform == "win32":
            packages = windows(tmp, binary, info, revision, stem, args.test_install)
        else:
            packages = linux(tmp, binary, info, revision, stem)
        for package in packages:
            checksum = digest(package)
            package.replace(out / package.name)
            (out / f"{package.name}.sha256").write_text(
                f"{checksum}  {package.name}\n",
                encoding="ascii",
                newline="\n",
            )
            print(f"Verified {out / package.name}")


if __name__ == "__main__":
    main()
