# 开发说明

项目使用 [UPSTREAM](../UPSTREAM) 中固定的 RFVP 提交。[上游源码](https://github.com/xmoezzz/rfvp/tree/1f0c2795f26e3a7d705980f7de2a8891a513281c)

`engine/` 保留经过修改的 Rust 文件和依赖锁文件，目录结构与 RFVP 一致。这套文件对应汉化版。构建日文版时，脚本在同一份源码上应用 [日文版差异](../patches/ja-jp.patch)，以复现 1.00 日文启动器的源码。

## 修改入口

| 功能 | 文件 |
| --- | --- |
| 版本识别、游戏文件定位、CG 镜头脚本、汉化资源加载 | [sakura_patch.rs](../engine/crates/rfvp/src/sakura_patch.rs) |
| 渲染尺寸、原图读取、渲染与存档衔接 | [app.rs](../engine/crates/rfvp/src/app.rs)、[texture.rs](../engine/crates/rfvp/src/subsystem/resources/texture.rs) |
| CG 遮罩淡入淡出 | [gpu_mask_wipe.rs](../engine/crates/rfvp/src/rendering/gpu_mask_wipe.rs)、[gpu_mask_wipe.wgsl](../engine/crates/rfvp/src/rendering/gpu_mask_wipe.wgsl) |
| OP 中文字幕、ASS 位图合成 | [sakura_subtitles.rs](../engine/crates/rfvp/src/subsystem/resources/videoplayer/sakura_subtitles.rs)、[sakura_op_ass.c](../tools/sakura_op_ass.c) |
| 字体选择、字形排版与字体栏宽度 | [text_manager.rs](../engine/crates/rfvp/src/subsystem/resources/text_manager.rs)、[text.rs](../engine/crates/rfvp/src/subsystem/components/syscalls/text.rs) |
| 存档、读档和历史回跳 | [save_manager.rs](../engine/crates/rfvp/src/subsystem/resources/save_manager.rs)、[vm_runner.rs](../engine/crates/rfvp/src/vm_runner.rs)、[sakura_jump_delta.rs](../engine/crates/rfvp/src/sakura_jump_delta.rs) |

先修改 `engine/` 下的文件。如果公共改动与日文版差异落在同一段代码，一并更新差异文件。新增构建产物前，分别验证两版均能启动并显示标题画面。

## 构建

准备 Git、Python 3.10 或更新版本、Rust 和 LLVM-MinGW。在 Windows PowerShell 中将 LLVM-MinGW 的 `bin` 放入 `PATH`，确认 `x86_64-w64-mingw32-gcc` 可用。1.00 使用 Rust 1.100.1、`x86_64-pc-windows-gnu` 和 LLVM-MinGW 20261117 MSVCRT。

```powershell
rustup target add x86_64-pc-windows-gnu
python .\tools\build.py --edition CN
python .\tools\build.py --edition JP
```

脚本从 GitHub 获取固定版本的 RFVP 源码，应用当前仓库的修改，然后运行 Cargo。发行 ZIP 写入 `dist/`。Rust 编译时会将本机源码和依赖路径改写为通用路径。要从已有的上游 ZIP 构建，可传入 `--upstream-archive 路径`。

汉化版还使用同一套 LLVM-MinGW 的 `i686-w64-mingw32-gcc` 构建字幕辅助程序。它在播放 OP 时调用用户原汉化安装自带的 32 位 libass 和 ASS 字幕。字幕按影片的播放时间绘制，并与影片一起缩放。[libass](https://github.com/libass/libass)

要在编辑器中查看完整工程，可先展开源码，再从 `build/source-<版别>/` 打开 Cargo 工作区。

```powershell
python .\tools\build.py --edition CN --prepare-only
python .\tools\build.py --edition JP --prepare-only
```

## 验证

两版各使用一份测试存档。确认标题画面、首张 CG 的自动缩放、手动缩放、LOG 回跳和重新启动后读档。汉化版再检查字体切换及读档后立即手动存档。反馈问题时请附补丁版别、游戏版本和复现操作。

文本回跳差分基于友情链接项目的 1.05 版本，调整了 RFVP 的历史行索引与加载地址。[对应源码](https://github.com/NovaJack-debug/fvp-text-jump/tree/acad8400d531d0e00298e0f4d4c9a95c81a4d468)
