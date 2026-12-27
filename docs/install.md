# 快捷安装与自动更新

桌面应用和安装器从 0.1.57 起支持官网的 32 种语言。首次启动自动匹配系统首选语言，找不到支持的语言时使用英语。升级保留原有选择。点击右上角当前语言，在可滚动的列表中选择语言，立即生效。安装版会同步刷新右键压缩命令。文件选择器、系统按钮和底层错误详情可能使用系统语言或英语。阿拉伯语、波斯语、希伯来语和乌尔都语的首页按从右向左方向排列，文件表格与技术参数保持原顺序。

从 [官网](https://zip.spacelibre.cn/) 或 [GitHub Releases](https://github.com/spacelibres/spacelibre-zip/releases/latest) 的同一版本页下载一个 Setup 文件，用该页的 SHA256SUMS.txt 核对文件后运行。安装包已含程序和依赖，无需先下载便携版。确认后安装到当前用户，建立应用入口并自动启动。Windows 未做发行商签名，macOS 采用临时签名，未经公证。遵守设备的安全策略。

| 系统 | 安装步骤 | 快捷压缩入口 |
| --- | --- | --- |
| Windows 10 / 11 x64 | 双击 Setup 的 .exe，之后从开始菜单打开 | 右键单个文件或文件夹，选「压缩到 ZIP · SpaceLibre」。Windows 11 可能在「显示更多选项」内 |
| Linux x64 | 在文件属性中允许执行 Setup 的 .run，运行后从应用菜单打开 | Dolphin 的操作菜单，或 Nautilus 的「脚本 → SpaceLibre ZIP」。依赖桌面环境允许相应扩展 |
| macOS Intel / Apple Silicon | 解压 Setup 的 .app.zip，打开 SpaceLibre ZIP Setup，之后从用户的应用程序目录打开 | Finder 的「服务」或「快速操作」，需要允许对应的 Automator 服务 |

直接压缩使用 ZIP 常规级别，在所选项目旁生成文件，冲突时从 (2) 开始编号。文件夹名保留扩展名。支持多选的文件管理器要求输入位于同一目录。也可用程序参数 `--quick-zip` 后跟文件或文件夹路径。已有 ZIP 也可以作为输入，不会替换原件。

## 更新行为

安装版启动时和运行期间每六小时在后台检查官网同步的正式版。点击窗口右下角版本号可切换自动更新。应用退出期间不检查，未安装系统服务、开机启动项或计划任务。便携版不自动更新，不注册右键菜单。旧版便携用户需先运行一次新版 Setup。

更新器经 HTTPS 读取签名清单，只下载版本更高、平台匹配的便携 ZIP。官网网络异常时改从固定的 GitHub 仓库获取。两条路径都要求内置 Ed25519 公钥验证清单签名，再核对文件 SHA-256、包内 VERSION 和必要文件。验证失败停止切换。签名不能替代 Windows 代码签名或 Apple 公证。安装目录按版本并存。压缩、解压、草稿和密码窗口等结束后再切换，启动新版并关闭旧窗口。普通归档会尝试重新打开，密码不会传给新进程。若下载或校验失败，当前程序继续运行。若系统无法创建新进程，会尝试恢复旧版入口。应用启动后的崩溃不属于该回退范围。

桌面更新不会修改已注册的外部 MCP 服务、工作目录和权限。安装包附带对应版本的 MCP 和 Skill，注册方式见 [MCP 文档](mcp.md)。

## 安装位置和移除

关闭程序后，只移除本应用的入口和需要清理的版本目录。旧版本目录保留以便回退。若外部 MCP 仍使用某个版本，请先保留该目录。

- Windows 使用 `%LOCALAPPDATA%\SpaceLibreZIP\desktop`。入口为当前用户开始菜单中的 SpaceLibre ZIP 快捷方式，以及当前用户 `Software\Classes` 下 `*\shell\SpaceLibreZIP.Compress` 和 `Directory\shell\SpaceLibreZIP.Compress` 两项。
- Linux 使用用户数据目录下的 `SpaceLibreZIP/desktop`。入口为同一数据目录下的 `applications/spacelibre-zip.desktop`、`kio/servicemenus/spacelibre-zip.desktop` 和 `nautilus/scripts/SpaceLibre ZIP`。
- macOS 使用 `~/Library/Application Support/SpaceLibreZIP/desktop`。入口为 `~/Applications/SpaceLibre ZIP.app` 符号链接和 `~/Library/Services/SpaceLibre ZIP.workflow`。
- 应用设置和最近记录保存在独立的用户配置目录。删除安装目录不会移除压缩包或这些设置。

## Verification

The release tool builds each offline installer from the matching verified portable ZIP. Windows and Linux use an executable with an appended payload, SHA-256, length and trailer. macOS keeps the signed universal executable intact and stores the payload in the bundle resources. The desktop reader stages a fixed file list in a fresh directory and checks the VERSION marker before activation.

Run `cargo test --release --locked --bin spacelibre-zip delivery` for local checks. The ignored `download_from_website` and `download_current_release` checks download a public archive into a temporary directory. For `offline_installer`, set SETUP_PACKAGE to the matching .exe, .run or extracted macOS Resources/package.bin and SETUP_PORTABLE to the corresponding portable ZIP. Run `cargo test --release --locked --bin spacelibre-zip offline_installer -- --ignored`. These checks do not register the application on the host.
