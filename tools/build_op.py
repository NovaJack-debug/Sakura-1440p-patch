"""Build an optional, source-dependent Sakura opening pack. Requires NumPy."""
import argparse
import hashlib
from pathlib import Path
import struct
from tempfile import TemporaryDirectory
from zipfile import ZipFile

import numpy as np

from build import ROOT, VERSION

BLOCK = 4 * 1024 * 1024
# Only accept matched original/approved 1440p60 pairs, including embedded Steam captions.
PAIRS = {
    "Steam": [
        ("27dea88349990c577053975f430dc68472ce8764e238843628cbe5558f750fbf",
         "1e3904a1dee04ff3e49f8e0567be6b000c6206266ca12ab9f60fb934e64aedf2"),
        ("7ffa797d2ac7de39eb8d17b7b97b8911c1d331dc52133242233e2dc34d443652",
         "edbd0da981ce4db63282a16a31d6ab7f0cbf0f5565dd0e5dbfe91602e991e2f2"),
    ],
    "JP-CN": [
        ("80669ffb96ef6ecd4382c11ccb1a5ede9acd493a8c8423be90997e5e57e8bd47",
         "37a820d1a28971095a80f2793372a79bc9581e47c81fef50aacb8f69ff0ee345"),
        ("60f68c765f1fbdbdbc1265f6ad20e53f6a6f858ab74953a268fcdc1ea6ca85c4",
         "9d45c4196468a7274c582b033e0019b4d7557fd9be093926a1ccbdbf4da6b380"),
    ],
}


def difference(src, hd, fp, hashes):
    original_size, size = src.stat().st_size, hd.stat().st_size
    if not 0 < original_size <= size <= 512 * 1024 * 1024:
        raise ValueError("Invalid OP size")
    fp.write(struct.pack("<8sQQ", b"SKOPD001", original_size, size))
    before, after = hashlib.sha256(), hashlib.sha256()
    with src.open("rb") as source, hd.open("rb") as target:
        while target.tell() < size:
            if source.tell() == original_size:
                source.seek(0)
            count = min(BLOCK, original_size - source.tell(), size - target.tell())
            a, b = source.read(count), target.read(count)
            if len(a) != count or len(b) != count:
                raise IOError("Truncated OP input")
            if target.tell() <= original_size:
                before.update(a)
            after.update(b)
            fp.write(hashlib.sha256(a).digest())
            fp.write(hashlib.sha256(b).digest())
            fp.write((np.frombuffer(b, np.uint8) - np.frombuffer(a, np.uint8)).tobytes())
    if (before.hexdigest(), after.hexdigest()) != hashes:
        raise ValueError(f"Wrong edition or unverified encode for {src.name}")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--edition", required=True, choices=PAIRS)
    parser.add_argument("--movie", required=True, type=Path, help="Original 01.wmv and 02.wmv")
    parser.add_argument("--hd", required=True, type=Path, help="Verified 01.mp4 and 02.mp4")
    args = parser.parse_args()
    steam = args.edition == "Steam"
    folder = "OP-1440p60-Steam" if steam else "OP-1440p60"
    launchers = "Sakura1440-Steam" if steam else "Sakura1440-JP 或 Sakura1440-CN"
    dist = ROOT / "dist"
    dist.mkdir(exist_ok=True)
    dest = dist / f"Sakura1440-OP-{args.edition}-{VERSION}.zip"
    notes = (f"樱花萌放 {VERSION} 可选高清 OP · 2560×1440 / 60 fps\r\n\r\n"
             f"先安装对应的 {VERSION} 主补丁。将整个 {folder} 目录放到 {launchers} 文件夹内，"
             "与启动器 EXE 同级。保留游戏原版 movie 文件夹。\r\n"
             "首次启动会用原版 01.wmv、02.wmv 在本目录生成两支 MP4，需约 500 MB 额外空间。"
             "请等待启动完成。无需替换游戏文件。\r\n"
             "游戏关闭后移走本目录即可恢复原片。若生成失败，查看启动器旁的 .launch.log。"
             "播放时可在本目录的 playback.log 中确认 HD 或 original。\r\n")
    notes += ("官中版保留原片内嵌字幕和特效。\r\n" if steam else
              "萌译版沿用原汉化 ASS 字幕及字体。如同时安装两个主补丁，请分别解压。\r\n")
    with TemporaryDirectory(dir=dist) as tmp:
        temp = Path(tmp) / dest.name
        with ZipFile(temp, "x") as pack:
            pack.writestr(f"{folder}/安装说明.txt", notes.encode("utf-8-sig"))
            for num, hashes in enumerate(PAIRS[args.edition], 1):
                key = f"{num:02}"
                with pack.open(f"{folder}/{key}.opdiff", "w") as fp:
                    difference(args.movie / f"{key}.wmv", args.hd / f"{key}.mp4", fp, hashes)
        temp.replace(dest)
    print(dest)


if __name__ == "__main__":
    main()
