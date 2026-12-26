#!/usr/bin/env python3
"""Build the JP, CN or STEAM Sakura 1440p launcher and a distributable ZIP."""

import argparse
import os
from pathlib import Path, PurePosixPath
from shutil import copyfile, which
import subprocess
from tempfile import TemporaryDirectory
from urllib.request import urlretrieve
from zipfile import ZIP_DEFLATED, ZipFile

ROOT = Path(__file__).resolve().parents[1]
BUILD = ROOT / "build"
TARGET = "x86_64-pc-windows-gnu"
ENGINE = ROOT / "engine"
VERSION = (ENGINE / "crates/rfvp/SAKURA_VERSION").read_text(encoding="ascii").strip()
REVISION = (ROOT / "UPSTREAM").read_text(encoding="ascii").strip()


def upstream_archive(supplied):
    if supplied:
        return supplied.resolve(strict=True)
    cache = BUILD / f"rfvp-{REVISION}.zip"
    if not cache.exists():
        download = cache.with_suffix(".download")
        url = f"https://api.github.com/repos/xmoezzz/rfvp/zipball/{REVISION}"
        try:
            urlretrieve(url, download)
            with ZipFile(download) as archive:
                if archive.testzip():
                    raise RuntimeError("The RFVP archive failed its CRC check.")
            download.replace(cache)
        finally:
            download.unlink(missing_ok=True)
    return cache


def prepare(destination, archive_path, edition):
    with ZipFile(archive_path) as archive:
        # GitHub API zipball and the full-commit source ZIP use different roots.
        roots = (f"xmoezzz-rfvp-{REVISION[:7]}", f"rfvp-{REVISION}")
        root = None
        for entry in archive.infolist():
            path = PurePosixPath(entry.filename)
            if (not path.parts or path.parts[0] not in roots
                    or (root is not None and path.parts[0] != root)
                    or path.is_absolute() or ".." in path.parts or "\\" in entry.filename):
                raise ValueError(f"Unexpected RFVP archive entry: {entry.filename}")
            root = path.parts[0]
            relative = path.parts[1:]
            if entry.is_dir() or not relative:
                continue
            output = destination.joinpath(*relative)
            if not output.resolve().is_relative_to(destination):
                raise ValueError(f"Invalid RFVP archive path: {entry.filename}")
            output.parent.mkdir(parents=True, exist_ok=True)
            output.write_bytes(archive.read(entry))

    for changed in sorted(ENGINE.rglob("*")):
        if changed.is_file():
            output = destination / changed.relative_to(ENGINE)
            output.parent.mkdir(parents=True, exist_ok=True)
            copyfile(changed, output)
    if edition == "JP":
        subprocess.run(
            ["git", "-c", "core.autocrlf=false", "apply", "--ignore-space-change", str(ROOT / "patches" / "ja-jp.patch")],
            cwd=destination, check=True,
        )


def version_resource(source, linker):
    """Use the same patch version for Explorer, the executable and the ZIP."""
    parts = VERSION.split(".")
    if not 2 <= len(parts) <= 4 or any(not p.isdecimal() or int(p) > 65535 for p in parts):
        raise ValueError(f"Unexpected Sakura version: {VERSION}")
    numbers = ",".join([str(int(p)) for p in parts] + ["0"] * (4 - len(parts)))
    compiler = Path(which(linker) or linker).resolve()
    windres = compiler.with_name(f"x86_64-w64-mingw32-windres{compiler.suffix}")
    rc = source / "sakura-version.rc"
    obj = source / "sakura-version.o"
    rc.write_text(f'''1 VERSIONINFO
FILEVERSION {numbers}
PRODUCTVERSION {numbers}
FILEOS 0x40004
FILETYPE 1
BEGIN
  BLOCK "StringFileInfo"
  BEGIN
    BLOCK "040904B0"
    BEGIN
      VALUE "FileDescription", "Sakura 1440p RFVP Launcher"
      VALUE "FileVersion", "{VERSION}"
      VALUE "ProductName", "Sakura 1440p"
      VALUE "ProductVersion", "{VERSION}"
    END
  END
  BLOCK "VarFileInfo"
  BEGIN
    VALUE "Translation", 0x0409, 1200
  END
END
''', encoding="ascii")
    subprocess.run([str(windres), "-O", "coff", "-i", str(rc), "-o", str(obj)], check=True)
    return obj


def compile_launcher(source, linker):
    env = os.environ.copy()
    cargo_home = Path(env.get("CARGO_HOME", Path.home() / ".cargo")).resolve()
    target = BUILD / "target"
    rustflags = ["--remap-path-scope=all"]
    for directory, replacement in ((ROOT, "/source"), (cargo_home, "/cargo")):
        for prefix in sorted({str(directory), directory.as_posix()}):
            rustflags.append(f"--remap-path-prefix={prefix}={replacement}")
    env.update({
        "CARGO_ENCODED_RUSTFLAGS": "\x1f".join(rustflags),
        "CARGO_TARGET_DIR": str(target),
        "CARGO_TARGET_X86_64_PC_WINDOWS_GNU_LINKER": linker,
        "CC_x86_64_pc_windows_gnu": linker,
    })
    resource = version_resource(source, linker)
    subprocess.run(
        ["cargo", "rustc", "--locked", "--release", "-p", "rfvp", "--bin", "rfvp",
         "--target", TARGET, "--", "-C", f"link-arg={resource}"],
        cwd=source, env=env, check=True,
    )
    launcher = target / TARGET / "release" / "rfvp.exe"
    binary = launcher.read_bytes()
    for directory in (ROOT, cargo_home):
        for text in (str(directory), directory.as_posix()):
            if any(text.encode(encoding) in binary for encoding in ("utf-8", "utf-16-le")):
                raise RuntimeError("The built launcher still contains local compilation paths.")
    return launcher


def compile_subtitle_helper(destination, linker):
    compiler = Path(which(linker) or linker).resolve()
    compiler = compiler.with_name(f"i686-w64-mingw32-gcc{compiler.suffix}")
    if not compiler.is_file():
        raise FileNotFoundError("The Chinese build needs the 32-bit LLVM-MinGW GCC driver.")
    helper = destination / "sakura-op-ass.exe"
    subprocess.run(
        [str(compiler), "-O2", "-Wall", "-Wextra", "-municode", "-s",
         str(ROOT / "tools" / "sakura_op_ass.c"), "-o", str(helper)],
        check=True,
    )
    return helper


def package(edition, source, launcher, subtitle_helper=None):
    name = "Sakura1440-Steam" if edition == "STEAM" else f"Sakura1440-{edition}"
    dist = ROOT / "dist"
    dist.mkdir(exist_ok=True)
    output = dist / f"{name}-{VERSION}.zip"
    usage = ROOT / "docs" / f"usage-{edition.lower()}.txt"
    if VERSION not in usage.read_text(encoding="utf-8-sig").splitlines()[0]:
        raise ValueError(f"Update {usage.name} to version {VERSION} before packaging.")
    source_prefix = f"{name}/RFVP-source"
    if edition == "CN" and subtitle_helper is None:
        raise ValueError("The Chinese patch requires the OP subtitle helper.")
    with ZipFile(output, "w", compression=ZIP_DEFLATED, compresslevel=6) as archive:
        archive.write(launcher, f"{name}/{name}.exe")
        if edition == "CN":
            archive.write(subtitle_helper, f"{name}/sakura-op-ass.exe")
            archive.write(ROOT / "tools" / "sakura_op_ass.c", f"{source_prefix}/tools/sakura_op_ass.c")
        archive.write(usage, f"{name}/使用说明.txt")
        archive.writestr(
            f"{source_prefix}/README.txt",
            f"{name} {VERSION}\n"
            f"Corresponding RFVP source is available at "
            f"https://github.com/NovaJack-debug/Sakura-1440p-patch\n"
            f"Apply these files over RFVP revision {REVISION}.\n",
        )
        archive.write(ROOT / "LICENSE", f"{source_prefix}/LICENSE-RFVP.txt")
        for notice in sorted((ROOT / "licenses").glob("*.txt")):
            archive.write(notice, f"{source_prefix}/{notice.name}")
        for path in sorted(ENGINE.rglob("*")):
            if path.is_file():
                relative = path.relative_to(ENGINE)
                archive.write(source / relative, f"{source_prefix}/{relative.as_posix()}")
    print(output)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--edition", type=str.upper, required=True, choices=("JP", "CN", "STEAM"))
    parser.add_argument("--upstream-archive", type=Path)
    parser.add_argument("--prepare-only", action="store_true")
    parser.add_argument("--linker", help="Path to the x86_64 LLVM-MinGW GCC-compatible driver")
    args = parser.parse_args()

    BUILD.mkdir(exist_ok=True)
    upstream = upstream_archive(args.upstream_archive)
    if args.prepare_only:
        checkout = BUILD / f"source-{args.edition}"
        checkout.mkdir()
        prepare(checkout, upstream, args.edition)
        print(checkout)
        return

    linker = args.linker or which("x86_64-w64-mingw32-gcc")
    if not linker:
        parser.error("Install LLVM-MinGW and add its bin directory to PATH, or pass --linker.")
    with TemporaryDirectory(prefix=f"source-{args.edition}-", dir=BUILD) as directory:
        checkout = Path(directory)
        prepare(checkout, upstream, args.edition)
        launcher = compile_launcher(checkout, linker)
        helper = compile_subtitle_helper(checkout, linker) if args.edition == "CN" else None
        package(args.edition, checkout, launcher, helper)


if __name__ == "__main__":
    main()
