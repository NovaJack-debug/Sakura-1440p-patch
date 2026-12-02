# Sakura-1440p-patch

**此项目由 AI 编写完成。**

为《樱花萌放。》（さくら、もゆ。）提供 Windows 64 位的 2560 × 1440 内部渲染。补丁以 RFVP 为基础，支持日文原版、Windows 汉化 v0.1.8+HS 和 Windows 汉化 v0.2.0_0222_fix1。

## 下载和使用

三版高清补丁见 [1.20 Release](https://github.com/NovaJack-debug/Sakura-1440p-patch/releases/tag/1.20)。三版全解锁存档见 [1.11 Release](https://github.com/NovaJack-debug/Sakura-1440p-patch/releases/tag/1.11)。

| 下载包 | 游戏版本 | 启动器旁的存档目录 |
| --- | --- | --- |
| `Sakura1440-JP-1.20.zip` | 日文原版 | `Japanese/save` |
| `Sakura1440-CN-018-1.20.zip` | Windows 汉化 v0.1.8+HS | `Chinese/save` |
| `Sakura1440-CN-020-1.20.zip` | Windows 汉化 v0.2.0_0222_fix1 | `Chinese-v020/save` |

1. 将 ZIP 内的整个文件夹解压到包含 `Sakura.hcb` 的游戏目录。
2. 运行解压后文件夹内的启动器。日文与汉化版可同时安装。
3. 汉化版从游戏目录读取 `patch.dat`、`patch.bin` 和 `subtitle`。请保留原汉化安装。

同一汉化版本更新启动器时可以继续使用有效的 RFVP 存档。安装对应的全解锁存档前，请先备份存档目录里的 `rfvp_global.bin`。全解锁存档包含通关状态、各项鉴赏与全篇已读，使用游戏默认设置。

## 主要功能

- 2560 × 1440 的内部渲染，支持高分辨率文字、立绘和 CG。窗口大小沿用游戏设定。
- ALBUM → BUSTSHOT MODE 支持用滚轮围绕指针缩放人物（12.5%～400%），按住中键拖动，按 Home 恢复默认构图。
- 修复 CG 自动及手动缩放时的短暂重影，优化 CG 解码和遮罩转场。
- 修复全屏片头被裁切的问题，改善 OP1 和 OP2 的 WMV 解码缓冲。
- 中文版可使用原汉化安装中的 ASS 字幕、字体和 libass 渲染 OP1 与 OP2 的歌词特效。
- 在 LOG 历史记录中点击目标行的右半部分即可回跳，左侧语音按钮仍可重播。最多保留 64 个回跳点。
- 汉化版支持系统字体选择、完整字体名称显示，以及读取旧存档后手动存档的修复。

## 源码与构建

[开发说明](docs/development.md) 提供构建步骤、两版的源码关系和功能入口。可直接在 [engine](engine) 中编辑 Rust 源文件。

RFVP 修改使用 [MPL 2.0](LICENSE)。使用的第三方代码及相应说明见 [licenses](licenses)。运行需要自备游戏和适用的汉化文件。

## 致谢

- RFVP 提供 Rust 实现的 FVP 引擎及脚本工具。[xmoezzz/rfvp](https://github.com/xmoezzz/rfvp)
- ShinkiEMU 提供 v0.1.8+HS 汉化数据结构、资源别名及启动提示的兼容资料。[Project-Shinkirou/ShinkiEMU](https://github.com/Project-Shinkirou/ShinkiEMU)
- LLVM-MinGW 提供 Windows GNU 构建所用的编译工具链。[mstorsjo/llvm-mingw](https://github.com/mstorsjo/llvm-mingw)

## 友情链接

- [FVP 文本回跳补丁](https://github.com/NovaJack-debug/fvp-text-jump)
