# spacelibre ZIP

[![Desktop](https://github.com/spacelibres/spacelibre-zip/actions/workflows/desktop.yml/badge.svg)](https://github.com/spacelibres/spacelibre-zip/actions/workflows/desktop.yml)

面向 Windows、macOS 和 Linux 的原生桌面压缩工具。应用、界面和压缩处理使用 Rust 编写，使用 eframe / egui 绘制界面。使用时无需安装 7-Zip、WinRAR 或 WebView。

**客户端、安装器和官网支持 227 种语言**。按主语言代码统计，简繁中文分列，共 228 套。新增语言采用离线机器译文，尚未全部人工校对。右上角可输入本地名称或语言代码查找。系统文件对话框和底层错误可能仍显示系统语言或英文。

**[桌面快捷方式与文件关联](docs/install.md#桌面快捷方式与默认应用)**　安装版注册支持的文件类型。Windows 选择「支持的格式 → 默认应用」，确认后可双击打开。便携版不改变系统关联。

**[3D 模型与解包](docs/model-support.md)**　拖入 GLB 可预览支持的静态三角网格，拖动旋转，滚轮缩放。点击「查看文件」即可按需提取场景、图片和几何数据。模型不会上传。

**[本地 MCP 服务与 Skill](docs/mcp.md)**　使用独立的 Rust 程序 `spacelibre-zip-mcp` 接入 Codex 等客户端。支持查询格式、浏览、测试、压缩分卷和选择性解压，默认只读。配套 [spacelibre-zip Skill](skills/spacelibre-zip/SKILL.md) 随构建包提供。

Gzip、tar.gz 和 cpio.gz 的最高压缩档使用 Rust Zopfli。文件仍可用标准 Gzip 解压。建议日常使用标准档，Zopfli 更耗时，也不保证每个文件都更小。

## 下载 · Downloads

**[官网下载 / Official downloads](https://zip.spacelibre.cn/)** · **[GitHub 最新版 / Latest release](https://github.com/spacelibres/spacelibre-zip/releases/latest)**　[所有版本 / All versions](https://github.com/spacelibres/spacelibre-zip/releases)

推荐安装版，选择同一版本页的 **Setup**。Windows x64 运行 `.exe`，Linux x64 为 `.run` 添加执行权限后运行，macOS 通用版解压 `.app.zip` 后打开。确认一次即可安装并启动，支持右键直接压缩。默认自动下载变化的数据，校验后空闲时重启。单击右下角版本号开启并检查更新，右键关闭。详见[安装、更新与移除](docs/install.md)。

Choose **Setup** for offline installation, context menu compression and automatic differential updates with automatic restart when idle. The portable ZIP runs without installation or automatic updates.

如需便携版，选择与系统匹配的便携包。解压到新目录后运行桌面程序。每个包都包含 MCP 和 Skill。安装包和便携包不含源码。开发源码独立放在 GitHub 的 Source code 入口。

| 系统 | 下载文件中的标识 | 启动文件 |
| --- | --- | --- |
| Windows x64，Intel 或 AMD | `Windows-X64` | `spacelibre-zip.exe` |
| macOS，Apple Silicon 或 Intel | `macOS-Universal` | `spacelibre-zip` |
| Linux x64，Intel 或 AMD | `Linux-X64` | `spacelibre-zip` |

用同一版本的 `SHA256SUMS.txt` 核对下载文件。Windows 可用 `Get-FileHash`，macOS 可用 `shasum -a 256`，Linux 可用 `sha256sum`。暂未提供 Windows ARM64 或 Linux ARM64 原生包。macOS 使用临时签名，未经 Apple 公证。校验值用于核对内容，不提供发布者身份证明。


## 快速使用

macOS 的 Universal 构建包含 Intel 和 Apple Silicon 两种架构。GitHub Actions 默认在 Intel 主机运行测试，并交叉编译 Apple Silicon 程序。手动运行 Desktop 工作流时可选 `native_arm`，改在 Apple Silicon 主机运行测试。通用程序使用本地临时签名，未经 Apple 公证。

- 拖入一个支持的压缩包，或按 Ctrl+O（macOS 使用 ⌘O）。也可以把文件路径作为启动参数。
- 单击文件夹进入目录，单击文件或勾选复选框进行多选。按 Ctrl+F 搜索整个压缩包，Ctrl+A 选择当前列表。点击路径返回根目录。
- 点击「全部解压」或「解压选中项」，再选择目标位置。程序会新建同名子文件夹，遇到重名自动编号。点击「测试压缩包」可读取并检查内容，无需自行指定输出文件夹。
- 按 Ctrl+N 新建，点「格式」旁的按钮，在搜索框里输入 `7z`、`tar.xz` 或 `zstd` 等。ZIP、7Z、RAR 5 可设置压缩级别和 AES-256 密码。请勿依赖内容加密来隐藏文件名。保存时使用新文件名。
- 首页底部「支持的格式」可查询扩展名对应的格式。单个已知归档拖入时会直接打开，如要再次打包，可先新建再添加。未知扩展名可用「打开压缩包」尝试识别常见文件头。
- 在窗口右上角切换语言和主题。偏好和最近 16 条路径保存在系统配置目录下的 `spacelibre-zip/settings.json`，可以清空历史记录。密码不会写入此文件。

## ISO 解包与 USB 启动盘

将 ISO 拖进主窗口。需要其中的文件时，可以浏览、测试、全部解压或只解压选中项。检测到支持的混合引导结构时，工具栏下方还会出现「写入 U 盘」。这是实验功能，写入过程直接复制整份镜像，与勾选了哪些文件无关。

**写入会破坏目标 U 盘的原有数据，取消也不能恢复。** 请先备份，断开不相关的移动存储设备，并按镜像发布方提供的校验值核对下载内容。选择设备后，核对型号、容量和标识，勾选备份确认，按界面提示输入目标标识，再点击写入。写入和回读校验期间请勿拔出设备。操作完成后安全弹出，在目标电脑的启动菜单中选择该 U 盘。

程序不会把普通数据 ISO 或仅适用于光驱的安装镜像转换成 USB 启动盘。常见 Windows 安装 ISO 可能需要专用制作工具。镜像结构识别和写后校验都不能保证特定机器能够启动。设备和权限要求见[安装与使用说明](docs/install.md#iso-与-usb-设备)。

## 分卷压缩和解压

在「新建压缩包」勾选「分卷压缩」。点击数字可输入每卷大小（1 至 65,536 MiB），也可以在「大小」中选择预设。按普通文件名保存，例如 `photos.7z`。请将同组文件放在同一目录，保留所有后缀和编号，再打开其中一卷或一起拖入。底部显示总卷数，可搜索、测试、按需提取。

| 模式 | 示例 | 兼容性和限制 |
| --- | --- | --- |
| 通用数字分片 | `photos.7z.001`、`photos.7z.002` | 7Z、镜像等及 ZIP 默认使用。按编号串联可还原原始归档，最多 10,000 卷。另存 `.parts.json`，用于逐卷核对 SHA-256、卷数和大小。请随卷发送该清单。 |
| ZIP / ZIP64 原生分卷 | `photos.z01`、`photos.z02`、`photos.zip` | `.z01` 根据大小和条目数自动升级 ZIP64。`ZIP64` 强制使用 64 位目录。支持 64 位文件大小、跨卷地址和目录计数。 |
| SWM 原生分卷 | `install.swm`、`install2.swm` | 格式选择 SWM，按完整资源分卷。单个资源或镜像元数据可能超过目标卷大小。 |
| RAR 原生分卷 | `photos.part01.rar`、`photos.part02.rar` | RAR 5 自动使用。也可读取传统 `.rar`、`.r00`、`.r01` 分卷。 |

- 数字分片可打开没有清单的外部文件，例如 7-Zip 的 `.7z.001`。这种情况下可识别中间缺卷，末卷缺失和数据损坏的检测取决于归档自身。清单用于检查传输完整性，不提供身份认证。
- 分卷与格式数分开统计。需要临时磁盘空间来写入或还原完整归档，RAR 提取时还会暂存选中的内容。请勿单独重命名分卷。需要严格限制分卷大小时可改选 WIM 数字分片，使用前须先重组。

## 格式清单

Compact Pro（`.cpt`）支持单卷 RLE 和 LZH 解压，包括仅含数据分支的 MacBinary 外层封装。目录和每个文件都校验 CRC32。资源分支另存为 `.rsrc`。可用 RLE 写入文件、多层目录和空目录。默认将 `.rsrc` 写为普通文件。勾选资源分支配对后，须一起选入同一目录下的 `Guide` 和 `Guide.rsrc` 等同名非空文件。每级名称限 31 个 Mac Roman 字节。单个文件两分支合计上限 64 MiB，包体和原文合计分别限 256 MiB。暂不支持加密、原生多卷、LZH 写入或恢复 Finder 属性。

BinHex 4.0（`.hqx`）使用 RLE90 和六位编码。读取时校验文件头、数据和资源分支的 CRC16，两分支合计上限 64 MiB。可写单个数据文件和显式选择的同名非空 `.rsrc`，名称限 31 个 Mac Roman 字节。解出的资源分支另存为 `.rsrc`。

AppleSingle（`.applesingle`）可封装一个文件，例如 `Demo`，以及可选的同名资源分支 `Demo.rsrc`。AppleDouble（`.appledouble`）只封装一个显式选择的 `.rsrc` 文件。读取时也接受 `.as` 和带 AppleDouble 文件头的 `._*`。读 v1/v2，写 v2，名称限 255 个可无损往返的 Mac Roman 字节，每个分支小于 2 GiB。不自动打开相邻文件，不还原 Finder 属性。这两种封装都没有数据压缩和内容校验码。

MacBinary（`.macbin`）可读取常规 I、II、III 封装，写入 III 数据分支和可选的同名非空 `.rsrc`。写入名称限 31 个 Mac Roman 字节，分支各限 2 GiB 以下。资源分支另存为 `.rsrc`，不重建 Finder 属性，不处理辅助头和注释。II、III 校验头部，格式不含内容校验码。`.sit.bin` 可直接打开只含 SIT 数据分支的封装。

StuffIt 可写经典 SIT（存储、RLE90、Huffman），每级名称最多 31 个 Mac Roman 字节，不能表示的名字会报错。可读经典方法 0/1/2/3/13/14 及连续布局 SIT5 的 0/13/14/15。每个分支限 64 MiB，资源分支解为同名加 `.rsrc` 的独立文件。写入时不自动合并分支，不支持加密和 SITX。

ZPAQ 默认创建流式归档。勾选日志备份可新建快照，选择上次备份时会复制旧归档并写入增量，原文件不变。请提供完整目录，未选中的旧文件仅保留在历史版本中。默认打开最新快照，可在路径栏选择历史版本，再执行测试、全部或选中提取。切换版本会重置目录和选择。全日志校验失败时拒绝恢复。新数据按 1 MiB 分片，比对内容后复用相同片段。日志模式不支持分卷。

读取支持单段块、存储、指定单 CM 上下文模型和 zpaq 7.15 的已知 LZ77 解码器（rb=0）。逐块校验日志 SHA-1、片段和索引，不执行归档字节码。每块最多 64 MiB，日志索引合计最多 64 MiB、片段最多 1,048,576 个，读取会暂存片段到磁盘。暂不支持所有模型、E8/E9 变换和加密。

[逐项读写和分卷矩阵](docs/formats.tsv) · [开源库、候选项目与验证范围](docs/README.md) · [版本变更](CHANGELOG.md)

可读取 80 个基础条目（含 9 个 ZIP 模型包入口），另支持 32 种组合。合计 112 个浏览、测试、提取选项，其中 101 个可创建。基础格式包括归档、单文件压缩流、编码、软件包和镜像，数量不能直接用来比较独立压缩算法。每种格式的支持范围取决于具体版本、压缩方法和文件结构。

| 类别 | 数量 | 格式 | 操作 |
| --- | ---: | --- | --- |
| 归档 | 22 | ZIP、7Z、RAR、TAR、CPIO、AR、CAB、LZH、ARJ、ARC、ZOO、XAR、PNA、StuffIt、ZPAQ、Amiga LZX、HA、UC2、SQZ、HYP、ACE、Compact Pro | 读写 |
| 系统与文件系统镜像 | 5 | WIM、SWM、ESD、SquashFS、CramFS | 读写 |
| 光盘镜像 | 2 | ISO 9660、UDF | 读写 |
| 编码与文件封装 | 6 | UUEncode、XXEncode、MacBinary、BinHex 4.0、AppleSingle、AppleDouble 资源分支 | 读写 |
| 单文件压缩 | 19 | Gzip、Bzip2、XZ、Zstandard、LZ4、LZMA、Lzip、Brotli、Snappy、Unix Compress、Zlib、Deflate、LZOP、LZF、LZFSE、Bzip3、SQ、DOS ICE、Atari Pack-Ice | 读写 |
| 软件包 | 1 | RPM v4 数据包 | 读写 |
| 传统归档和压缩 | 1 | DOS JAR (.j) | 只读 |
| FAT12 软盘镜像 | 7 | IMG、Atari MSA、ImageDisk IMD、D88、TeleDisk TD0、CopyQM CQM、CPCEMU DSK/EDSK | 读写 |
| 磁带镜像 | 1 | C64S T64 | 读写 |
| Commodore 软盘镜像 | 1 | 1541 D64 | 读写 |
| Atari 软盘镜像 | 1 | ATR | 读写 |
| Commodore 归档 | 1 | Lynx | 读写 |
| Amiga 数据盘 | 3 | ADF、HDF、DMS | 读写 |
| 组合 | 32 | TAR 和 CPIO 分别搭配上述 16 种单文件压缩流 | 读写 |

- **建议用 0.1.43 或更新版本重新解压以前提取的 Atari Pack-Ice 文件**。旧版可能在长度正确时仍还原出错误字节。`.pi9` 写入通用 `ICE!` 字节流，限一个非空文件，原文最多 32 MiB。连续无法匹配的字节超过 33,037 个时会拒绝创建。格式无校验码。
- DOS ICE（.ice）按 LH1 流式压缩和解压单文件，原文最多 256 MiB。文件名取自压缩包名，建议使用原名加 .ice。格式不含校验码或固定标识。Atari Pack-Ice 使用另一种编码。
- Hyper（.hyp）已验证版本字节 0x25 的 ST 和 HP 读写。对单层 ASCII 8.3 文件尝试 HP 压缩，超过 16 MiB 或未变小的文件按 ST 存储。归档上限 256 MiB。
- SQZ（HLSQZ 1）支持方法 0–4 读取，写入单层 ASCII 8.3 文件。自动比较方法 1 和原文，超过 16 MiB 或压缩后不变小的文件直接存储。归档上限 256 MiB。
- UC2 使用 Ultra 方法 3 压缩单层文件，文件名为大写 ASCII 8.3，单文件写入上限 64 MiB。仅支持普通单卷或数字分片。暂不支持损坏保护区、修订历史、长名标签和 Turbo。
- ACE 1.0 创建非固实归档，支持目录、存储和 LZ77 压缩。路径最多 255 个 ASCII 字节，归档最多 256 MiB。超过 16 MiB 的单文件仅存储。已用 [acefile 交叉验证](docs/README.md#ace)。
- DOS JAR 1.02（.j）支持读取和选取解压，已验证四档预设。输入和展开文件总量各限 256 MiB。Java .jar 按 ZIP 处理。
- HA 支持 CPY、ASC、HSC 和目录读写。写入路径限 255 个 ASCII 字节。最高级别对 4 MiB 以内的文件也尝试 HSC。指定 HSC 时每个文件最多 16 MiB。自动模式单文件最大 256 MiB，超过 16 MiB 时直接存储。详见[互读记录与限制](docs/README.md#ha)。
- Amiga LZX 写入模式 0 存储和模式 2 压缩。路径最多 255 个 Latin-1 字节，文件最多 256 MiB。可读取已验证的合并流样本。详见[编码和互读记录](docs/README.md#amiga-lzx)。
- ATR 写入无压缩数据盘，自动选择能容纳所有文件的最小盘型，也可指定 DOS 2.0S、2.5 或 2.0D。最多 64 个单层文件，名称限大写英文字母、数字和下划线，采用 8.3 格式。详见[容量和互读记录](docs/README.md#atr)。
- DMS 按容量创建 880 或 1760 KiB 的 OFS 软盘，逐磁道选择存储或压缩。写入 NOCOMP、SIMPLE、QUICK、MEDIUM、DEEP，另可读取 HEAVY1 和 HEAVY2。每级名称最多 30 个 Latin-1 字节。[磁道互读与范围](docs/README.md#amiga-dms)。
- ADF 写入 880 KiB 的 Amiga OFS 软盘，HDF 写入 4 MiB 的无分区 FFS 硬盘。支持目录，每级名称最多 30 个 Latin-1 字节。均为无压缩数据盘，不含启动代码。[互读和完整性限制](docs/README.md#amiga-adf-和-hdf)。
- Lynx（.lnx）按 254 字节分块存储，最多 4096 个单层 `.prg`、`.seq`、`.usr` 文件，命名规则与 D64 相同。REL 和 DEL 只读。[互读与限制](docs/README.md#lynx)。
- D64 写入 35 磁道无压缩数据盘，最多 144 个单层 `.prg`、`.seq`、`.usr` 文件。每文件至少一块，按 254 字节向上取整，总计 664 块。详见[名称规则与互读记录](docs/README.md#d64)。
- T64 创建无压缩磁带镜像，最多 63 个 PRG 文件。主名限 1 到 16 个大写英文字母、数字、连字符或内部空格，扩展名为 `.prg`。文件需包含加载地址和数据。详见[地址限制和互读记录](docs/README.md#t64)。
- SQ 使用 RLE90 和静态 Huffman 压缩单个文件，要求 ASCII 8.3 名称，最多 256 MiB。仅创建经典 `.sq`，可读带时间戳的 NSQ 和已验证的 SQ2 布局。详见[互读记录](docs/README.md#sq)。
- ZOO 创建仅接受单层 ASCII 8.3 文件名，每个文件最多 256 MiB，归档总长度须小于 4 GiB。支持存储、LZD 和 LH5。标准和最佳模式分别对不超过 4 MiB 和 16 MiB 的文件比较 LH5，超过时仍比较存储和 LZD。详见[互读记录](docs/README.md#zoo)。
- ARC 创建仅接受单层 ASCII 8.3 文件名，每个文件最多 256 MiB。仅存储使用方法 2，快速增加 RLE90，标准增加 Huffman，最佳再比较两种 LZW。每个文件选择候选中体积最小的结果。旧版解压器可能不支持方法 9。仅写 `.arc`，不写目录、密码或 `.pak`。详见[互读记录](docs/README.md#arc)。
- IMG 和 IMD 创建 1440 KiB、MSA、D88、TD0 和 CQM 创建 720 KiB 的 FAT12 数据盘，容量包括文件系统开销。MSA 使用磁道游程压缩，IMD 压缩同值扇区。D88 创建无压缩 2DD 镜像，可读取 160 或 164 项磁道表的单盘双面镜像，拒绝非连续磁道、重复扇区、删除或错误标记。读取 MSA、IMD、D88、TD0 和 CQM 仅支持完整的 FAT12 数据盘、512 字节扇区。IMD 不处理可变扇区大小、附加柱面或磁头映射、删除标记或坏扇区。不保留引导程序和物理磁盘布局。CQM 按磁道进行游程编码，不支持省略柱面的镜像。TD0 支持普通 TD 和 TeleDisk 2.x 高级压缩 td。仅存储写原始扇区，快速模式压缩重复字节对，标准模式还可混合写入字面量和重复字节对。高级 LZHUF 模式在标准模式结果上压缩整个磁道数据流。读取高级压缩时，解码后的数据区上限为 4 MiB。不支持 1.x 的 LZW 或原生多卷软盘集。详见[互读记录](docs/README.md)。
- CPCEMU DSK/EDSK 是无压缩的磁盘镜像。选择 DSK 写标准布局，EDSK 写扩展布局。创建 720 KiB FAT12 双面盘，容量包含文件系统开销。只读支持部分 AMSDOS Data 和 Spectrum +3DOS 数据盘，保留可识别的 128 字节程序头，无头文件可能带记录填充。缺失磁道或扇区带错误标志时拒绝读取。详见[样本和边界](docs/README.md#cpcemu-dsk-和-edsk)。
- 组合后缀为 `.tar` 或 `.cpio` 加上 `.gz`、`.bz2`、`.xz`、`.zst`、`.lz4`、`.lzma`、`.lz`、`.br`、`.sz`、`.Z`、`.zlib`、`.deflate`、`.lzo`、`.lzf`、`.lzfse` 或 `.bz3`。单文件压缩流解出时使用去掉后缀的文件名。要保留原名、目录或多个文件，请选择归档或组合格式。
- LZOP 处理无滤镜的单段 LZO1X 文件，拒绝扩展字段。LZF 使用 ZV 分块格式，LZFSE 使用标准流。Bzip3 使用命令行的 BZ3v1 流格式，创建块大小 1 MiB，读取限 32 MiB 块。无校验和的格式无法保证发现所有内容损坏。
- TGZ、TXZ、CBR、CBZ、LHA 等别名不重复计数。JAR、WAR、EAR、APK、DOCX、EPUB、WHL 等按 ZIP 读取，DEB 读取 AR 外层，采用 XAR 的 macOS PKG/MPKG 可提取外层成员。只处理内含文件，不安装软件、不运行包内脚本、不校验包签名。详见[格式注册表](src/archive/formats.rs)。
- RAR 写入使用 RAR 5，支持单卷和分卷。AR 只接受文件，CAB 使用 MSZIP 写入且不保留空目录，LZH 写入使用 LH5，ARJ 仅存储且写入名称限定为 Latin-1。UU、XX 只处理传统单段编码。ISO 和 UDF 为数据镜像，需有足够的临时磁盘空间。
- PNA 0.0 支持普通与固实归档中的文件和目录，写入 Deflate，读取 Store、Deflate、Zstandard 和 XZ。逐块验证 CRC32。支持通用数字分片和原生 `.part1.pna`、`.part2.pna` 分卷，可从任一卷打开。原生分卷按块校验 CRC32 和卷序号，最多 10,000 卷。不支持加密、符号链接或硬链接。固实块会暂存到临时磁盘，展开的块合计上限为 64 GiB 加 512 MiB。条目名最多 64 KiB，单条目最多 1,048,576 个数据块。
- WIM 写入单映像，支持 XPRESS 压缩与重复文件数据去重。可读取常规非固实 WIM，包含多映像和 LZX 压缩。仅处理文件和目录，不恢复 ACL、备用数据流或系统启动设置。支持原生 SWM 和未加密的 LZMS 固实 ESD。ESD 写入使用 1 MiB 固实块，抽取时会暂存展开后的数据。SWM 采用标准连续命名，读取时需要全部分卷。
- SquashFS 4 写入使用 Gzip，读取支持 Gzip、XZ、LZMA、LZ4、LZO、Zstandard。CramFS 写入使用 4 KiB 块和 zlib，每个文件小于 16 MiB，文件名最长 252 字节，镜像最大 256 MiB。带版本 2 文件系统标识的 CramFS 会核对 CRC。
- [XAR](src/archive/xar.rs) 写入采用 zlib 压缩，读取支持无压缩、zlib、Bzip2、LZMA 和 XZ 成员。创建限制为 40,000 项，目录表最大 32 MiB。XAR 写入需要临时空间存放压缩数据。
- RPM 创建无签名、无脚本的 noarch 数据包，支持存储和 Gzip。安装路径位于 `/opt/spacelibre-data-<id>/`，本软件提取时还原原始相对路径。最多 8192 项、原文共 64 MiB。`.srpm`、`.src.rpm`、`.nosrc.rpm` 只读。[元数据和适用范围](docs/README.md#rpm)。
- CPIO 写入 newc，读取 newc 和校验和变体。RPM 支持普通 CPIO 或 Gzip、XZ、Zstandard、Bzip2 包装的 CPIO。文件系统链接和特殊设备条目会导致拒绝打开。部分旧格式的文件名可能按旧编码或转义字节显示。
- 暂不支持原地修改和系统右键菜单。测试会读取文件并执行格式提供的校验，普通 TAR 没有文件内容校验和。解压保留目录结构，不还原所有权、时间戳和执行权限。

## 构建

安装 Rust stable 和对应平台的原生构建工具。Windows 使用 MSVC 和 Windows SDK，macOS 使用 Xcode Command Line Tools。Linux 使用 X11 或 Wayland，文件选择器需要桌面门户。Debian / Ubuntu 可安装 `build-essential pkg-config libxkbcommon-dev libwayland-dev libgl1-mesa-dev libx11-dev xdg-desktop-portal fonts-noto-cjk`，并启用匹配的桌面门户后端。中文和日文使用系统字体。

```sh
cargo latest verify
```

仓库[编译规则](AGENTS.md)要求只保留最新一次成功构建。日常构建用 `cargo latest`，只检查或只测试用 `cargo latest check` 或 `cargo latest test`。完整验证用 `cargo latest verify`，同一轮测试与编译共用临时依赖。结束后自动清理本轮工作目录，下一次需要重新编译依赖。直接调用原始 Cargo 命令会绕过这个入口。

构建结果在 `target/release/spacelibre-zip`，Windows 文件名以 `.exe` 结尾。也可以从 [Desktop 工作流](https://github.com/spacelibres/spacelibre-zip/actions/workflows/desktop.yml)下载成功构建的二进制产物。Unix 平台解包后如有需要，执行 `chmod +x spacelibre-zip`。[发布流程和验收](docs/releases.md)列出了标签与构建的对应方式。

## ZIP 性能

[0.1.59 Windows 桌面内存与 360 压缩同机实测](benchmarks/0.1.59.md)分别列出主程序大小、空闲内存与普通 ZIP 的压缩解压数据。

[0.1.52 Windows 同机复测和逐轮数据](benchmarks/0.1.52.md)列出普通 ZIP 四组输入的耗时、体积和主进程工作集。测量范围限命令行入口。

[0.1.16 Windows 同机测试与逐轮数据](benchmarks/0.1.16.md)覆盖 32 MiB 和 256 MiB 文本及混合样本。测试程序独立于桌面应用。

- 普通 ZIP 使用最多 6 个工作线程，按输入顺序写入。仅并行缓冲 64 KiB 至 4 MiB 的未加密单文件，较大文件走流式路径。多文件解压共享归档句柄，独立解码并校验。
- 快速和标准模式会抽样探测文件头部、中部、尾部的可压缩性。样本均无收益时直接存储该文件，部分容易压缩的文件在标准模式下使用更高压缩级别。抽样可能错过其他位置可压缩的内容。
- 运行 `cargo test --release --test zip64 -- --include-ignored` 可以额外验证 4 GiB 以上的 ZIP64 分卷。该测试需要 7z 和充足的临时磁盘空间。

## 实现与限制

- [引擎](src/archive.rs)统一管理路径、配额、进度和输出。ZIP、7Z、RAR 由 zip、sevenz-rust2、rars 处理，其他格式使用 stuffr、tar、cpio、ar、cab、libmkiso、unarc-rs 和项目内的 Rust 代码。
- [格式测试](src/archive/tests.rs)对每个可写选项分别用空文件和二进制文件进行创建、浏览、测试、提取和内容比对。另用 36 个外部样本覆盖传统格式及常用编码。样本来自锁定的 unarc-rs 0.8.1 源码包，使用离线供应商目录时请将 `UNARC_FIXTURES` 指向该包的 `tests` 目录。Bzip3 的外部样本在 bzip3-rs 1.2.0 的 `tests/cli/data`，可用 `BZ3_FIXTURES` 指定。
- 格式限制可能更低。CPIO 单文件需小于 4 GiB，ARJ 和 LZH 创建时单文件不超过 256 MiB，unarc-rs 处理的旧格式输入和单个成员也限 256 MiB。部分格式需要完整扫描才能显示大小。
- 每个任务最多处理 200,000 个条目和 64 GiB 声明的未压缩数据。程序检查可移植相对路径，拒绝不安全路径、大小写重名和不支持的链接。解压先写入临时目录，完成后再移动到目标位置。大文件处理可取消，部分解码阶段可能延迟响应。
- `src/i18n.rs` 和 `src/locales/` 管理桌面译文。测试会比对官网语言清单和离线字体覆盖。底层错误详情和系统原生对话框可能使用不同语言。
- `assets/` 中的标志与色板来自 [spacelibre VI](https://github.com/spacelibres/vi/tree/b9d766e3eb4dd8cef87d97f5792703ecab24a2b2/skills/spacelibre-vi/assets)。界面使用六套浅色主题，全彩标志的星球与轨道分别使用辅助色和主色。修改样式后可用 `cargo run --features preview` 配合 `EFRAME_SCREENSHOT_TO` 指定 PNG 路径完成本地截图检查。

## English

A native Rust desktop archive manager for Windows, macOS and Linux. Drop one archive to browse, test or extract it. Search by extension in the Formats dialog. There are 80 base entries including nine ZIP model packages, including containers, codecs, encodings and disk images, plus 32 TAR/CPIO combinations. Of these 112 input profiles, 101 support creation. Compact Pro reads single-volume RLE and LZH, and writes RLE files, nested folders and empty folders. Resource fork pairing is optional. MacBinary III and BinHex 4.0 accept an explicit matching nonempty .rsrc file. AppleSingle stores a file and an optional matching .rsrc file. AppleDouble stores only an explicit .rsrc file. Neither compresses data or restores Finder attributes. RPM writes unsigned, script-free v4 noarch data packages under a dedicated /opt directory. Non-solid ACE 1.0 supports storage and LZ77 creation. DMS chooses a compression method for each OFS track. ADF writes 880 KiB OFS, HDF writes 4 MiB flat FFS. Lynx stores PRG, SEQ and USR files without compression. Re-extract Atari Pack-Ice files opened with versions before 0.1.43. Earlier output can have the correct size and incorrect contents. DOS ICE streams one LH1-compressed file up to 256 MiB without a stored name or checksum. Hyper writes ST and HP entries for flat ASCII 8.3 names. SQZ writes stored and method 1 members using flat ASCII 8.3 names. Methods 2–4 are read-only. UC2 writes Ultra method 3 for flat uppercase ASCII 8.3 files up to 64 MiB each. HA writes CPY, ASC and HSC for ASCII paths. Best compares HSC up to 4 MiB. Forced HSC accepts files up to 16 MiB each. Amiga LZX writes stored and compressed entries with Latin-1 paths up to 255 bytes. Merged streams are read-only. ATR stores up to 64 flat uppercase 8.3 files on an uncompressed DOS 2.0S, 2.5 or 2.0D data disk. D64 writes uncompressed 35-track Commodore images with PRG, SEQ and USR files. T64 stores up to 63 compatible PRG files without compression. Classic SQ writes one ASCII 8.3 file up to 256 MiB. The tested SQ2 layout is read-only. ZOO writes stored, LZD and LH5 members with the same file name and size constraints as ARC. ARC creation accepts flat ASCII 8.3 files up to 256 MiB each and selects from methods 2, 3, 4, 8 and 9 according to the chosen level. Aliases are excluded. ZIP, 7Z and RAR 5 support optional AES-256 content encryption. WIM, SWM, solid LZMS ESD, SquashFS and CramFS support both creation and extraction of files and directories. Enable **Split into parts** to choose a size in MiB. Keep all parts in one folder. Supported layouts include numbered byte slices with an optional checksum manifest, native ZIP and ZIP64 volumes (.z01 and .zip), and native RAR volumes. The desktop and setup support 227 languages across 228 locales. Additional translations are machine generated. Choose a language in the upper right. Your choice is saved locally. Run `cargo latest verify` with stable Rust from the repository root. It tests and builds in one temporary directory, keeps only the latest successful desktop and MCP binaries in `target/release`, and cleans up after failures. Choose Windows x64, macOS Universal or Linux x64 on the [latest release](https://github.com/spacelibres/spacelibre-zip/releases/latest) page.

Linux CI checks interoperability in both directions using independent archive and image tools. The app itself needs none of those utilities.

## License

Code licensed under [MIT](LICENSE). The spacelibre name and logos identify the project. See the linked VI source for brand assets.

See [LZMS codec notices and rebuild instructions](LZMS-NOTICE.md).
