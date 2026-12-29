# 版本记录

## 0.1.68

- 修复发布后清理打包暂存目录时报错的问题。发布工具与临时下载使用同一 Cargo 工作目录，上传后检查暂存目录已移除。
- Release packaging now stages downloads inside the release tool’s Cargo target directory so cleanup can validate and remove the staging area after upload.

## 0.1.67

- 增加 Rust 构建入口 `cargo latest verify`。同一轮测试和编译共用临时目录，任务结束后自动清理。构建失败时保留上次成功的桌面程序与 MCP。
- 三平台构建及发布任务结束后清理工作目录。正式发布的安装包、增量补丁和签名保留原有下载地址。
- The new Rust build command keeps the latest successful desktop and MCP pair and removes its temporary build files. CI cleans its workspace after upload or failure. Published downloads are unchanged.

## 0.1.66

- 关联文件换用首页的蓝色拉链文件夹图标。应用和桌面快捷方式保留原来的标志。更新沿用现有的默认应用选择。
- Windows 支持 16 至 256 像素的文件图标，macOS 使用独立的文档图标。Linux 通过 MIME 数据库声明图标，显示效果取决于桌面主题。系统缩略图可能优先于图标显示。
- Associated files now use the blue zippered folder from the home screen. The application and desktop shortcuts retain their original logo. Default application choices are preserved. System thumbnails and desktop themes may take precedence.

## 0.1.65

- 安装时创建桌面快捷方式，旧版升级后补齐，已删除的桌面快捷方式不会在每次启动时重建。
- 支持的文件类型使用 SpaceLibre ZIP 的打开命令和品牌图标。Windows 注册 176 个扩展名，点击「支持的格式 → 默认应用」进入系统确认。Linux 安装器提供默认应用选择。macOS 在 Finder 中通过「打开方式」更改默认应用。
- Setup adds a desktop shortcut and advertises supported file types with the SpaceLibre ZIP icon. Existing installations migrate on upgrade. Windows requires confirmation in Default apps. Linux Setup offers XDG defaults. On macOS use Finder’s Open With menu.

## 0.1.64

- Gzip、tar.gz 和 cpio.gz 增加可选的 Zopfli 档（级别 9），以更长的编码时间换取进一步减小文件的机会。默认级别 6。
- 客户端、安装器和官网覆盖 227 个不同主语言代码，中文提供简体与繁体两套，共 228 套。新增目录采用机器翻译，尚未逐种人工校对。语言菜单可按名称或代码搜索。写盘前请确认备份及目标标识。
- GLB 2.0 可提取 JSON、BIN、内嵌图片、Draco 数据及可解码的静态三角网格 OBJ。桌面可旋转和缩放预览。增加 9 个 ZIP 模型包的只读入口，含原有的 3MF、KMZ 别名。官网增加 ISO 写盘条件和风险说明。
- Gzip, tar.gz and cpio.gz offer opt-in Zopfli at level 9. Standard compression remains the default.
- Desktop, setup and website now cover 227 primary language codes across 228 locales. New translations are machine generated and have not all been manually reviewed.
- Extract GLB 2.0 resources and supported static triangle geometry, including Draco and EXT_meshopt samples. Rotate and zoom the local geometry preview. Nine ZIP-based model package profiles include two existing aliases. USB imaging remains experimental and destructive.

## 0.1.63

- 修复从旧版自动升级后缺少 ISO 入口的问题。Windows 和 Linux 安装版首次启动时更新一次桌面入口。保留默认打开方式，便携版不注册菜单。
- Restore ISO integration after an older updater starts the new app. Windows and Linux installed copies refresh shortcuts once. Portable copies and default file associations are unchanged.

## 0.1.62

- 打开 ISO 时识别光盘和混合引导结构。保留浏览、选择解压和测试功能。对检测到支持的磁盘引导结构的单文件 ISO，新增实验性的「写入 U 盘」，需要手动选择设备、确认备份并输入目标标识。写入会破坏目标盘原有数据，取消不能撤销。写完回读校验，不保证固件能启动，也不将普通安装光盘转换为 USB 镜像。
- Open an ISO to browse or extract it. Supported hybrid layouts also offer experimental USB imaging with explicit device confirmation and a full readback of the written bytes. This destroys existing target data even if interrupted. It does not convert optical-only installers or guarantee bootability. Hardware boot tests are pending.

## 0.1.61

- 安装版改用官网实时推送。GitHub 发布稳定版后，官网通过 Webhook 同步，验签完成才通知客户端。取消客户端和官网的定时版本查询，重连时补发当前版本，仍然只下载差异并在空闲时重启。
- Installed apps now subscribe to release events from the official site. The mirror publishes verified GitHub releases after a webhook. Reconnecting restores the current version without scheduled version checks. Signed incremental updates and idle restarts remain enabled.

## 0.1.60

- 安装版默认自动下载并校验差异，任务空闲后重启。相邻版本优先使用签名二进制差分补丁，可断点续传。单击右下角版本号开启并检查，右键关闭。0.1.58 和 0.1.59 仍需点击最后一次升级。
- Installed desktops automatically download changes and restart when idle. Signed binary patches support resume. Click the version to enable and check, or right-click to disable. Versions 0.1.58 and 0.1.59 still require one click to upgrade.

## 0.1.59

- 桌面程序在构建时生成六个主题的图像，Windows 按需读取系统字体。普通 ZIP 并行压缩时，选择原样存储的文件直接流式写入，减少整文件缓存。保留原有格式和 32 种界面语言。
- Smaller desktop builds with pre-rendered theme artwork and demand-paged Windows system fonts. Parallel ZIP creation streams stored entries directly to the output. The supported formats and language list are unchanged.

## 0.1.58

- 安装版只在后台检查版本。发现新版时右下角出现带有呼吸灯的「点击升级」，点击后下载发生变化的数据块。校验通过后等待空闲，自动重新启动。旧版首次过渡至本版仍按旧规则下载完整便携包。
- 独立 Rust 安装启动器替代重复打包的桌面程序。中日韩备用字体按界面字符裁剪，保留全部 32 种界面语言。系统缺少所需字体时，部分文件名的罕用字可能无法显示。
- The installed desktop checks for releases automatically. Click the pulsing version prompt to download changed blocks, verify the package and restart when idle. Older updaters still need one full portable download. All 32 interface languages remain available.

## 0.1.57

- 桌面应用从 4 种界面语言扩展至与官网相同的 32 种。首次打开根据系统首选语言匹配，已保存的选择会保留。点击右上角的语言名称即可切换。
- 安装确认、右键压缩命令、进度、错误和格式提示使用桌面语言。随应用附带 Noto 字体，调整长按钮与阿拉伯语、希伯来语、波斯语和乌尔都语的首页阅读顺序。系统对话框仍由操作系统本地化。
- Desktop and setup now support the same 32 languages as the download site. Select your language in the upper right. The desktop remembers it across launches and updates.

## 0.1.56

- 自动更新优先从 [官网](https://zip.spacelibre.cn/) 获取已签名版本。官网网络不可用时转到 GitHub，签名或内容校验失败立即停止。
- 官网新增孟加拉语、乌尔都语、希腊语等八种翻译，现支持 32 种网页语言。修正从右向左语言的日期顺序，安装版和便携版使用独立的版本下载地址。

## 0.1.55

- 新增 Windows x64、Linux x64、macOS 通用版离线安装包和右键 ZIP。安装后自动启动，空闲时自动更新并重新打开。便携版不自动更新。
- 安装包和便携包均移除应用源码、源码压缩包及 .crate，保留许可、版本、使用说明、MCP 和 Skill。源码独立发布。
- 新增 [多语言官网](https://zip.spacelibre.cn/)，通过已认证的 GitHub Webhook 同步正式版本。下载文件核对 SHA-256 和 Ed25519 签名。桌面更新在 GitHub 无法访问时可使用官网。



## 0.1.54

本次构建已取消，未作为正式版本发布。以下开发变更并入 0.1.55。

- 新增 Windows x64、Linux x64 和 macOS 通用版离线安装包，保留三份便携包。安装版按当前用户安装，完成后自动打开。
- 安装版启动时和运行期间每六小时检查 GitHub 正式版。核对版本、平台、长度和 SHA-256，等待任务和草稿结束后自动切换并重启。点击右下角版本号可关闭更新。
- 增加文件和文件夹右键压缩到 ZIP，重名自动编号。支持 Windows 资源管理器经典菜单、Dolphin、Nautilus 脚本和 Finder 服务入口。

## 0.1.53

- Compact Pro 支持写入多层文件夹和空目录。新增可选的资源分支配对，同目录下的非空同名文件可以合并为单条记录。默认仍将 .rsrc 保存为普通文件。
- 四语桌面、MCP 与 Skill 已同步。新增独立读取、分卷、选择提取、路径、分支校验和异常目录计数测试。

## 0.1.52

- 增加与 360 压缩的普通 ZIP 同机复测，公开四组输入的耗时、体积、主进程工作集和逐轮原始数据。
- 新增 Compact Pro 单卷 RLE8182 读写与 LZH 解码。可读目录、资源分支和仅含数据分支的 MacBinary 封装。写入限单层数据文件，支持数字分片。
- 通过 6 份外部样本和独立读取器双向核对，另有 1 份含回车文件名的样本明确拒绝。校验目录及双分支 CRC32，同步桌面四语、MCP 和 Skill。

## 0.1.51

- 新增 GitHub Releases 自动发布。Windows x64、Linux x64、macOS 通用版随同版本的 SHA-256 校验清单提供下载。
- MacBinary III 和 BinHex 4.0 支持写入显式选择的同名非空 .rsrc 资源分支。保留单文件行为，拒绝不匹配的输入和无法区分的空资源分支。
- 增加独立读取器逐分支比对、边界长度、选择提取和分卷回归。同步四语提示、MCP 和 Skill，格式数量不变。

## 0.1.50

- 修复 Windows 解压临时目录被短时占用时的改名失败，限次等待且支持取消。Windows、Linux 和 macOS 在最终移动时禁止替换已有目标。
- 区分准备目录、创建子目录、新建文件、写入和最终移动错误，覆盖串行和并行解压。同步四语错误提示、MCP 错误结构和 Skill。

## 0.1.49

- 新增原生 Rust AppleSingle 读写和 AppleDouble 资源分支读写。显式配对 .rsrc，保留零长度分支，拒绝重复编号、重叠、越界和非法名称。
- 添加 CiderPress II 样本及独立读取验收，同步四语桌面提示、MCP 和 Skill。两种封装均不压缩数据，不恢复 Finder 属性。

## 0.1.48

- 新增 RPM v4 无签名、无安装脚本的 noarch 数据包创建。支持普通 CPIO 和 Gzip，安装路径限定到按内容生成的独立目录，自己的包校验头部和载荷摘要。源码包继续只读。
- 完成 libarchive 双向交叉检查和损坏、选择提取、分卷测试。同步依赖源码清单、四语界面、MCP、Skill 和 Linux rpm 查询验收。

## 0.1.47

- 新增原生 Rust 非固实 ACE 1.0 写入、LZ77 压缩和存储回退。读取时检查头长度、CRC 和数据边界。支持 ASCII 路径和目录，压缩上限为单文件 16 MiB，归档上限 256 MiB。
- 用 acefile 0.6.14 核对四档各 26 个文件，补充外部 ACE 样本、码表排序、分片、损坏和路径测试，同步桌面四语、MCP 和 Skill。

## 0.1.46

- 新增原生 Rust DMS 写入，按容量创建 OFS 双密度或高密度数据盘，逐轨比较 NOCOMP、SIMPLE、QUICK、MEDIUM 和 DEEP。读取时提前报告损坏的磁道，支持无后缀探测。
- xDMS 1.3.2 互读 10 个自写文件，固定四份外部样本的原始磁道散列。保持 HEAVY1、HEAVY2 只读。同步四语界面、MCP、Skill 和 Linux 互读测试。

## 0.1.45

- 原生 Rust 写入标准双密度 OFS ADF 和 4 MiB 无分区 FFS HDF 数据盘，支持多级目录、同桶文件名、跨扩展块和多页空闲块位图。与 amitools 0.8.1 双向逐字节核对。
- 补充 DOS0、DOS5、RDB 及 1024 字节分区样本读取和损坏测试。同步四语界面、MCP 和 Skill，说明 FFS 数据无校验码及平面镜像长度检测限制。

## 0.1.44

- 实现 Commodore Lynx 的 Rust 目录解析、按块读取与无压缩写入，支持 PRG、SEQ、USR。读取 REL、DEL，拒绝超出文件边界的声明长度和危险路径。
- 用 cbmconvert 2.1.7 双向核对 11 个文件，用 unarc-rs 交叉检查 128 项目录和两份外部样本。同步四语界面、MCP、Skill 和 Linux 互读测试。

## 0.1.43

- 修复 Atari Pack-Ice 反向复制偏移导致的静默数据错误。建议重新解压此前提取的 .pi9 文件。三份外部样本现与 Ancient 2.3.0 还原结果逐字节相同。
- 新增原生 Rust ICE! 压缩、字组解码与图片位平面还原。写入限一个 32 MiB 以内的非空文件，不可表示的连续字面量会明确报错。同步四语界面、MCP 和 Skill。

## 0.1.42

- DOS ICE 新增单文件 LH1 压缩和流式解压。原文上限 256 MiB。格式不含文件名和校验码。99 个读取选项中 91 个可创建。
- 与 TeleDisk 2.x 复用滑动窗口、跨块哈希搜索与自适应编码。验证外部样本、独立解码、分块边界、损坏、取消、分片与 TD0 回归，更新四语桌面、MCP 和 Skill。

## 0.1.41

- 新增 Hyper 0x25 的 ST 存储与 HP 压缩写入，Rust 解码器限制位流读取、短语引用和展开长度。创建限单层 ASCII 8.3 文件。99 个读取选项中 90 个可创建。
- 交叉检查原始 HP、混合 ST/HP 样本和损坏样本。独立读取器核对 116 个文件及满表保留测试。同步四语桌面、MCP、Skill 和能力表。

## 0.1.40

- SQZ 支持存储、方法 1 压缩和解压。固定单层 ASCII 8.3 写入，超过 16 MiB 或压缩后未变小的成员原样存储。保留方法 2–4 读取。99 个读取选项中 89 个可创建。
- 逐项检查文件头加和、大小、路径、结束记录与文件 CRC。方法 1 加入块符号数量验证，注释块改为迭代跳过。补充独立解码、四档外部样本、存储样本、损坏、取消和分片测试，更新四语桌面、MCP 与 Skill。

## 0.1.39

- 新增 Rust UC2 Ultra 方法 3 写入与有界解码，校验首尾头、目录与每个解压文件的 UC2 校验值。支持单层大写 ASCII 8.3 文件创建和数字分片。可创建选项增至 88 个，读取选项仍为 99 个。
- 加入四种外部预设、独立解码、双向互读、非法路径、错误引用、数据损坏和缺卷测试。未开放 Turbo、损坏保护区、修订历史、长名标签和原生多卷。

## 0.1.38

- 加严 DOS JAR 1.02 读取。检查固实块、目录包标记、边界和尾部，支持无后缀识别。每个文件的独立压缩大小显示为未知。
- 验证十份外部 .j 样本，覆盖四种预设、二进制变换及跨块选取。同步桌面四语提示、MCP 和 Skill。DOS JAR 仍只读。

## 0.1.37

- HA 增加 Rust HSC 压缩与解压。最高级别对 4 MiB 以内的文件比较 CPY、ASC 和 HSC 长度。桌面和 MCP 可指定 HSC，每个非空文件最多 16 MiB。
- HSC 解码按声明长度限制输出，检查结束标记、输入尾部、取消和 CRC。加入 HA 0.999 外部样本、原工具互读、损坏和缺卷测试。HA 仍计一个格式。

## 0.1.36

- HA 新增 CPY 存储、ASC 压缩与目录写入。实现 Rust 自适应算术编码、31,200 字节滑动窗口和匹配搜索。单文件超过 16 MiB 时流式存储。99 个读取选项中 87 个可创建。
- 用 HA 0.999 互读验证。修复旧 ASC 读取路径在部分长匹配序列中出现的解码偏差，为 ASC 输出与输入末尾补位设置上限。保留 HSC 只读，拒绝特殊文件。同步四语桌面、MCP 和 Skill。

## 0.1.35

- 修复 0.1.34 的 Linux 互读测试发现的 Amiga LZX 目录冲突。非空目录由成员路径表示，避免 unar 先创建同名空文件。将最后一个有数据的文件放在末尾，兼容等待下一段数据才输出空文件的读取器。
- 加入嵌套目录及末尾空文件的回归用例。仅含空文件的包与空目录标记仍有跨工具差异，桌面、MCP、Skill 和文档已注明范围。

## 0.1.34

- 新增 Amiga LZX 模式 0 存储、模式 2 压缩写入。每 256 KiB 重新查找匹配，跨块保留编码树。单个文件压缩后没有变小时改为原样存储。99 个读取选项中 86 个可创建。
- 支持 Latin-1 路径、空目录、数字分片和已验证的合并流读取。检测记录头、数据 CRC、截断、首块长度、越界路径和解码配额。同步四语桌面、MCP、Skill 及开源依赖清单。

## 0.1.33

- ATR 支持写入 Atari DOS 2.0S、2.5、2.0D 无压缩数据盘。可自动选择能容纳全部文件的最小镜像，也可指定盘型。最多 64 个单层文件，名称限大写 ASCII 8.3、数字和下划线。99 个读取选项中 85 个可创建。
- 标准盘型检查扇区链、目录记录、分配位图和路径。测试覆盖三份 atari-tools 样本重建、独立解码、容量边界、空文件、数字分片及失败清理。桌面四语选项、MCP 和 Skill 同步。

## 0.1.32

- 新增 Commodore 1541 标准 35 磁道 D64 数据盘写入，支持 PRG、SEQ、USR。按块分配数据并生成目录扇区和空闲块位图。镜像本身无压缩。99 个读取选项中 84 个可创建。
- 读取时检查块位图、交叉占用、循环链、越界地址和扇区错误。测试包含完整 144 项目录、664 个数据块、外部镜像、空文件和数字分片。四语桌面提示、MCP 和 Skill 同步。

## 0.1.31

- T64 新增 C64S 1.1 无压缩磁带镜像写入，最多 63 个符合名称和地址要求的 PRG 文件。支持按条目提取和数字分片。99 个读取选项中 83 个可创建。
- 按目录偏移和加载地址验证数据范围，支持已验证的 CONV64 错误结束地址样本。拒绝重叠、截断、路径分隔符和不支持的快照记录。桌面四语提示、MCP 和 Skill 同步。

## 0.1.30

- 新增独立 SQ 文件写入，支持 RLE90、静态 Huffman、16 位累加校验和数字分片。创建仅接受一个不超过 256 MiB 的 ASCII 8.3 文件。99 个读取选项中 82 个可创建。
- 改用 Rust 分块读取 SQ，校验树结构、结束符、展开上限和 NSQ 时间戳。已验证一种 SQ2 文件头的只读兼容性。SQ 与 ARC 共用编码器，码长超过 16 位时重新平衡权重。桌面四语提示、MCP 和 Skill 同步。

## 0.1.29

- ZOO 新增 2.10 格式写入，支持存储、LZD 和 LH5。逐文件比较编码结果，记录目录与数据 CRC，支持数字分片。验证跨字典重置、大小边界、选择提取、缺卷和异常目录链。
- 与 ARC 共享 ASCII 8.3 文件名检查、DOS 时间和位流输出。桌面四种语言、MCP 和 Skill 同步。99 个读取选项中 81 个可创建。

## 0.1.28

- ARC 从只读扩展为读写。Rust 写入器支持方法 2、3、4、8、9，按级别逐文件选择最小候选，记录 CRC-16/ARC。覆盖五份外部样本和五种方法的独立解码。
- 桌面四种语言与 MCP、Skill 标明创建限制。仅写单层 ASCII 8.3 文件，每个最多 256 MiB。支持数字分片。未增加基础格式或组合计数，99 个读取选项中 80 个可创建。

## 0.1.27

- 新增 CPCEMU 标准 DSK 和扩展 EDSK 的 FAT12 镜像读写，两种布局合计一项。创建 720 KiB 双面数据盘，按扇区编号还原交错磁道。容器不压缩数据。
- 支持读取部分 Amstrad CPC AMSDOS Data 和 Spectrum +3DOS 单面数据盘。保留可识别的程序头，无头文件按 128 字节记录保留填充。只接受用户区 0。拒绝重复分配、目录越界、错误状态扇区和缺失磁道。

## 0.1.26

- 为 TD0 增加 TeleDisk 2.x 高级压缩读写。Rust 实现 LZSS 与自适应 Huffman，支持按需解码、输出上限和截断拒绝。四种语言的桌面界面及 MCP 提供四档写入，默认仍为普通 TD。
- 独立样本对比普通 TD0、高级 TD0 和 CQM 的全部扇区。另用独立库读取四档 FAT12 镜像，验证数字分卷、缺卷、损坏及路径安全。1.x LZW 和原生多盘集仍待验证。格式数量不变。

## 0.1.25

- 新增普通 TeleDisk TD0 和 CopyQM CQM 的 FAT12 读写。创建 720 KiB 数据盘，TD0 按扇区选择原始数据或双字节重复，CQM 使用游程编码。高级压缩 TD0、缺失或损坏扇区以及省略柱面的 CQM 不在本版范围。

## 0.1.24

- 支持单盘 D88 的 FAT12 读写。写入 720 KiB 2DD 数据盘，读取两种磁道表，按扇区编号重排交错数据。拒绝缺失、重复、错误及删除标记的扇区。镜像不使用压缩。

## 0.1.23

- ZPAQ 日志支持列出历史、按版本浏览、测试和提取。默认最新，指定版本时会完整校验日志。桌面和 MCP 共用版本号，首版为 1。
- 修正同一秒内连续追加多次备份时的重复时间戳。按上一版递增 UTC 秒，密集备份的时间可能短暂领先系统时钟。

## 0.1.22

- 新增 BinHex 4.0（HQX）单文件编码与解码。提取数据分支和资源分支，分别校验头部及两份内容。

## 0.1.21

- 新增 MacBinary 封装读取、MacBinary III 单文件写入，以及 .sit.bin 中经典 StuffIt、SIT5 的直接读取。单独打开 MacBinary 时资源分支另存为 .rsrc。

## 0.1.20

- 经典 StuffIt 增加 RLE90 读写，按实际大小选择存储、RLE90 或 Huffman。增加连续布局的 SIT5 Arsenic 读取。

## 0.1.19

- 增加 ZPAQ 日志归档最新快照恢复及增量写入，校验数据块、片段散列、索引引用和事务边界。新增上游 LZ77 子集的安全解码。

## 0.1.18

- PNA 增加原生分卷读写，可从任意卷打开。普通归档和固实归档均可选择原生分卷或通用数字分片。

## 0.1.17

- 修复 Windows 主机交叉检查非 Windows 目标时误编译图标资源的问题。macOS 同包提供 Intel 和 Apple Silicon 架构。收录 0.1.16 与 360 压缩的同机测试数据。

## 0.1.16

- FAT12 软盘镜像增加写入。支持带 FAT12 文件系统的 Atari MSA 和 ImageDisk IMD 读写，拒绝不完整的磁道和报告数据错误的扇区。

## 0.1.15

- 新增经典 StuffIt 存储与 Huffman 写入，支持经典归档及部分 StuffIt 5 归档读取。将非空资源分支另存为 .rsrc 文件。

## 0.1.14

- 增加标准 ZPAQ 流式读写，覆盖指定单 CM 模型和无模型存储块。日志归档、其他模型和后处理程序暂不支持。

## 0.1.13

- PNA 增加固实 Deflate 写入和四种固实数据流读取。桌面端与 MCP 均可选固实模式，并可选择性提取或数字分片。格式计数不变。

## 0.1.12

- 新增 PNA 0.0 普通文件与目录的 Rust 读写。写入 Deflate，可读取 Store、Deflate、Zstandard、XZ，检查分块 CRC32。支持通用数字分片，不支持原生跨卷、固实、链接或加密 PNA。

## 0.1.11

- 新增独立的 Rust stdio MCP 服务，支持格式查询、目录分页、完整性测试、压缩分卷与选择性提取。默认只读，限定工作目录。
- 随三平台构建提供 spacelibre-zip Skill 和接入说明，增加真实进程协议与文件往返测试。

## 0.1.10

- 新增 LZOP、LZF、LZFSE、Bzip3 单文件压缩流以及 8 个 TAR、CPIO 组合。四个编码器都支持数字分卷。
- 增加压缩块大小、内容截断和独立 Bzip3 样本检查。Linux 验证加入 lzop 命令行互读。
- 新增[读写矩阵](docs/formats.tsv)、[开源库来源和许可](docs/codec-sources.tsv)、[候选项目检索记录](docs/README.md)。版本测试核对格式注册表和文档。

## 0.1.9

- ZIP 采用有限并发、分区抽样和按原始顺序写入。ESD 复用 LZMS 编码缓冲区。
- 增加 Windows [同机基准测试](benchmarks/README.md)，包含 32 MiB 和 256 MiB 的四组数据及校验方法。

## 0.1.8

- 支持 ZIP64 原生分卷、跨卷偏移转换、自动升级和强制 64 位目录。加入大于 4 GiB 的独立测试。

## 0.1.7

- 支持 SWM 原生资源分卷和 LZMS 固实 ESD 镜像读写。增加 wimlib 互读验证及第三方源码、许可证说明。

## 0.1.6

- 支持数字分片、原生 RAR 分卷和传统 ZIP 分卷。数字分片附卷数、长度与 SHA-256 清单。

## 0.1.5

- 新增 WIM、SquashFS 和 CramFS 文件及目录读写。
