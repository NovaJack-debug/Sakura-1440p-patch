# 开发说明

项目使用 [UPSTREAM](../UPSTREAM) 中固定的 RFVP 提交。[上游源码](https://github.com/xmoezzz/rfvp/tree/1f0c2795f26e3a7d705980f7de2a8891a513281c)

`engine/` 保留经过修改的 Rust 文件和依赖锁文件，目录结构与 RFVP 一致。构建日文版时，脚本在同一份源码上应用 [日文版差异](../patches/ja-jp.patch)。日文版保留独立的读档恢复条件，各版共同维护待写入的剧情和回跳历史。

## 1.32 高清 OP 与设置修复

- 三版共用[高清播放器](../engine/crates/rfvp/src/subsystem/resources/videoplayer/threaded/sakura_hd.rs)，只匹配原脚本中的 `movie/01.wmv` 和 `movie/02.wmv`。Steam 只查找启动器旁的 `OP-1440p60-Steam`，日文和萌译查找 `OP-1440p60`。缺片或高清解码初始化失败时回退到原 WMV。脚本继续使用原始坐标，GPU 保留 2560×1440 的视频纹理。视频经 Windows Media Foundation 解码，沿用原有影片时钟、跳过与停止逻辑。萌译按原片文件名匹配 ASS，官中使用内嵌字幕。
- [差分安装](../engine/crates/rfvp/src/sakura_op_pack.rs)在启动时逐片处理。已有同名 MP4 时跳过。SKOPD001 包头包含原片长度和目标长度。每块最多 4 MiB，读到原片末尾后从头继续。每块含原始块和目标块的 SHA-256，再跟逐字节差值。两侧校验通过后才将临时文件改名。校验失败只记录警告，原片及存档保持不变。`--check` 会校验已安装的差分文件，不生成 MP4。启动器的 `.launch.log` 记录校验结果，影片目录的 `playback.log` 记录实际播放选择。
- [角色设置](../engine/crates/rfvp/src/rendering/sakura_option_labels.rs)按已知图集的 2×2 状态分组，右下格统一绘制问号。姓名栏按原边框的两端重建，避免不同语言的字宽留下残影。

- **音乐鉴赏**　[脚本系统调用](../engine/crates/rfvp/src/subsystem/world.rs)中的 `Rand` 返回 0～32767 的整数。随机切歌用曲目总数取余取得候选下标，浮点值会让 `vm_mod` 返回空值，导致选曲循环无法结束。解锁检查、单曲播放和最近五首的排除规则仍由原脚本执行。测试 `music_shuffle_next_returns_an_unlocked_track` 从四份脚本的下一首分支运行到选曲结果写入，最多执行十万条指令，不调用音频播放。
- **字体选择**　按钮的默认状态保留樱花纹和上下各两像素的白线。下拉列表保留滚轮和可拖动的双箭头滑块。渲染与鼠标命中共用 `is_font_step_button`，按 `opt_parts` 的尺寸和取样区域排除多余的 UP、DOWN 两格及其悬停状态，LOG 翻页按钮不受影响。
- **快进**　[压缩线程](../engine/crates/rfvp/src/sakura_rewind.rs)最多保留上一个快照的一份原始缓冲区，仍计入 40 MiB 队列预算。超过 10 MiB 的缓冲区不缓存，空闲一秒后释放。块前缀仅用于查找候选，逐字节相同才复用压缩结果。末块可能因文件结束而截短，不作为复用候选。队列溢出时仍同步压缩，保留每句回跳记录。
- **读档**　[历史读取](../engine/crates/rfvp/src/sakura_rewind_store.rs)与场景恢复并行，恢复完成后再交给 VM。历史块按内容去重，超过 64 块时最多四路读取，共享 32 MiB 限额并逐块校验。历史损坏时仍可读入剧情存档。仅复用原槽、路径和参数相同且像素未被修改的贴图，内嵌图、调色图和文字按原流程恢复。

## 1.31 菜单和 LOG 交互

- **鉴赏题字**　鉴赏主菜单的题字已合入 `a_top_s1`。校验底图、夜空和题字后，用 `title_bg1_A` 恢复题字下的背景，在原位置合成同版本的高清 `title_logo1`。不匹配时保留原图。
- **菜单反馈**　[界面设置](../engine/crates/rfvp/src/rendering/sakura_interface.rs)打开时，脚本暂停，渲染器按鼠标位置切换顶栏图块。存读档页仅在识别到高清按钮图集时切换页码、自动存档、编辑和导航按钮的悬停图块。弹窗打开时停止处理底层悬停。字体选择按钮从原图集恢复樱花底纹，避开字体名区域。
- **右键返回**　按可见图层识别鉴赏入口、五个子页、CG 大图及设置页。收到右键时留存点击前的画面，等脚本实际切页才开始约 300 毫秒的淡出。每帧最多推进 50 毫秒，避免加载耗时跳过过渡。右键未切页、取消设置确认框或鼠标位于黑边时不播放。
- **菜单贴图缓存**　[后台预绘](../engine/crates/rfvp/src/rendering/sakura_menu_cache.rs)使用游戏当前的资源映射，在独立线程准备标题题字、鉴赏菜单、首张 CG 缩略图集、立绘选择、角色设置和 LOG 头像等 17 张贴图。完整一组约占 187 MiB 显存。脚本重新装入同一资源时，按名称、尺寸和像素校验值复用 GPU 贴图。更换字体或应用界面设置会重建缓存。预绘尚未完成或图片不匹配时，按原路径绘制，不等待后台线程。
- **LOG**　[图标和固定文字](../engine/crates/rfvp/src/rendering/sakura_log.rs)按原图名称、尺寸和校验值匹配，仅替换 GPU 贴图。鼠标使用 1280 × 720 脚本坐标。原脚本从下到上编号，行号 0～4 的纵向偏移依次为 560、420、280、140、0。[命中判定](../engine/crates/rfvp/src/sakura_rewind.rs)从脚本绘制例程定位行偏移表，先由坐标确定行，再查滚动槽和语音编号。悬停喇叭或头像时跳过正文高亮，悬停正文时跳过语音高亮。无语音和行间空隙不触发回跳。
- **对话框功能区**　[功能图标](../engine/crates/rfvp/src/rendering/sakura_function.rs)按原始贴图校验值选择图形，在两倍分辨率下抗锯齿绘制。中文标签独立排版，日文版保留英文标签。`prompt1` 到 `prompt12` 依次绘制指针，`prompt13` 到 `prompt22` 保留圆点放大和透明度变化，帧间隔与显示位置由脚本控制。

## 1.30 界面、回跳和脚本兼容

- **标题题字**　按尺寸和校验值识别三个版本的 `title_logo1`。在预乘透明度下重建彩色笔画和白边的轮廓，保留原渐变、光晕与英文小字。只放大上传的贴图，位置和显示范围仍由脚本控制。
- **标题粒子**　[花瓣取样](../engine/crates/rfvp/src/rendering/sakura_petals.rs)识别 `snow911` 的 10 格以及 `particle500`、`particle501` 各自的 5 格。每格为 24 × 24，按 NVSG 裁边偏移还原格子中心。变体编号只改变本图内的取样范围。其他规格沿用原有取图方式。标题 A、B、C 的两层光点分别提交 60 和 1024 个四边形。全通标题 D 的两层落樱分别提交 110 和 150 个。提交数量包含透明或位于画面边缘的粒子。
- **粒子运动**　`PrimSetSnow` 绑定独立的动画层。脚本的 `Snow` 接受负纵向速度，宽高参数为零时按 1280 × 720 逻辑画布初始化和重生，显式宽高照旧。运动更新保留景深变化，以画布中心为基准。回归测试覆盖标题切换、非等比窗口、景深和图集边界。

- **设置页细节**　[帮助说明](../engine/crates/rfvp/src/rendering/sakura_option_help.rs)先校验图像，再根据设置页语言判断共用日文素材的说明文字。保留 HELP 标识和两种 FVP 缩放选项。刻度与单位位于设置页背景，喇叭、静音标记和数字位于按钮图集。每个数字的脚本取样范围为 11 × 15。[确认框](../engine/crates/rfvp/src/rendering/sakura_dialog.rs)保留两侧渐隐，底板中央不透明，动画仍由原来的脚本或界面设置页控制。
- **旋转樱花**　使用主菜单文件名的帧号或鉴赏图集的行号重绘 15 帧。花心相对下划线定位，先清除整段旋转区域和线下残影，再绘制本帧。测试会检查连续帧、下划线及小字位置。
- **标题与图标**　开启英文艺术字时，[标题渲染](../engine/crates/rfvp/src/rendering/sakura_lettering.rs)根据每帧字形的位置和大小，用引擎自带的 MS PMincho 在 1440p 重绘英文，保留原图的光晕、樱花和下划线。字形分割失败时沿用原图中的英文。启用缺字回退时，标题下方的小字优先使用能覆盖整行的字体。[设置图标](../engine/crates/rfvp/src/rendering/sakura_symbols.rs)在上传图集时重绘，原脚本的按钮坐标和命中判定保持不变。
- **界面**　[界面设置](../engine/crates/rfvp/src/rendering/sakura_interface.rs)写入各版本数据目录的 `interface.txt`。界面字体和字号可分别跟随正文。独立字号为 70%～150%，每次调整 5%。[存读档和鉴赏](../engine/crates/rfvp/src/rendering/sakura_menus.rs)按图集名称、尺寸和像素校验值识别，重画上传副本中的操作文字。未识别的替换图保留原样。存档内容、锁定条件和 Esc 菜单不变。
- **固定图文**　[固定样式渲染](../engine/crates/rfvp/src/rendering/sakura_fixed.rs)从原图提取侧栏英文和存档栏标题的轮廓，按原位置重绘。数字和曲名分别使用引擎内置的 MS PGothic 和 MS PMincho，独立于界面字体、字号及回退设置。三张列表按显示顺序映射到 69 个曲目编号，播放栏按文件编号取名。头像、立绘预览和 CG 缩略图从本机原图逐格重采样，在预乘透明度下处理边缘。脚本坐标、点击范围和原图尺寸保持不变。
- **窗口**　[窗口适配](../engine/crates/rfvp/src/window_fit.rs)按显示器工作区、标题栏和边框计算窗口大小。F6 退出全屏或最大化，按 1280×720 的上限等比复位并居中。F11 保留原窗口位置和大小。黑边不接收点击或滚轮，跨到黑边松开鼠标会解除按下状态。
- **脚本**　[指令定位](../engine/crates/rfvp/src/script/sakura_layout.rs)在普通脚本上解析对白、LOG、存档返回点、字体菜单和镜头调用。LOG 定位失败时仍可使用已核验的 F7 快照。对白捕获位置不明确时停用回跳。镜头或字体指令校验失败时报告 E208。仍会核对基础脚本版本和配套汉化资源。
- **回跳**　[后台压缩](../engine/crates/rfvp/src/sakura_rewind.rs)允许直接恢复尚未压缩的快照。队列满时同步压缩，存档时按顺序完成待处理快照。恢复前过滤不属于目标行的语音。手动档、存读档页的八个轮换自动档 361～368、继续页的快速档 902 和退出自动档 905 各有独立索引，共用本地历史存储。Steam 云只同步剧情存档和全局进度。

### 第三方 HCB

[兼容解析](../engine/crates/rfvp/src/sakura_compat.rs)读取可选的 `Sakura.hcb.rfvp-rewind.json`，最多 16 KiB。支持 `rfvp-rewind/1`～`rfvp-rewind/3`。第三版普通脚本用 `plain`，回跳脚本用 `hcb`。[版本表](../engine/crates/rfvp/src/rewind-games.json)供兼容说明工具使用，播放器只采用编译时内置的版本表。日文和萌译 v0.1.8 共用普通 HCB，另有萌译 v0.2.0、Steam 基础版和官方补丁版。

说明缺失或核对失败时，继续检查追加代码和已知旧版。旧版两处历史写入只覆盖 5 字节，后面的 3 字节仍是原指令。生成说明时应记录实际覆盖长度。只在内存中移除追加区和还原指令，完整 SHA-256 必须与支持的普通脚本一致。不会执行第三方回跳代码或改写磁盘上的脚本。无法验证时报告 E207。

### 启动前检查

在启动器所在目录运行 `./Sakura1440-CN.exe --check`，日文版和 Steam 版分别换成 `Sakura1440-JP.exe`、`Sakura1440-Steam.exe`。可用 `--project-dir` 指定游戏目录。检查读取脚本、汉化文件和资源包索引，通过自动删除的临时文件测试写入权限。不会打开游戏窗口、播放音频或导入 Steam 存档。索引检查不覆盖每一张图片或每段影片的内容。

成功返回 0，失败返回非零。日志在启动器旁的同名 `.launch.log`，写入失败时尝试 `%TEMP%\Sakura1440`。E201～E203 检查脚本和入口是否配套，E214 检查 Steam 启动参数，E301～E302 检查资源文件，E401～E403 检查数据和存档目录权限。

## 1.27 Steam 官中

运行 `python tools/build.py --edition STEAM`。官中和萌译使用同一份引擎，依据启动器名称选择版本，见[脚本识别、云存档和计时](steam-cn.md)。日文版继续应用独立差异文件。

## 修改入口

| 功能 | 文件 |
| --- | --- |
| 版本识别、游戏文件定位、CG 镜头脚本、汉化资源加载 | [sakura_patch.rs](../engine/crates/rfvp/src/sakura_patch.rs) |
| 渲染尺寸、原图读取、渲染与存档衔接 | [app.rs](../engine/crates/rfvp/src/app.rs)、[texture.rs](../engine/crates/rfvp/src/subsystem/resources/texture.rs) |
| CG 遮罩淡入淡出 | [gpu_mask_wipe.rs](../engine/crates/rfvp/src/rendering/gpu_mask_wipe.rs)、[gpu_mask_wipe.wgsl](../engine/crates/rfvp/src/rendering/gpu_mask_wipe.wgsl) |
| OP 中文字幕、ASS 位图合成 | [sakura_subtitles.rs](../engine/crates/rfvp/src/subsystem/resources/videoplayer/sakura_subtitles.rs)、[sakura_op_ass.c](../tools/sakura_op_ass.c) |
| 字体选择、字形排版与字体栏宽度 | [text_manager.rs](../engine/crates/rfvp/src/subsystem/resources/text_manager.rs)、[text.rs](../engine/crates/rfvp/src/subsystem/components/syscalls/text.rs) |
| 存档、读档和历史回跳 | [save_manager.rs](../engine/crates/rfvp/src/subsystem/resources/save_manager.rs)、[vm_runner.rs](../engine/crates/rfvp/src/vm_runner.rs)、[sakura_jump_delta.rs](../engine/crates/rfvp/src/sakura_jump_delta.rs) |

先修改 `engine/` 下的文件。如果公共改动与日文版差异落在同一段代码，一并更新差异文件。发布前，分别验证三种入口能启动并显示标题画面。

## 构建

准备 Git、Python 3.10 或更新版本、Rust 和 LLVM-MinGW。在 Windows PowerShell 中将 LLVM-MinGW 的 `bin` 放入 `PATH`，确认 `x86_64-w64-mingw32-gcc` 和 `x86_64-w64-mingw32-windres` 可用。1.31 使用 Rust 1.100.1、`x86_64-pc-windows-gnu` 和 LLVM-MinGW 20261117 MSVCRT。

[SAKURA_VERSION](../engine/crates/rfvp/SAKURA_VERSION) 统一控制 ZIP 名称、Windows 文件版本、`--version` 和启动日志中的补丁版本。更新版本后同步修改三份使用说明的首行。Cargo.toml 中保留 RFVP 上游版本。

```powershell
rustup target add x86_64-pc-windows-gnu
python .\tools\build.py --edition CN
python .\tools\build.py --edition JP
python .\tools\build.py --edition STEAM
```

脚本从 GitHub 获取固定版本的 RFVP 源码，应用当前仓库的修改，然后运行 Cargo。发行 ZIP 写入 `dist/`。Rust 编译时会将本机源码和依赖路径改写为通用路径。要从已有的上游 ZIP 构建，可传入 `--upstream-archive 路径`。支持 GitHub API zipball 和以完整提交号为目录后缀的源码包。

汉化版还使用同一套 LLVM-MinGW 的 `i686-w64-mingw32-gcc` 构建字幕辅助程序。它在播放 OP 时调用用户原汉化安装自带的 32 位 libass 和 ASS 字幕。字幕按影片的播放时间绘制，并与影片一起缩放。[libass](https://github.com/libass/libass)

主补丁构建不需要游戏文件。另行构建可选包时，安装 NumPy 后运行 [build_op.py](../tools/build_op.py)，传入 `--edition Steam` 或 `--edition JP-CN`、`--movie 原片目录` 及 `--hd 高清片目录`。脚本仅接受清单匹配的两组本地 WMV 和 MP4，每组按 01、02 命名。可选包只写出对应版别的两份差分和安装说明。构建后应在独立目录还原两支影片并核对完整 SHA-256。

要在编辑器中查看完整工程，可先展开源码，再从 `build/source-<版别>/` 打开 Cargo 工作区。

```powershell
python .\tools\build.py --edition CN --prepare-only
python .\tools\build.py --edition JP --prepare-only
```

## 验证

用解压出的启动器分别对日文原版、萌译两版和 Steam 两版执行 `--check`。在独立测试目录确认标题画面、界面设置、首张 CG 的自动缩放、手动缩放、LOG 回跳和重新启动后读档。汉化版再检查字体切换及读档后立即手动存档。反馈问题时请附补丁版别、游戏版本和复现操作。

1.23 使用 RFVP 引擎记录当前对白的 VM、镜头、渐变和历史状态。LOG 只索引已经结束的对白，最近完成的一行为第 0 项。快进经过的对白也在输入或清理阶段捕获。相邻快照共享内容相同的压缩块，会话内共用 32 MiB 预算。引擎兼容读取含 RWH1 或 RWH2 历史块的旧存档，重新启动并读档后可从 LOG 或 F7 继续回跳。已有旧档从读档后的对白开始积累历史。实现见 [sakura_rewind.rs](../engine/crates/rfvp/src/sakura_rewind.rs)，设计参考[上游 1.10 引擎回跳](https://github.com/NovaJack-debug/fvp-text-jump/blob/1.10/docs/engine-rewind.md)。旧版 1.05 字节码保留在历史地址，供旧存档恢复执行。[对应源码](https://github.com/NovaJack-debug/fvp-text-jump/tree/acad8400d531d0e00298e0f4d4c9a95c81a4d468)

1.23 在游戏窗口按 F7 可浏览本次游玩的快照，最新对白排在最前。超过 32 条时按页显示，可用鼠标或方向键选择，按 Esc 取消。F7 可以访问仍在内存预算内、已经滚出游戏 LOG 的快照。


## 存档的共享历史

每个版本数据目录下的 `rewind-history/` 独立管理 256 MiB 磁盘预算。保存手动档、快速档或自动档时，引擎先写普通剧情存档，再将压缩块按 SHA-256 存为 `.blk`。槽位索引 `NNN.idx` 记录剧情存档摘要、对白标签、顺序和块引用。重启后，读档时校验索引与剧情存档是否匹配，并验证引用块的摘要。缺少或损坏的历史只影响回跳。

写入和回收使用目录级独占文件锁。块和索引通过同目录临时文件替换。覆盖或删除槽位后，引擎回收失去引用的块。索引和压缩块的文件长度总和超过预算时，按写入时间从早到晚移除槽位历史，其他槽位仍引用的块会保留。手动复制存档或迁移到新电脑时，应整组复制同版本的 `save/` 和 `rewind-history/`。[共享存储实现](../engine/crates/rfvp/src/sakura_rewind_store.rs)

## 文字如何在 1440p 下保持清晰

音量与文本设置、角色单独设置都用 383 × 100 的文字缓冲区，在 383 × 73 的窗口内显示样文。渲染器单独去除这两个预览的负字距和额外放大，按两行容纳的宽度计算字号。静态预览和逐字显示共用布局，脚本保存的字号、字体选择列表和正文排版保持原样。

脚本仍按原来的坐标和字号排版。启动器将文字的目标光栅化倍率设为 2.0。启用高清文字时，文字管理器为每个文本槽计算实际倍率，按放大后的字号从字体轮廓生成字形覆盖图，再绘制到高分辨率 RGBA 纹理。以一个 400 × 60 的文本槽为例，在取满两倍倍率时，纹理为 800 × 120，画面中仍占原来的 400 × 60 个逻辑单位。这样，笔画边缘能用到 1440p 画布上的额外像素，对话框的位置和换行宽度仍由原脚本控制。

上传纹理时，引擎分别传递像素宽高、逻辑显示宽高、原点和光栅化倍率。长 LOG 等文本表面会根据最长边限制倍率，控制 CPU 缓冲和 GPU 纹理的开销。此流程适用于引擎绘制的文字，菜单图片中预先画好的字取决于图片本身的分辨率。[倍率设置](../engine/crates/rfvp/src/app.rs) · [字形与文本表面](../engine/crates/rfvp/src/subsystem/resources/text_manager.rs) · [纹理上传](../engine/crates/rfvp/src/subsystem/resources/motion_manager/mod.rs)

## 立绘鉴赏如何缩放和移动人物

渲染器通过图形槽 2503 中的菜单图集 `a_bus_s1` 识别 BUSTSHOT MODE。进入鉴赏后，只对资源路径以 `graph_bs/` 开头的绘制项追加视图变换。人物各部件先按游戏原有的模型矩阵定位，再统一等比缩放和平移，因此表情和身体能一起移动，菜单与背景保持原位。缩小后能看到多少身体，取决于当前立绘素材实际包含的范围。

滚轮每格将倍率乘以 1.18，反向滚动使用其倒数，范围为 12.5%～400%。设指针位置为 p，原平移量为 t，新旧倍率之比为 r，则新平移量为 `p + (t − p) × r`。这一步让指针指着的人物细节在缩放前后停留在同一点。中键拖动则把相邻两次指针坐标之差加到平移量上。Home 恢复原构图，离开鉴赏时清空变换，窗口失焦或指针离开时结束拖动。[输入与矩阵计算](../engine/crates/rfvp/src/rendering/portrait_view.rs) · [鉴赏识别与绘制入口](../engine/crates/rfvp/src/rendering/gpu_prim.rs)

## 1.24 正文与立绘旋转

### 字形与排版

[text_manager.rs](../engine/crates/rfvp/src/subsystem/resources/text_manager.rs) 保留脚本的逻辑字号计算字符推进、折行和行高。在两倍分辨率栅格化时，对字号至少为 26 且有描边的主文字增加 min(字号 × 9%, 3) 个逻辑像素。绘制起点向左上各补偿增量的一半。注音和小字号菜单保持原尺寸。

带描边的浅色字形先以半透明黑色绘制偏移遮罩，再叠加脚本的阴影、彩色描边和正文。暗边在原描边之外约半个逻辑像素，右下方约一个逻辑像素。逐字显示的裁剪范围同步扩展，以免切掉阴影。

### 旋转中心

[portrait_view.rs](../engine/crates/rfvp/src/rendering/portrait_view.rs) 仅在官方立绘鉴赏内处理 Q / E。窗口坐标先映射到游戏画面。设指针为 p、当前平移为 t、单次旋转为 R，则更新后的平移为 `p + R × (t − p)`。原先位于指针下的点保持不动。屏幕 Y 轴向下，E 增加 5°，Q 减少 5°。按 72 步取模，从整数步数计算角度。

人物各部件使用同一个 `平移 × 旋转 × 缩放 × 原模型` 矩阵。背景与菜单保留原矩阵。Home 和鉴赏模式切换会清空变换。测试 portrait_view_rotation 覆盖已有平移和缩放时的定点旋转、反转、背景隔离与复位。

### Windows 游戏图标

[game_icon.rs](../engine/crates/rfvp/src/game_icon.rs) 从脚本根目录的 Sakura.exe 提取第一组大小图标。窗口显示前先用 WM_SETICON 设置窗口图标，再由 Explorer 使用窗口属性中的原版图标路径、当前启动器命令和版本专属 AppUserModelID。日文和汉化启动器分别分组。图标句柄随窗口保留，原版程序缺失时使用默认图标。补丁不会启动或改写原版 EXE。


## 1.25 系统字体菜单

[system_faces.rs](../engine/crates/rfvp/src/subsystem/resources/system_faces.rs) 读取 Windows Fonts 目录、当前用户的 Microsoft/Windows/Fonts 目录和 HKLM、HKCU 字体注册项。字体扫描在播放器内完成，无需启动 PowerShell 或 Python。读取 OpenType 名称表，优先采用排印字族名。按字族名去重，用 OS/2 表中的字重与 400 的距离排序，斜体另加 1000。TTC 的每个字面使用原文件和集合索引，不单独导出字体。扫描时只保留新增候选的元数据，实际渲染时再载入并缓存。

[文字管理器](../engine/crates/rfvp/src/subsystem/resources/text_manager.rs) 保留游戏私有字体和中文版原有候选的编号，然后追加新字族。读取全局设置后按名称匹配，避免新增字体导致原有选择跟着序号移动。日文版保留 MS Gothic 默认值。字体名称按文本框可用宽度调整字号和间距。可见字符没有字形或轮廓时逐字回退，保留空白字符。游戏内菜单按字族而非字体文件计数，实际数量取决于本机安装情况。

### 正文间距与 Ctrl 快进语音

text_manager.rs 根据文本框宽高、字号和脚本字距识别普通正文（851×150）、大段叙述（830×360）和 LOG（800×120）。将额外字距由 −5 或 −4 调整为 0，测量、换行、注音底字和逐字显示采用相同排版。末行超出高度时，本页字号按 2 像素递减，最低为正文 21、LOG 22。原始字号与字距仍写入存档，下一页重新排版。字体菜单和姓名栏不套用此规则。

vm_runner.rs 每帧读取引擎处理过的 Ctrl 键状态，交给 BGM 与 SE 播放器。audio_player/channels.rs 只识别 voice/ 与 voice2/ 的声音资源。按下时停止该类声音，按住期间跳过播放请求，包括恢复快照时的播放。松开后等待下一次播放请求，不补播被跳过的语音。此状态只在运行时生效，音量设置不变。

## 1.26 自适应文字

app.rs 在游戏窗口处理 Alt + 上下方向键、主键盘 0 和 S。sakura_patch.rs 按版本绑定 Chinese、Chinese-v020、Japanese、Steam-CN 或 Steam-CN-118 下的 reading.txt。字号比例和样式独立于存档，读取存档和回跳后根据当前偏好重排。

text_manager.rs 保留 1.25 对正文、长叙述及 LOG 的字距修正，新增 330×99 姓名栏。脚本原始字号参与识别，随后按比例重新测量、排版。长姓名换行或页面超高时按两像素递减，最低为 LOG 22、其余 21。逐字进度按已显示列数比例换算，保留等待点索引。字体选择菜单不参与缩放。

gpu_prim.rs 在文字绘制前按原顺序合成背景与文本框。sprite.wgsl 在宽高各缩至四分之一的亮度纹理上使用 65 ms 时间常数平滑小幅变化。普通字符各自使用中心及四个对角的背景亮度，按 4∶1∶1∶1∶1 加权。注音和特殊组合按脚本揭示单元共用取样点。按线性亮度对比度调节辅助边缘，字形透明度经九点双线性滤波生成平滑阴影。静态纹理裁剪保留滤波空间。

运行 adaptive_gpu 可离屏验证亮暗背景、阴影梯度和同字跨越明暗分界的透光率。运行 adaptive_sakura_layout 前将 SAKURA_LAYOUT_SAVE 指向对应 save 目录，SAKURA_LAYOUT_FONT 指向本机字体文件。

### 注释字号与字体回退

Alt + 上下方向键调整范围扩展为 60% 至 150%，每档 5%。显式注释字号按本页排版字号与脚本原始字号之比缩放，最低 8。测量和绘制同组注释时优先使用能够覆盖整组的字体，找不到时仍可逐字回退。正文因长句缩小时注释同步缩小。测试包含“枪声”上方的“呐喊”、日文字体与中文回退、60% 和 150% 两个边界。
