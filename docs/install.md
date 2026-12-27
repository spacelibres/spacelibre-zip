# 快捷安装与增量升级

桌面应用和安装器从 0.1.57 起支持官网的 32 种语言。首次启动自动匹配系统首选语言，找不到支持的语言时使用英语。升级保留原有选择。点击右上角当前语言，在可滚动的列表中选择语言，立即生效。安装版会同步刷新右键压缩命令。文件选择器、系统按钮和底层错误详情可能使用系统语言或英语。阿拉伯语、波斯语、希伯来语和乌尔都语的首页按从右向左方向排列，文件表格与技术参数保持原顺序。

从 [官网](https://zip.spacelibre.cn/) 或 [GitHub Releases](https://github.com/spacelibres/spacelibre-zip/releases/latest) 的同一版本页下载一个 Setup 文件，用该页的 SHA256SUMS.txt 核对文件后运行。安装包已含程序和依赖，无需先下载便携版。确认后安装到当前用户，建立应用入口并自动启动。Windows 未做发行商签名，macOS 采用临时签名，未经公证。遵守设备的安全策略。

| 系统 | 安装步骤 | 快捷压缩入口 |
| --- | --- | --- |
| Windows 10 / 11 x64 | 双击 Setup 的 .exe，之后从开始菜单打开 | 右键单个文件或文件夹，选「压缩到 ZIP · SpaceLibre」。Windows 11 可能在「显示更多选项」内 |
| Linux x64 | 在文件属性中允许执行 Setup 的 .run，运行后从应用菜单打开 | Dolphin 的操作菜单，或 Nautilus 的「脚本 → SpaceLibre ZIP」。依赖桌面环境允许相应扩展 |
| macOS Intel / Apple Silicon | 解压 Setup 的 .app.zip，打开 SpaceLibre ZIP Setup，之后从用户的应用程序目录打开 | Finder 的「服务」或「快速操作」，需要允许对应的 Automator 服务 |

直接压缩使用 ZIP 常规级别，在所选项目旁生成文件，冲突时从 (2) 开始编号。文件夹名保留扩展名。支持多选的文件管理器要求输入位于同一目录。也可用程序参数 `--quick-zip` 后跟文件或文件夹路径。已有 ZIP 也可以作为输入，不会替换原件。

## 更新行为

从 0.1.58 起，安装版在启动和每隔六小时检查一次签名版本信息，不后台下载升级包。没有升级提示时，点击右下角版本号可开关自动检查。发现新版本时出现带有脉动圆点的「点击升级」按钮。点击一次后开始下载，完成后等待空闲再自动重启。便携版保持免安装，不自动更新或注册右键菜单。0.1.57 及更早版本仍使用旧更新器，第一次升级到新机制需要完整便携包。

客户端读取便携 ZIP 首项 `update.map`。发布工具和客户端使用相同的 Rust 内容分块算法，把本机已安装文件的 DEFLATE 块按 SHA-256 匹配。通过 HTTPS Range 请求获取缺失的区间、ZIP 文件头和目录。下载量取决于实际变化，工具链变化或可复用内容过少时可能接近全包。不会下载 Setup，也不在不支持 Range 的情况下静默改用全量。更新时在内存重建 ZIP，并对照签名清单校验，未经验证的索引不能决定本地路径或下载地址。新版本目录中内容完全一致的文件在文件系统允许时使用硬链接，无法复用时重新写入。

优先使用官网，传输失败后尝试固定 GitHub 仓库中同一版本、同一摘要的资源。两条路径都要求内置 Ed25519 公钥验证清单签名，再核对文件 SHA-256、包内 VERSION 和必要文件。验证失败停止切换。签名不能替代 Windows 代码签名或 Apple 公证。安装目录按版本并存。压缩、解压、草稿和密码窗口等结束后再切换，启动新版并关闭旧窗口。普通归档会尝试重新打开，密码不会传给新进程。若下载或校验失败，当前程序继续运行。若系统无法创建新进程，会尝试恢复旧版入口。应用启动后的崩溃不属于该回退范围。

桌面更新不会修改已注册的外部 MCP 服务、工作目录和权限。安装包附带对应版本的 MCP 和 Skill，注册方式见 [MCP 文档](mcp.md)。

## 安装位置和移除

关闭程序后，只移除本应用的入口和需要清理的版本目录。旧版本目录保留以便回退。若外部 MCP 仍使用某个版本，请先保留该目录。

- Windows 使用 `%LOCALAPPDATA%\SpaceLibreZIP\desktop`。入口为当前用户开始菜单中的 SpaceLibre ZIP 快捷方式，以及当前用户 `Software\Classes` 下 `*\shell\SpaceLibreZIP.Compress` 和 `Directory\shell\SpaceLibreZIP.Compress` 两项。
- Linux 使用用户数据目录下的 `SpaceLibreZIP/desktop`。入口为同一数据目录下的 `applications/spacelibre-zip.desktop`、`kio/servicemenus/spacelibre-zip.desktop` 和 `nautilus/scripts/SpaceLibre ZIP`。
- macOS 使用 `~/Library/Application Support/SpaceLibreZIP/desktop`。入口为 `~/Applications/SpaceLibre ZIP.app` 符号链接和 `~/Library/Services/SpaceLibre ZIP.workflow`。
- 应用设置和最近记录保存在独立的用户配置目录。删除安装目录不会移除压缩包或这些设置。

## Verification

The release tool validates a separate Rust bootstrap executable built after platform signing. It pins the desktop and MCP SHA-256 values and contains a single copy of the portable ZIP. Windows and Linux use an executable with an appended payload, SHA-256, length and trailer. macOS keeps the signed universal executable intact and stores the payload in the bundle resources. The desktop reader stages a fixed file list in a fresh directory and checks the VERSION marker before activation.

Run `cargo test --release --locked --bin spacelibre-zip delivery` for local checks. The ignored `download_from_website` and `download_current_release` checks download a public archive into a temporary directory. For `offline_installer`, set SETUP_PACKAGE to the matching .exe, .run or extracted macOS Resources/package.bin and SETUP_PORTABLE to the corresponding portable ZIP. Run `cargo test --release --locked --bin spacelibre-zip offline_installer -- --ignored`. These checks do not register the application on the host.
