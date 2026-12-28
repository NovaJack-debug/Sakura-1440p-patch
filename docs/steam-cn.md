# Steam 官中 v1.0.2 适配记录

## Steam 启动与云存档

1.32 支持可选的官中高清 OP 包。将 `OP-1440p60-Steam` 目录放在 `Sakura1440-Steam.exe` 旁，保留官中游戏的 `movie` 目录。两个官中版本共用同一套原片和差分。影片包含原有字幕和特效，生成的 MP4 仅保存在本机。

[安装及恢复原版](usage-steam.txt)。Steam 启动选项把原始命令交给 `--steam-launch`。高清程序校验 AppID 2899760、官中版本和原始 Sakura.exe 路径，保留自身为 Steam 跟踪的游戏进程，不启动第二个引擎。直接双击沿用本地模式。

`sakura_cloud.rs` 在 RfvpStorage 层把全局进度和三位数槽位映射到 Steam Auto-Cloud 的 GameInstall/save/*。读、写、列举、读取存档头、删除均按版本前缀隔离。写入先落在本地数据目录，再在同一卷上重命名。基础版使用 sm102_，官方补丁版使用 sm118_。旧版 sNNN.bin 不参与枚举。rewind 和 rewind-history 仅本地保存。云空间与原游戏共享，跨机前检查剩余容量及同步状态。

运行 steam_cloud_slots 测试可验证迁移、覆盖、删除、原版隔离、版本隔离和已下载存档读取。实机检查 Steam 的 gameprocess_log.txt 和 cloud_log.txt，分别核对高清程序的跟踪记录与退出后的上传结果。

构建时选择 `--edition STEAM`，保留入口名 `Sakura1440-Steam.exe`。以中文引擎为基线。基础版匹配 4,091,289 字节的 Sakura.hcb（CRC32 8f60fb3b）和 334,336 字节的 Sakura.dll（CRC32 28279a4b）。仅读取 DLL 的字符表数据，在 Shift JIS 解码后逐字符转换 1,206 组映射。使用游戏随附的 Noto Sans CJK SC，存档为独立的 Steam-CN 目录。

基础版脚本末端为 0x3e6577。1.31 通过[指令特征](../engine/crates/rfvp/src/script/sakura_layout.rs)分别定位镜头调用、三处字体菜单指令、正文回跳与 LOG 入口，快照保存官中原生地址。官中没有 graph_vish 包，跳过其检查。该入口不加载萌译字典、图片或 ASS 辅助程序。

测试时将 SAKURA_STEAM_TEST 指向独立官中副本，在构建目录运行 cargo test -p rfvp --bin rfvp steam_script_and_camera。游戏更新后需重新核对脚本、映射表和所有入口。

## 官方补丁 v1.18.2

入口沿用 Sakura1440-Steam.exe。脚本为 4,372,452 字节，CRC32 为 53481dd0，代码区截止 0x42afc1。配套 patch.bin 为 1,403,274,909 字节，按索引直接读取 1,780 条资源。进度和历史保存在 Steam-CN-118，与基础版隔离。

官方补丁版与基础版共用定位逻辑，各自从已验证的脚本解析指令边界、跳转目标和全局变量。使用对应版本的 SAKURA_STEAM_TEST 分进程运行脚本测试。界面设置、阅读设置和回跳历史均按版本保留在本机。

ALBUM 下的 BUSTSHOT MODE 检查全局整数 2108。图槽 2503 仍使用 a_bus_s1。已实测滚轮、中键、Q/E 和 Home。影片入口检查布尔值 2122 和 2123。
