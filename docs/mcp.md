# SpaceLibre ZIP 本地 MCP 与 Skill

服务采用 [MCP Rust SDK](https://github.com/modelcontextprotocol/rust-sdk) 和 [stdio](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports)。桌面和服务共用同一个 Rust 归档引擎。服务不启动桌面窗口，不监听网络端口。客户端会收到条目名称、相对路径、大小等元数据，文件内容不作为工具结果返回。

## 模型与高压缩模式

0.1.64 支持 [GLB 和 ZIP 模型包](model-support.md)。先查询 glb，再查看实际条目。只有目录中存在 geometry.obj 时才能提取解码后的静态几何。MCP 不显示窗口，不请求外部纹理。gz、tar.gz 和 cpio.gz 的 level 9 表示 Zopfli，默认值 6。

## 接入

[快捷安装版](install.md) 也包含 MCP 和 Skill。桌面自动更新不会重新注册或重启独立的 MCP 进程。使用独立服务时，请保留所注册的程序路径。

从 [GitHub Releases](https://github.com/spacelibres/spacelibre-zip/releases/latest) 下载并解压对应平台的便携包，或用 `cargo build --release --locked --bin spacelibre-zip-mcp` 构建。Linux 和 macOS 解压后若缺少执行位，可对该二进制执行 `chmod +x`。为服务准备一个已存在的专用目录。按 [Codex 的 MCP 接入方式](https://developers.openai.com/codex/mcp/) 注册，下面为示例绝对路径。

```powershell
codex mcp add spacelibre_zip -- "D:\Apps\spacelibre-zip-mcp.exe" --root "D:\ZipWorkspace"
codex mcp get spacelibre_zip
```

```sh
codex mcp add spacelibre_zip -- /opt/spacelibre-zip/spacelibre-zip-mcp --root "$HOME/ZipWorkspace"
```

默认只开放三个只读工具。需要创建和提取时在服务参数末尾添加 `--allow-write`。其他 MCP 客户端使用相同的绝对可执行文件路径与参数。服务只在标准输出上发送协议消息。

将包内或仓库中的 [skills/spacelibre-zip](../skills/spacelibre-zip) 整个目录复制到 `$CODEX_HOME/skills/`，未设置时用 `~/.codex/skills/`。保留目录层级和 agents/openai.yaml。新会话中可输入「请用 $spacelibre-zip 查看 sample.zip 的目录并测试所有文件」。移除服务注册可用 `codex mcp remove spacelibre_zip`。

## 工具与返回值

可以用 `archive_formats` 查询单个后缀，例如 `{"suffix":"msa"}`。若返回 `profile`，应先检查格式限制。软盘镜像的 `write_image_bytes` 是含文件系统开销的容量。SIT 的文件名按 Mac Roman 字节计数，提取资源分支时会产生独立的 `.rsrc` 文件。ZPAQ 日志默认打开最新快照。`archive_inspect` 返回 `snapshot`、`snapshot_count` 和 `history`，每页最多 100 条，使用 `next_history_offset` 作为下一次的 `history_offset`，与目录分页独立。`utc` 格式为 `YYYYMMDDhhmmss`。查看、测试、提取旧版时，给三个工具传相同的 `snapshot`（从 1 开始）。例如 `archive_extract` 使用 `{"archive":"二.zpaq","snapshot":1,"all":true}`。流式 ZPAQ 和其他格式不接受指定版本。用 `{"inputs":["资料"],"output":"二.zpaq","journal":true,"previous":"一.zpaq"}` 创建新版本。首次备份省略 `previous`。旧包保持不变，新目录只包含这次提供的完整输入。未选文件仍可能存在于历史版本中。不可同时指定分卷、固实模式或密码。

创建固实 PNA 可传入 `{"inputs":["资料"],"output":"资料.pna","solid":true}`。此选项只适用于 PNA。省略时各成员单独压缩，固实模式更适合同类小文件。两种模式都支持数字分片。指定 `"part_bytes":1048576,"split":"pna"` 可创建原生 `.part1.pna` 分卷。保留所有卷，按返回的 `open_path` 重新打开。

| 工具 | 请求示例 | 观察结果 |
| --- | --- | --- |
| archive_formats | `{"suffix":"zip"}` 或 `{}` | 服务版本、allow_write、格式及写入限制。create 表示引擎能力 |
| archive_inspect | `{"archive":"sample.zip","limit":25,"offset":0}` | 条目名、大小、加密标记、卷数和 next_offset。每页最多 100 项，条目名合计最多 64 KiB |
| archive_test | `{"archive":"sample.zip"}` | 读完所有条目并执行格式自带的校验后返回 read_complete |
| archive_create | `{"inputs":["资料"],"output":"sample.zip","level":6,"split":"zip64","part_bytes":67108864}` | open_path 用于重新打开，另有卷数、卷序列末项和可选的校验清单。创建后应再调用 archive_test |
| archive_extract | `{"archive":"sample.zip","entries":["资料/a.txt"]}` | directory 为实际新建的子目录。完整提取用 `{"archive":"sample.zip","all":true}` |

`archive_extract` 在输出失败时可返回 `{"error":"extraction_output_error","stage":"publish","os_code":5}`。`prepare`、`directory`、`create`、`write`、`publish` 分别表示准备临时目录、创建子目录、新建文件、写入和最终移动。`os_code` 为系统错误编号或 null。Windows 对最终移动的短时占用做有限重试。若仍失败，先检查目标、占用和权限，保留原包，不自动重发请求。

Atari Pack-Ice 示例 `{"inputs":["data.bin"],"output":"data.bin.pi9"}`。单个非空文件，最多 32 MiB。写入 `ICE!` 字节流，不指定 level 或密码。超过连续字面量上限时改用其他格式。压缩流不保存文件名或校验码。0.1.43 以前版本提取的文件需重新解压并核对原文。

DOS ICE 示例 `{"inputs":["data.bin"],"output":"data.bin.ice"}`。仅一个文件，原文最多 256 MiB。固定 LH1，不指定 level。提取名取自压缩包名。没有校验码，测试可以检查码流结构和长度。Atari Pack-Ice 使用 pi9。

Hyper 示例 `{"inputs":["data.bin","info.txt"],"output":"copy.hyp"}`。单层 ASCII 8.3 文件，省略 level，按文件选择 HP 或 ST。归档上限 256 MiB。超过 16 MiB 时直接存储。数字分片可用。原生多卷、加密和其他版本的写入未开放。

SQZ 示例 `{"inputs":["data.bin","info.txt"],"output":"copy.sqz"}`。单层 ASCII 8.3 文件，省略 level。自动选择 0 或 1，超过 16 MiB 原样存储。方法 2–4 只读。不支持加密。归档上限 256 MiB。

UC2 示例 `{"inputs":["DATA.BIN","INFO.TXT"],"output":"copy.uc2"}`。仅创建单层大写 ASCII 8.3 文件，单文件最多 64 MiB，固定 Ultra 方法 3，省略 level。归档上限 256 MiB。可以使用 part_bytes 生成数字分片。原生卷、长名标签、修订、Turbo 和损坏保护区不支持。

Compact Pro 示例 `{"inputs":["Demo","Guide"],"output":"classic.cpt"}`。省略 `level`。使用 RLE8182 写入文件、多层目录和空目录。默认将 `.rsrc` 写为普通文件。确认 `profile.cpt_resource_forks` 为 true 后，可用 `{"inputs":["Docs"],"output":"guide.cpt","cpt_resource_forks":true}` 合并目录内的资源分支。每个 `Guide.rsrc` 必须与同目录的 `Guide` 一起选入，名称精确匹配，两者都非空，禁止连续 `.rsrc.rsrc`。不满足条件时返回 `cpt_fork_pair`。每级名称限 31 个 Mac Roman 字节，最多 65,535 条目录记录，每对分支合计上限 64 MiB，原文合计和归档分别限 256 MiB。支持数字分片。读单卷 RLE 和 LZH，选择一个分支时会同时验证同一文件的另一个分支。

MacBinary III 和 BinHex 4.0 示例 `{"inputs":["Guide","Guide.rsrc"],"output":"pair.macbin"}`，也可输出 `pair.hqx`。名称限 31 个 Mac Roman 字节。可交换顺序。可仅传一个数据文件，不自动寻找资源分支。两种格式均无法区分空资源分支与缺失分支，显式传入空资源文件会返回 `mac_fork_pair`。需要保留空分支时可选 AppleSingle。

AppleSingle 示例 `{"inputs":["Demo","Demo.rsrc"],"output":"pair.applesingle"}`。第二个文件可省略，两个文件可交换顺序。AppleDouble 示例 `{"inputs":["Demo.rsrc"],"output":"fork.appledouble"}`，只接受单个资源分支。不会自动寻找或合并相邻文件。写入 v2，每个分支小于 2 GiB，名称限 255 个可往返 Mac Roman 字节。两者均不压缩、不恢复 Finder 属性，测试只验证结构和可读性。

RPM 数据包示例 `{"inputs":["docs"],"output":"data.rpm","level":6}`。查询 `{"suffix":"rpm"}`，0 写入普通 CPIO，1–9 用 Gzip。最多 8192 项、原文共 64 MiB，每条路径最多 1024 个 UTF-8 字节。无签名、无脚本、架构 noarch，版本 1-1，许可字段 NOASSERTION。安装目录为 `/opt/spacelibre-data-<id>/`。不支持写入源码包。提取不会调用安装程序。

ACE 示例 `{"inputs":["docs"],"output":"files.ace","level":6}`。先查询 `{"suffix":"ace"}`。非固实 ACE 1.0 路径最多 255 个 ASCII 字节，归档上限 256 MiB。0 为存储。1–9 尝试 LZ77，文件超过 16 MiB 或压缩无收益时存储。不创建加密包或原生 ACE 分卷。

查询 DOS JAR 使用 `{"suffix":"j"}`。JAR32 1.02 固实文件须整体解码，单文件压缩大小未知。`profile.verified_presets` 表示读取测试覆盖的四档预设。`create:false`，不能创建。Java .jar 请查询 zip。

HA 可用 `{"inputs":["docs","data.bin"],"output":"sample.ha","level":6}`。最多 65,535 个条目，完整路径最多 255 个 ASCII 字节。级别 0 存储，1、6、9 尝试 ASC。文件超过 16 MiB 时仅存储，最大 256 MiB。级别 9 还会对 4 字节至 4 MiB 的文件尝试 HSC，并保留较短的结果。使用 `{"inputs":["docs"],"output":"model.ha","ha_hsc":true}` 可强制对非空文件采用 HSC，单文件最多 16 MiB。此时不能传 `level`，超限报错，允许数字分片。

Amiga LZX 可用 `{"inputs":["docs","readme.txt"],"output":"work.lzx","level":6}`。级别 0 直接存储，1、6、9 分别尝试快速、普通、最高压缩。至多 64 字节或压缩后未变小的文件原样存储。路径为 Latin-1，目录末尾斜杠也计入 255 字节上限。单文件上限 256 MiB。合并流只读，每组压缩前后均限 256 MiB。非空目录由成员路径表示。选择提取时按检查结果列出的完整文件名指定。部分外部读取器不能保留空目录或仅有空文件的包。支持数字分片。

ATR 先查询 `archive_formats` 的 `{"suffix":"atr"}`。示例 `{"inputs":["DEMO.BIN","FILE_ID.DIZ"],"output":"disk.atr","atr_layout":"dos25"}`。省略 `atr_layout` 或使用 `auto` 时按 `dos20s`、`dos25`、`dos20d` 的顺序选择最小可用盘型。指定盘型后不会升档。按 `profile.layouts` 的每块净容量分别对文件大小向上取整，每个文件至少一块。最多 64 个单层文件，大写 ASCII 8.3 名称允许数字和下划线。无压缩、无内容校验，不传级别。仅支持数字分片。

DMS 示例 `{"inputs":["demo"],"output":"demo.dms","level":9}`。先查询 `{"suffix":"dms"}`。从普通目录和文件创建 OFS 数据盘，自动选用双密度或高密度。不将输入的 ADF 当作待压缩的原始盘。`profile.max_method_by_level` 按 0–9 列出可尝试的最高方法，实际逐轨选择体积更小的结果。没有加密写入。部分磁道提取为 `.tracks`，不补零。

Amiga 数据盘先查询 `{"suffix":"adf"}` 或 `{"suffix":"hdf"}`。示例 `{"inputs":["demo"],"output":"demo.adf"}`。OFS 软盘 880 KiB，FFS 无分区硬盘 4 MiB。每级名称限 30 个 Latin-1 字节。文件内容容量还要扣除目录、文件头、扩展块和分配表。不要设置密码或级别。FFS 数据块没有校验码。

Lynx 先查询 `{"suffix":"lnx"}`。例如 `{"inputs":["DEMO.prg","DATA.seq"],"output":"files.lnx"}`。文件名规则与 D64 相同，最多 4096 个文件，每个最多 65,535 个 254 字节块。无压缩级别或密码。REL 和 DEL 仅供读取。

D64 先查询 `archive_formats` 的 `{"suffix":"d64"}`。例如 `{"inputs":["DEMO.prg","DATA.seq"],"output":"disk.d64"}`。主名限 1–16 个大写英文字母、数字、连字符或内部空格，主名不能重复，扩展名限小写 .prg、.seq、.usr。最多 144 个单层文件，分别计算 `max(1, ceil(size / 254))`，合计不超过 664 块。镜像无压缩，不传级别。文件内容原样写入。

T64 先查询 `archive_formats` 的 `{"suffix":"t64"}`。核对 `profile.write_names`、`profile.max_write_files` 和 `profile.max_write_end_exclusive`。使用 `{"inputs":["DEMO.prg"],"output":"demo.t64"}`，不传压缩级别。仅封装 1 至 63 个单层 PRG 文件，每个文件前两字节是小端加载地址，后面至少一个数据字节，加载地址与数据长度之和最多 65535。T64 没有校验码，完整读取仅说明通过结构检查。

SQ 先查询 `archive_formats` 的 `{"suffix":"sq"}`，核对 `single_file` 和 `profile.write`。例如 `{"inputs":["demo.txt"],"output":"demo.sq"}`。仅写经典 SQ，单文件最多 256 MiB，使用 ASCII 8.3 名称。省略 `level`。SQ2 仅验证过一种文件头的读取。不要把 .sq2 或 .qqq 当作创建后缀。

创建 ZOO 前查询 `{"suffix":"zoo"}`。输入与 ARC 同样受单层 8.3 名称及每个文件 256 MiB 的限制。总长度最多 4,294,967,295 字节。级别 0 存储，1 增加 LZD，6 和 9 对不超过 4 MiB 和 16 MiB 的文件再比较 LH5，参考 `profile.lh5_max_bytes`。可用 `{"inputs":["demo.txt"],"output":"demo.zoo","level":6}`。

创建 ARC 前查询 `archive_formats` 的 `{"suffix":"arc"}`。核对 `profile.write`、`profile.levels` 和 `profile.max_entry_bytes` 后可用 `{"inputs":["demo.txt"],"output":"demo.arc","level":9}`。仅接受单层 ASCII 8.3 文件名，最多 256 MiB 每文件。各级别按文件选择最小候选，9 可使用部分旧软件不支持的 Squashed 方法。仅创建 .arc，拒绝目录和 .pak 输出。

优先读取 structuredContent。参数或协议错误也可能出现在 JSON-RPC error。工具失败时检查 isError 和 error 字段。目录可递归选择，名称区分大小写，缺少任一指定条目会拒绝整个提取请求。写入不会覆盖既有归档。每个进程一次运行一个文件任务，并发请求可能收到 busy。大文件须按客户端情况调整超时。取消是协作式的，超时后先检查输出。

`part_bytes` 单位为字节，最小 4096，最大 64 GiB。省略时创建单包。`auto` 对 RAR、SWM 生成原生分卷，其他可写格式生成数字分片和 SHA-256 清单。ZIP 专用的 `z01` 自动选择是否升级，`zip64` 强制使用 64 位目录，两者最小 65536 字节。ZIP 的 open_path 通常为末卷 .zip。SWM 不拆开单个资源，可能超过目标卷大小。ZIP、7Z、RAR、ARC、ZOO、TD0 的级别可选 0、1、6、9。对 TD0，0 为原始扇区，1 采用重复字节对，6 默认使用混合游程，9 再叠加 TeleDisk 2.x LZHUF。查询 `archive_formats` 的 `profile.advanced_lzhuf` 后，可用 `{"inputs":["资料"],"output":"disk.td0","level":9}` 创建高级压缩镜像。更多限制见[格式说明](../README.md#格式清单)。

### CPCEMU 磁盘镜像

`archive_formats` 查询 `dsk` 和 `edsk` 都返回同一项。按 `profile.write_layouts` 使用 `.dsk` 写标准布局或 `.edsk` 写扩展布局，例如 `{"inputs":["资料"],"output":"disk.edsk"}`。两者均创建 720 KiB 的 FAT12 镜像，容量含文件系统开销。没有压缩等级或数据校验和。AMSDOS Data 和 +3DOS 的指定子集仅支持读取，参见[格式边界](README.md#cpcemu-dsk-和-edsk)。

## 运行边界与验证

只传入工作目录的相对路径。禁止绝对路径、上级目录、设备名、链接和 Windows 连接点。请使用可信的私有本地目录，不要暴露用户目录、密钥、硬链接或由其他进程同时修改的文件。路径检查无法隔离并发替换，服务不提供操作系统沙箱。只读模式仍可能占用临时磁盘。引擎限制 20 万项和 64 GiB 展开量，各格式有额外限制。MCP 不接收密码，带密码的操作请使用桌面应用。

`cargo test --release --locked --test mcp` 启动独立服务进程，核对初始化、工具发现、读写权限、分页、选择性提取、异常输入和缺卷。对每种可写后缀创建小样本并逐字节比对，验证每种只读后缀拒绝写入。小样本自测只证明该路径可往返，外部互读证据另见[验证范围](README.md)。
