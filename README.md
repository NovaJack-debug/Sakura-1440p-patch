# Sakura-1440p-patch

**此项目由 AI 编写完成。**

为《樱花萌放。》（さくら、もゆ。）提供 Windows 64 位的 2560 × 1440 内部渲染。补丁以 RFVP 为基础，支持 Steam 官中基础版和官方补丁版、日文原版、萌译汉化 v0.1.8+HS 和萌译汉化 v0.2.0_0222_fix1。

## 1.32 更新

- **可选高清 OP**。三个启动器都支持两支 2560×1440、60 fps 的 OP，剧情和影片鉴赏共用播放器。官中保留内嵌字幕和特效，萌译继续使用原汉化 ASS 字幕。未安装高清包或高清片启动失败时播放原片。
- 修复音乐鉴赏开启随机播放后点击「下一首」可能卡死的问题。
- 修复角色单独设置中问号头像下方提前显示真名的问题，清除官中「其他女性」「其他男性」两侧残字。
- 恢复字体选择按钮的上下白线，重绘下拉列表的双箭头滑块，去掉重复的 UP、DOWN 按钮。保留滚轮和拖动操作。
- 优化 Ctrl 快进时的回跳快照压缩，读档时并行读取回跳历史，减少重复处理。

## 1.31 更新

- **LOG 重播和回跳分开操作**。鼠标移到喇叭时只高亮对应的语音按钮，移到正文时只高亮文本框。点击喇叭或头像重播该行语音，点击正文回到该句。修复滚动后语音与台词错行的问题。
- 重绘 LOG 的喇叭、滚动条、翻页和关闭按钮，以及对话框右侧功能图标和等待动画。图标上的英文保留固定样式。
- 鉴赏主菜单使用高清题字。提前加载常用贴图，减少进入鉴赏、角色单独设置和右键返回时的卡顿，修复返回动画偶尔跳过的问题。
- 恢复字体选择按钮的樱花底纹，以及存读档页的编辑栏、页码、自动存档和「界面设置」页 LOAD、EXIT 的悬停反馈。

## 1.30 主要功能

- 在 **OPTION → 界面设置**（日文版「表示設定」）中预览字体和字号。默认跟随正文字体，界面字号独立为 100%。可单独调整到 70%～150%，也可让字号跟随正文。
- 设置、标题菜单、确认框、对话框右侧功能区、存读档和鉴赏页的文字支持字体切换。可以开启按钮宽度自适应和缺字回退，也可选择保留标题菜单的英文艺术字。
- 标题画面的游戏名按各版本的原字形和配色做双倍分辨率处理，保留英文小字和光晕。修复了全通标题落樱和普通标题粒子显示过少的问题。
- 按 1440p 规格重新绘制了大量资源。主菜单和鉴赏菜单的英文按原位置与字距重绘，保留粉色光晕。设置页顶部图标和各项前的小樱花也按 1440p 绘制。
- 存读档数字、侧栏英文和音乐鉴赏曲名采用固定样式，不随正文字体或字号变化。鉴赏按钮、弹窗樱花和设置页分隔点按 1440p 重绘。头像和预览图按格子从游戏原图重采样。
- **快速档和自动档也能保留回跳历史**。快照在后台压缩，修复回跳后可能重播上一句语音的问题。
- 自动适应桌面可用空间。按 **F6** 恢复窗口并居中，按 **F11** 切换全屏。点击黑边或在黑边滚动鼠标不会操作游戏。
- 动态定位 LOG、F7、字体菜单和镜头修复指令。支持核验部分第三方回跳脚本，新增 [启动前检查与诊断日志](docs/development.md#启动前检查)。

升级前请备份对应版本的数据目录。Steam 云用户还需备份游戏根目录的 `save`。退出游戏后，将对应版本的文件夹合并到原位置，保留自己的存档、回跳历史和设置。萌译版请同时更新 `sakura-op-ass.exe`。

## 1.27 更新

- 新增 Steam 官中 v1.0.2 与官方补丁 v1.18.2 支持。通过 Steam 库启动高清程序，沿用游戏计时和 Steam 云。原版和两种脚本版本分别存档。
- 从 Steam 启动时同步全局进度、手动档、自动档和快速档。直接双击使用本地档。F7 历史、阅读设置留在本机。未接入 Steam 成就。
- [Steam 设置与恢复原版](docs/usage-steam.txt) · [存档隔离原理](docs/steam-cn.md)

## 1.26 更新

- 在游戏内按 **Alt + ↑ / ↓** 调整字号，范围 60%～150%，每次 5%。按 **Alt + 主键盘 0** 恢复 100%。姓名、正文和 LOG 跟随设置，长姓名和长段落会按可用空间临时缩小。
- 默认开启自适应阴影。每个普通字按文本框与背景合成后的亮度调整阴影，边缘采用平滑滤波。按 **Alt + S** 切换原始样式、固定增强和自适应阴影。
- 注释跟随本页实际字号缩放，同组注释优先用同一种字体，减少字体回退造成的大小差异。
- 日文版和两种汉化版本分别保存阅读设置。升级时保留对应版本的存档和回跳历史。

[完整更新日志](CHANGELOG.md) · [自适应文字实现原理](docs/development.md#126-自适应文字)

## 下载和使用

主补丁和可选高清 OP 见 [1.32 Release](https://github.com/NovaJack-debug/Sakura-1440p-patch/releases/tag/1.32)。三版全解锁存档见 [1.11 Release](https://github.com/NovaJack-debug/Sakura-1440p-patch/releases/tag/1.11)。

| 下载包 | 游戏版本 | 本地模式存档目录 |
| --- | --- | --- |
| `Sakura1440-Steam-1.32.zip` | Steam 官中 v1.0.2 / v1.18.2 | `Steam-CN/save` 或 `Steam-CN-118/save` |
| `Sakura1440-JP-1.32.zip` | 日文原版 | `Japanese/save` |
| `Sakura1440-CN-1.32.zip` | Windows 汉化 v0.1.8+HS | `Chinese/save` |
| `Sakura1440-CN-1.32.zip` | Windows 汉化 v0.2.0_0222_fix1 | `Chinese-v020/save` |

1. 将 ZIP 内的整个文件夹解压到包含 `Sakura.hcb` 的游戏目录。
2. Steam 玩家请按[启动选项说明](docs/usage-steam.txt)设置完整路径和 `--steam-launch %command%`，再从库启动。其他版本直接运行解压后的启动器。日文与汉化版可同时安装。
3. 萌译汉化版从游戏目录读取 `patch.dat`、`patch.bin` 和 `subtitle`。请保留原汉化安装。

从原版迁移时可使用 [FVP 存档转换器 1.00](https://github.com/NovaJack-debug/FVP-Save-Bridge/releases/tag/1.00)。剧情续玩为实验功能，请先备份。

同一汉化版本更新启动器时可以继续使用有效的 RFVP 存档。安装对应的全解锁存档前，请先备份存档目录里的 `rfvp_global.bin`。全解锁存档包含通关状态、各项鉴赏与全篇已读，使用游戏默认设置。

## 可选高清 OP

每包都含 OP1、OP2 的差分数据。只需下载与主补丁匹配的一包。将 ZIP 里的整个文件夹解压到启动器 EXE 旁，保留游戏目录中的 `movie/01.wmv` 和 `movie/02.wmv`。

| 版本 | 可选下载 | 解压后的位置 |
| --- | --- | --- |
| Steam 官中两版 | [Sakura1440-OP-Steam-1.32.zip](https://github.com/NovaJack-debug/Sakura-1440p-patch/releases/download/1.32/Sakura1440-OP-Steam-1.32.zip) | `Sakura1440-Steam/OP-1440p60-Steam/` |
| 日文原版、萌译两版 | [Sakura1440-OP-JP-CN-1.32.zip](https://github.com/NovaJack-debug/Sakura-1440p-patch/releases/download/1.32/Sakura1440-OP-JP-CN-1.32.zip) | `Sakura1440-JP/OP-1440p60/` 或 `Sakura1440-CN/OP-1440p60/` |

首次启动会校验原片并自动生成两支高清 MP4。每个启动器目录连同差分包请预留约 1 GB，初次启动可能稍慢。同时使用日文版和萌译版时，请各解压一份。萌译版需保留原汉化的字幕、字体及 libass。

在「鉴赏模式 → 影片鉴赏」可检查播放效果。可选包目录里的 `playback.log` 记录实际使用的影片，`HD` 表示高清片，`original` 表示回退到原片。未生成 MP4 时请检查启动器旁的 `.launch.log`。关闭游戏后移走可选包目录即可恢复原片。

## 原版与 1440p 画面对比

点击截图可查看原尺寸。第一组 CG 的构图接近，可以对照小黑的发丝、睫毛和围巾边缘。两组对白截图取自同一句台词，人物在镜头中的大小有所不同。

| 场景 | 原版（720p 内部渲染） | 高清补丁（1440p 内部渲染） |
| --- | --- | --- |
| 小黑 · 事件 CG | [![小黑 · 事件 CG，原版](docs/screenshots/cg-original.webp)](docs/screenshots/cg-original.webp) | [![小黑 · 事件 CG，高清补丁](docs/screenshots/cg-1440p.webp)](docs/screenshots/cg-1440p.webp) |
| 大雅 · 日间对白 | [![大雅 · 日间对白，原版](docs/screenshots/day-original.webp)](docs/screenshots/day-original.webp) | [![大雅 · 日间对白，高清补丁](docs/screenshots/day-1440p.webp)](docs/screenshots/day-1440p.webp) |
| 小黑 · 夜间对白 | [![小黑 · 夜间对白，原版](docs/screenshots/night-original.webp)](docs/screenshots/night-original.webp) | [![小黑 · 夜间对白，高清补丁](docs/screenshots/night-1440p.webp)](docs/screenshots/night-1440p.webp) |

## 立绘鉴赏操作演示

进入 **ALBUM → BUSTSHOT MODE**，选中小黑。把指针放在人物附近，向下滚动滚轮就能从半身缩到全身。按住鼠标中键向左下方拖动，小黑会跟着移动，背景和菜单留在原位。把指针移到旋转中心，按 **Q** 逆时针或 **E** 顺时针旋转，每次 5°，可长按。按 **Home** 可同时恢复初始角度、大小和位置。

| 默认构图 | 滚轮缩小 | 保持缩放比例，中键拖动 |
| --- | --- | --- |
| [![小黑的默认半身构图](docs/screenshots/kuro-default.webp)](docs/screenshots/kuro-default.webp) | [![缩小后可见小黑全身和双脚](docs/screenshots/kuro-zoom.webp)](docs/screenshots/kuro-zoom.webp) | [![小黑移到画面左侧，大小不变](docs/screenshots/kuro-drag.webp)](docs/screenshots/kuro-drag.webp) |

## 主要功能

- 2560 × 1440 的内部渲染，支持高分辨率文字、立绘和 CG。窗口会适应当前显示器的可用空间。
- ALBUM → BUSTSHOT MODE 支持用滚轮围绕指针缩放人物（12.5%～400%），按住中键拖动，Q / E 旋转，按 Home 恢复默认构图。
- 修复 LOG 回跳后镜头距离变化的问题。更新后新生成的回跳点会保存镜头位置和运动进度。
- 修复 CG 自动及手动缩放时的短暂重影，优化 CG 解码和遮罩转场。
- 修复全屏片头被裁切的问题，改善 OP1 和 OP2 的 WMV 解码缓冲。
- 中文版可使用原汉化安装中的 ASS 字幕、字体和 libass 渲染 OP1 与 OP2 的歌词特效。
- 在 LOG 中，正文和语音按钮分别高亮。点击正文回到该次对白，点击头像或喇叭重播同一行的语音。按 F7 可选择仍在历史中的较早对白。
- 手动档、快速档和自动档都会保留本机回跳历史，重启后读档也能继续回跳。同一版本的存档槽共享压缩数据，磁盘预算为 256 MiB。备份时请一起复制实际使用的 `save` 和本机版本目录中的 `rewind-history`。
- 日文版和汉化版均支持系统字体选择及长字体名称自适应显示。汉化版保留旧档读入后手动存档的修复。

更新记录见 [CHANGELOG.md](CHANGELOG.md)。

## 源码与构建

[开发说明](docs/development.md) 提供构建步骤、各版的源码关系和功能入口。可直接在 [engine](engine) 中编辑 Rust 源文件。

RFVP 修改使用 [MPL 2.0](LICENSE)。使用的第三方代码及相应说明见 [licenses](licenses)。运行需要自备游戏和适用的汉化文件。

## 致谢

- RFVP 提供 Rust 实现的 FVP 引擎及脚本工具。[xmoezzz/rfvp](https://github.com/xmoezzz/rfvp)
- ShinkiEMU 提供 v0.1.8+HS 汉化数据结构、资源别名及启动提示的兼容资料。[Project-Shinkirou/ShinkiEMU](https://github.com/Project-Shinkirou/ShinkiEMU)
- LLVM-MinGW 提供 Windows GNU 构建所用的编译工具链。[mstorsjo/llvm-mingw](https://github.com/mstorsjo/llvm-mingw)

## 问题反馈

请在 [Issues](https://github.com/NovaJack-debug/Sakura-1440p-patch/issues) 提交[故障反馈](https://github.com/NovaJack-debug/Sakura-1440p-patch/issues/new?template=bug.md)或[改进建议](https://github.com/NovaJack-debug/Sakura-1440p-patch/issues/new?template=feature.md)。反馈问题时请注明游戏版本和补丁下载日期，附上复现步骤。请勿上传游戏资源、脚本或存档。

## 友情链接

- [FVP 存档转换器](https://github.com/NovaJack-debug/FVP-Save-Bridge)
- [FVP 文本回跳补丁](https://github.com/NovaJack-debug/fvp-text-jump)
- [FAVORITE HD作品多合一体验优化补丁](https://github.com/NovaJack-debug/Favorite-HD-RFVP-Patch)

文字高清化的倍率、纹理尺寸，以及立绘鉴赏的缩放锚点和图层选择，见[渲染实现说明](docs/development.md#文字如何在-1440p-下保持清晰)。

[返回 FVP 补丁项目导航](https://github.com/NovaJack-debug/FVP-Project-Hub)
