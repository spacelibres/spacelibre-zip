# 格式支持与开源库核查

[格式兼容性迭代计划](format-plan.md)逐项跟踪已验证的能力、尚未支持的变体和下一批互读测试。

## 三份清单

| 文件 | 回答的问题 | 本次范围 |
| --- | --- | --- |
| [模型解包](model-support.md) · [格式调研](format-research.md) | GLB、3D 包、Google 项目与待验证格式 | 区分静态几何预览、资源提取和完整格式支持 |
| [formats.tsv](formats.tsv) | 当前桌面应用能执行哪些操作 | 80 个基础条目（含 9 个 ZIP 模型包入口）、32 个组合，含归档、镜像、单文件流和编码。别名不重复计数 |
| [codec-sources.tsv](codec-sources.tsv) | 实际使用了哪些压缩、容器和文件系统库 | 47 个 Rust crate，包含不同版本共 54 份源码包。列出项目地址、版本、许可证表达式和 SHA-256 |
| [github-candidates.tsv](github-candidates.tsv) | 有哪些仓库值得进一步筛选 | GitHub 搜索结果去重后 1,897 个候选，其中主语言为 Rust 的有 1,594 个 |

应用可读写范围以[格式说明](../README.md#格式清单)和[代码注册表](../src/archive/formats.rs)为准。矩阵中的 test 表示可以尝试读完并执行该格式可用的校验。没有校验码的流无法保证发现所有错误。

## 版本核查

### ARC

[Rust 写入器](../src/archive/arc.rs)参考 [ARC 文件头](https://sources.debian.org/src/arc/5.21q-8/arcs.h/)和[原始压缩流程](https://sources.debian.org/src/arc/5.21q-8/arcpack.c/)。每个文件单独计算 CRC-16/ARC，比较含方法专用头的字节数。同样大小时优先较小的方法编号。

| 级别 | 新增候选 | 数据编码 |
| --- | --- | --- |
| 0 | 2 | 直接存储 |
| 1 | 3 | RLE90 游程 |
| 6（默认） | 4 | RLE90 后接静态 Huffman，码长超过 16 位时重新平衡权重 |
| 9 | 8、9 | 8 对 RLE90 输出做 9 至 12 位 LZW，9 对原始数据做 9 至 13 位 LZW |

所有级别保留低级别候选。只写文件，文件名主体 1 至 8 字节，可带 1 至 3 字节扩展名。允许 ASCII 字母、数字及 `_-!#$%&'()@^~{}`，另执行通用路径检查。保留大小写，不改名。时间写入 UTC 的 DOS 日期和两秒精度时间，超出年份范围回退至 1980-01-01。每项及中间 RLE 数据上限 256 MiB。压缩时一次暂存一个文件，超过 4 MiB 转到临时文件。读取通过 stuffr 的 ARC 解码器，单项解码可能需要整块内存。方法 5 至 7、10、11、加密和原生多卷未支持。

- `cargo test --locked --release --test arc` 用 unarc-rs 0.8.1 独立解码全部五种输出，比较原始字节，并验证空文件、跨块游程、转义、字典增长、CRC、截断、越界、路径、取消、选择提取和数字分片缺卷。
- `cargo test --locked --release --lib external_archives` 用固定依赖自带的 store、cpm、crunch、crunch2 和 squashed 五份 ARC 样本对比两个解码器的逐文件输出。
- Linux 可用 `cargo test --locked --release --test interoperability arc_methods -- --ignored` 调用系统 unar，逐一比较五种编码的提取结果。

### ZOO

[Rust 写入器](../src/archive/zoo.rs)按 [ZOO 2.10 的序列化实现](https://sources.debian.org/src/zoo/2.10-28/portable.c/)生成 42 字节总头、类型 2 的前向目录链、文件引导标记和 56 字节结束记录。目录及文件数据分别写 CRC-16/ARC。读取按文件内容校验，底层解码器将单独的目录 CRC 不匹配作为警告处理，不能保证仅改动目录时拒绝读取。读取时不还原扩展目录层次。

级别 0 仅存储。1 比较存储与 LZD。LZD 采用小端位流，保留 CLEAR 和 EOF，在进入 13 位之前主动清空字典以兼容 12 位解码器。6 增加不超过 4 MiB 文件的 LH5 候选，9 将 LH5 比较范围扩大到 16 MiB。LH5 使用 oxiarc-lzhuf 0.4.2，编码期间取消可能延迟。大文件继续比较 LZD 和存储。每项限 256 MiB，使用与 ARC 相同的命名规则。总长度上限 4,294,967,295 字节，切分也不能扩大 32 位偏移范围。仅写单层文件，不写版本历史、注释、密码或长名称。

[测试](../tests/zoo.rs)逐项验证目录链、引导标记、终止记录、校验和及 unarc-rs 解码后的原文。运行 `cargo test --release --locked --test zoo`。另用 `cargo test --locked --release --lib external_archives` 交叉检查 unarc-rs 0.8.1 自带的 store、default 和 high_per 样本。Linux 运行 `cargo test --locked --release --test interoperability zoo_methods -- --ignored` 用系统 unar 提取三种写入方法。

### SQ

[SQ 读写器](../src/archive/sq.rs)与 ARC 方法 4 共用 [RLE90 和 Huffman 编码器](../src/archive/squeeze.rs)。参考 [Squeeze 文件布局](https://apple2mirror.com/tools/ciderpress2/docs/formatdoc/Squeeze-notes.html)、[SQ 和 USQ 2.0 源码](https://www.tuhs.org/Usenet/comp.sources.unix/1985-May/001541.html)以及 [NSQ 时间戳和 SQ2 字段说明](https://old-file-viewer.bobpritchett.com/docs/compressed-files)。独立 SQ 文件有原始文件名、16 位字节累加和及停止符。空文件写零节点树。压缩需要统计频次，暂存超过 4 MiB 时使用临时文件。没有存储方法，不易压缩的数据可能变大。

仅创建经典 SQ，每次接受一个不超过 256 MiB 的文件，文件名限制同 ARC。读取时按文件头识别 SQ、带可选时间戳的 NSQ 和已验证的 SQ2 布局。检查树中循环、越界索引、不可达节点、停止符和展开长度，提取前校验文件名和内容。可接受 CP/M 记录末尾补齐至 128 字节的零或 0x1A，以及 SQ2 单个 0x1A 结束字节。校验 NSQ 时间戳但不恢复文件日期。SQ2 保留样本头中的名称，如 `.LIC`，无法推断原始完整名称。该头部有两个字节的含义待考证。累加和无法发现所有内容损坏。

运行 `cargo test --locked --release --test sq` 用 unarc-rs 0.8.1 独立解码，覆盖空文件、256 种字节、超长游程、频次失衡、磁盘暂存、截断、路径、校验和及缺卷。运行 `cargo test --locked --release --lib external_archives` 交叉读取该依赖自带的 `qqq/license.sq` 和 `qqq/license.sq2`。Linux 下用 `cargo test --locked --release --test interoperability standalone_squeeze -- --ignored` 经系统 unar 提取并比对内容。

### T64

[Rust 读写器](../src/archive/t64.rs)参考 [VICE 手册的 T64 结构](https://vice-emu.sourceforge.io/vice_17.html)。写入 C64S 1.1 磁带镜像，64 字节头，每个文件一条 32 字节记录，类型 1、CBM 类型 0x82。仅做封装，不压缩。最多 63 个单层文件，主名 1 到 16 个大写英文字母、数字、连字符或内部空格，扩展名为小写 `.prg`。前两个字节是小端加载地址，写入目录，提取时还原为文件前缀。数据不能为空，加载地址加数据长度必须不大于 65535。不会将其他输入自动改名为 PRG。

读取普通类型 1 的记录，测试覆盖 PRG 及外部样本中的 SEQ。按原始目录顺序展示，按物理偏移检查重叠及截断。已验证 CONV64 风格镜像中所有记录的结束地址均为 0xC3C6 时按相邻偏移推算长度的情况。这类镜像最后一项缺少可靠长度，无法保证发现截断。T64 本身没有数据校验码。暂不支持原始 TAP 脉冲、附加磁带头或模拟器快照。

运行 `cargo test --release --locked --test t64` 使用 unarc-rs 0.8.1 提取并核对每个字节。运行 `cargo test --release --locked --lib external_archives` 交叉比对该依赖的 `test.t64` 和 `c3c6.t64`，两者数据排列顺序不同。Linux 通过 `cargo test --release --locked --test interoperability t64_programs -- --ignored` 调用 [cbmconvert](https://manpages.debian.org/testing/cbmconvert/cbmconvert.1.en.html) 的 `-N -t` 模式核对 PRG。

### Atari Pack-Ice

[原生 Rust 实现](../src/archive/pack_ice.rs)反向读取字节和字组，包含位平面还原。写入通用 `ICE!` 字节流，不做图像预处理。限一个非空文件，读取时压缩文件和原文分别不超过 256 MiB，写入原文最多 32 MiB。连续字面量超过 33,037 字节无法编码，返回错误并清理临时文件。文件名取自压缩包名。格式无校验码。

**旧版提取结果需要复核**。以 [Ancient 2.3.0](https://github.com/temisu/ancient/releases/tag/v2.3.0) 独立解出的文件作基准，[三份原始样本](https://github.com/mkrueger/unarc-rs/tree/51c06b434995940b64b1b5e2f6b97d5f1b19680d/tests/pi9) 每份均为 77,824 字节。旧读取器的反向复制偏移一字节，KOERPER、MAGGIE、REBATE 分别有 29,822、45,691、15,909 字节与基准不符。0.1.43 修复后全部逐字节一致。[回归检查](../src/archive/tests.rs)固定三份原文的 SHA-256。

将 `ANCIENT_BIN` 指向 Ancient，运行 `cargo test --release --locked --test pack_ice -- --ignored`。使用 Windows 版 Ancient64，下载包 SHA-256 为 `4d07c235e7a71450bd96d1c753901a67673dfeb70e0d066341d8acc5aaff2793`。[互读测试](../tests/pack_ice.rs)调用其 v 命令核对 23 份自写样本及 3 份手工向量，覆盖连续字面量上限、重复序列、早期尾标记、字组和图片转换。普通测试另检查截断、错误长度、无效引用、分卷缺失和取消。早期版本仅有向量验证，尚未覆盖各种原版打包程序。


### DOS ICE

[封装](../src/archive/ice.rs)采用四字节小端原文长度和 [LH1 码流](../src/archive/lzhuf.rs)。原文上限 256 MiB。与高级 TD0 共用自适应 Huffman 模型、4 KiB 滑动窗口和最大 60 字节匹配。压缩按 64 KiB 分块读取，跨块保留搜索历史。解码逐步输出，TD0 保持独立的 4 MiB 展开配额。ICE 只存一个文件，不保存名称，按 .ice 前的文件名提取。没有识别魔数，不按内容猜测 DOS ICE。

运行 `cargo test --locked --release --lib external_archives` 核对[外部 ICE 样本](https://github.com/mkrueger/unarc-rs/tree/51c06b434995940b64b1b5e2f6b97d5f1b19680d/tests/ice)的 LICENSE。运行 `cargo test --locked --release --test ice --test floppy`，检查空文件、字典和分块边界、模型重建、错误长度、截断、尾部填充、缺卷、取消和 TD0 回归。使用 unarc-rs 的 IceArchive 经 delharc 独立解码。读取时检查输出长度、剩余匹配、填充和尾随字节。[格式](https://github.com/mkrueger/unarc-rs/blob/51c06b434995940b64b1b5e2f6b97d5f1b19680d/doc/ice_dos.md)未提供校验码，合法码字间的替换可能无法察觉。仍需用原始 DOS 程序验收。

### Hyper

[HYP 容器](../src/archive/hyp.rs)及 [HP 编解码器](../src/archive/hyp/codec.rs)按[格式笔记](https://github.com/mkrueger/unarc-rs/blob/51c06b434995940b64b1b5e2f6b97d5f1b19680d/doc/hyper.md)和外部样本实现。版本字节 0x25 已验证。每条记录带有压缩后数据的加法循环移位校验，没有文件名或全归档校验。恰好删除末条完整记录时无法发现。归档和单个展开文件上限各为 256 MiB。

- 创建单层 ASCII 8.3 文件。HP 使用自适应 Huffman 树和短语对引用。每块至多写 7,935 个短语，在满表前开始新块。文件超过 16 MiB、过小或压缩未节省空间时按 ST 存储。读取器用已展开的区间处理自引用与满表保留，检查块长度、回指、终止码和填充位。
- 运行 `cargo test --release --locked --lib external_archives` 和 `cargo test --release --locked --lib hyp`，检查 [license、stored、invalid 三份外部样本](https://github.com/mkrueger/unarc-rs/tree/51c06b434995940b64b1b5e2f6b97d5f1b19680d/tests/hyp)、满表保留、截断和输出限制。其中 stored.hyp 同时含 ST 与 HP。
- 运行 `cargo test --release --locked --test hyp --test dos_boundaries`，用 unarc-rs 0.8.1 的 HypArchive 独立解码 116 个文件并对比原文。另测选择提取、错误校验、路径、取消与数字分片。待补原始 HYPER.EXE 提取测试和其他版本的真实样本。

### SQZ

[HLSQZ 1 容器](../src/archive/sqz.rs)使用小端 DOS 时间格式。[方法 1 编码器](../src/archive/sqz/method.rs)使用 32 KiB 窗口，最多 16,383 个符号一块，编码 3–130 字节匹配。写入单层 ASCII 8.3 文件。65 字节至 16 MiB 的文件仅在压缩后更小时使用方法 1，其余原样存储。大文件流式写入。归档和展开的单文件各限 256 MiB。

读取方法 0、1、2、3、4。检查文件头加和、名称、尺寸与结束记录，提取和测试时校验 CRC-32。跳过注释，不验证注释内容。拒绝密码块、未知方法和不支持的附加记录。[方法 1 解码器](../src/archive/sqz/decode.rs)逐块检查符号数和输出长度，每个文件最多 65,536 块。方法 2–4 使用 Rust 依赖 unarc-rs 解码。压缩文件会缓冲单个成员。

- [格式笔记](https://github.com/mkrueger/unarc-rs/blob/51c06b434995940b64b1b5e2f6b97d5f1b19680d/doc/sqz.md)和[独立样本](https://github.com/mkrueger/unarc-rs/tree/51c06b434995940b64b1b5e2f6b97d5f1b19680d/tests/sqz)。运行 `cargo test --locked --release --lib external_archives` 核对方法 1–4 的 LICENSE。两份存储样本含父目录路径。运行 `cargo test --locked --release --lib sqz_external_store_and_crc` 确认原件拒绝提取，在临时副本中只替换文件名和头校验再验证原始载荷。
- 运行 `cargo test --release --locked --test sqz`，用 unarc-rs 0.8.1 的 SqzArchive 独立读取本项目输出，逐字节核对空文件、多块、长重复、混合与随机数据，覆盖路径、取消、缺卷和损坏。仍需用原版 SQZ.EXE 核对写入。方法 2–4 未开放写入。

运行 `cargo test --locked --release --test dos_boundaries -- --include-ignored --nocapture` 可复查 [SQZ 与 UC2 的 116 文件边界样本](../tests/dos_boundaries.rs)，需先设置下节的 `UC2_REFERENCE`。每种格式均由本项目和独立读取器解出后逐字节检查。样本覆盖 29 种长度的全零、伪随机、周期和混合内容。

### UltraCompressor II

[UC2 容器](../src/archive/uc2.rs)与 [Ultra 编解码器](../src/archive/uc2/ultra.rs)依据[公开格式笔记](https://github.com/klauspost/uc2/blob/53622f89ada1cf0d4a69f91b653bdd44ec5b0f92/docs/format.md)实现。用 Rust 依赖 unarc-rs 的内置字典解码固定的内存测试流，取回并核对 49,152 字节的标准字典。外部归档由本项目解码。目录和文件都检查原格式的 16 位异或校验。它只能发现部分损坏。

- 写入方法 3，采用默认 Huffman 表、最长 32,760 字节匹配和 64,000 字节搜索窗口。数据可能变大。最多 65,535 个平铺的大写 ASCII 8.3 文件，拒绝开头的 `-`、`~`、`U$~`。单个输入最多 64 MiB，总输入低于 2 GiB，最终归档最多 256 MiB。
- 读取普通单卷，支持默认树、显式树和自定义字典。归档和单文件分别上限 256 MiB，目录压缩前后各 16 MiB，每流最多 65,536 块。仅处理 ASCII 短名及无标签记录。暂不支持 Turbo、加密、损坏保护、扩展模式、原生卷和同名多修订。数字分片需完整重组。
- 运行 `cargo test --locked --release --lib external_archives` 对比四份独立样本 fast、normal、tight、stight 的 LICENSE。运行 `cargo test --locked --release --lib uc2` 和 `cargo test --locked --release --test uc2` 检查公开向量、独立 Rust 解码、空文件、选择提取、缺卷、校验失败、路径和边界。
- 把环境变量 `UC2_REFERENCE` 设为 [klauspost/uc2 1.0.0](https://github.com/klauspost/uc2/releases/tag/v1.0.0) 可执行文件的绝对路径，运行 `cargo test --release --locked --test uc2 -- --ignored`。独立工具测试并提取本项目输出，本项目提取其四档输出，双向逐字节核对混合数据。参考工具仅供验证，未打包。尚未用原版 DOS UC.EXE 验收。

### Compact Pro

[Rust 读写器](../src/archive/cpt.rs)和[编解码器](../src/archive/cpt/codec.rs)参考 [compact-pro 0.2.0 的格式说明](https://docs.rs/crate/compact-pro/0.2.0)与外部样本。单卷目录按先序遍历，校验条目计数、子树边界、偏移、范围重叠和目录 CRC32。LZH 层使用规范 Huffman 表和 8192 字节历史窗口，解码结果再经过 RLE8182。每个文件将资源分支和数据分支依次计入同一个 CRC32，选择提取其一也会解码并验证两者。列表验证目录，内容验证在测试或提取时进行。

[写入器](../src/archive/cpt/writer.rs)按先序存储文件和目录，每个目录记录其全部后代数，空目录写 0。每级名称最多 31 个 Mac Roman 字节。RLE 对长重复串编码，对标记字节对转义。默认将 `.rsrc` 作为普通文件。`create_cpt_forks` 只合并已选输入中同目录、同名的非空分支，资源分支在前，两分支共用一条记录。空分支在格式中无法区分是否存在，配对模式拒绝空配对、孤立或连续后缀。单个文件的两分支合计限 64 MiB，解码总量和归档各限 256 MiB，最多 65,535 条目录记录，展开路径累计限 8 MiB。支持数字分片。暂不写 LZH，不支持加密、原生多卷及自解压程序。只从带 `.cpt` 扩展名的文件打开，避免单字节标识误判。

[互读测试](../tests/cpt.rs)从 [Sembiance 样本目录](https://sembiance.com/fileFormatSamples/archive/compactPro/)取[七份固定 SHA-256 的文件](../tests/compact-pro.sha256)，本地设置 `CPT_FIXTURES`。按 AppleSingle 一节重建参考程序并设置 `APPLE_REFERENCE`。运行 `cargo test --locked --release --test cpt -- --include-ignored --nocapture`。两份原始 CPT 和四份带 MacBinary 封装的样本与独立读取器 [newtua-mac 0.1.1](https://docs.rs/newtua-mac/0.1.1/) 比对名称、分支、目录与内容，共 187 项，801,916 字节。FRED.CPT 的 Icon 名称带回车，按不安全路径拒绝。反向比对本项目写出的 6 个文件，含空文件、连续转义、长重复串和全字节序列。另对同一多层目录分别启用和关闭配对，用独立读取器验证空目录、同前缀目录、两对分支与末尾文件。尚未用原版 Compact Pro 验证。样本和参考库不随产品分发。

### 解压输出保护

[输出模块及测试](../src/archive/extraction.rs)覆盖串行解压与并行 ZIP 使用的输出操作。解压完成后在同一父目录内移动临时目录。Windows 使用不允许覆盖的 MoveFileExW，Linux 和 macOS 使用 rustix 的 NOREPLACE。遇到重名时保留已有目录、文件和断链，尝试带编号的名称。文件系统不支持所需的改名语义时返回错误。

执行 `cargo test --release --locked --lib extraction::`。Windows 测试持有不共享删除的真实文件或目录句柄，模拟释放占用、其他进程抢先建目录、等待时取消和超时。仅对最终移动的 Windows 错误 5、32、33 分别等待 10、20、40、80、160 毫秒，等待预算由所有候选名称共享。每次尝试前检查取消，文件内容只写一次。取消和错误时尝试清理临时目录，若占用持续存在，系统可能仍阻止清理。测试注入等待回调核对次数和顺序，不测量墙钟时间。

### AppleSingle 和 AppleDouble

[原生 Rust 实现](../src/archive/apple.rs)参照 [RFC 1740](https://www.rfc-editor.org/rfc/rfc1740) 的文件头及条目表。读取 v1/v2，写入大端 v2。AppleSingle 存储数据分支及可选的同名 .rsrc，AppleDouble 只存储显式传入的 .rsrc。只导出编号 1、2 的分支，使用编号 3 的真实名称。无名称时 AppleDouble 可从 `._` 文件名推导名称，不打开相邻文件。优先读取合法 UTF-8，否则按 Mac Roman 解码。写入要求名称能以 Mac Roman 无损往返，最多 255 字节。单分支上限 2,147,483,647 字节，写入总长不超过 32 位无符号整数上限。无分支的纯元数据文件暂不支持。忽略 Finder 信息、日期及扩展属性，不提供内容校验或压缩。

[回归和互读](../tests/apple.rs)覆盖空分支、单独提取、反序传参、小端头、重复编号、越界、重叠、截断和路径安全。取 [CiderPress II 测试集](https://github.com/fadden/CiderPress2/tree/cabba3ab4cbf22c2c8fafcbb2de2e4877b7795cd/TestData) 中 as 目录的 MacIP.RES.as、hello__.as、gshk.hfs.as 和 adf 目录的 ._GSHK、._gshk.docs、._Release.Notes 放在同一个临时目录。设置 `APPLE_FIXTURES` 指向该目录。用 `cargo build --locked --release --manifest-path tests/apple_oracle/Cargo.toml --target-dir target/apple-ref` 单独构建[参考程序](../tests/apple_oracle)，将 `APPLE_REFERENCE` 设为其可执行文件的绝对路径，执行 `cargo test --locked --release --test apple -- --include-ignored`。独立读取器 newtua-mac 0.1.1 逐分支比对 5 个外部 v2 样本和本项目写出的 9 个文件（三种布局，分支长度分别为 0、1、65,537 字节）。读取器不支持 v1，对 gshk.hfs.as 单独核对原文件的资源分支区间 [314, 914) 和数据分支区间 [914, 943)。参考程序仅用于测试，不随应用分发。

### RPM

[写入器](../src/archive/rpm_data.rs)基于 [rpm-rs 0.30.2](https://github.com/rpm-rs/rpm)，只启用 payload 与基于 Rust 的 Gzip 功能。遵循 [RPM v4 格式](https://rpm.org/docs/latest/manual/format_v4.html)。级别 0 存放普通 CPIO，1–9 用 Gzip。上限 8192 项，原文总量 64 MiB，相对路径最多 1024 个 UTF-8 字节。构建时内容驻留内存，生成结果上限 96 MiB。

产物是无签名、无安装脚本的 noarch 数据包，版本 1-1，许可字段为 NOASSERTION，不推断用户文件许可。使用输入路径、类型、长度和内容计算 SHA-256，取前 128 位十六进制作为包名后缀。安装目录为 `/opt/spacelibre-data-<id>/`，普通文件权限 0644，目录 0755。读取本工具的数据包时核对元数据、头部与载荷摘要，确认路径前缀后再还原原始相对路径。其他 RPM 仍按 CPIO 中的相对安装路径提取，不运行脚本或验证发行方签名。源码包后缀保持只读。

[互读检查](../tests/rpm.rs)在 Windows 使用 libarchive 3.8.9 的 tar.exe 交叉提取级别 0、1、6、9 的文件、空文件和目录。Linux CI 另用 rpm 查询包名、架构、文件列表和摘要。下载 [RPM 项目的 hello 样本](https://github.com/rpm-software-management/rpm/blob/b87011b8945fa7a323a48a3717598b1b28595357/tests/data/RPMS/hello-2.0-1.x86_64.rpm) 并将 `RPM_FIXTURE` 设为其绝对路径后运行 `cargo test --locked --release --test rpm -- --include-ignored`。测试先核对样本 SHA-256，再与 libarchive 提取的内容逐文件比对。没有安装、执行或重新分发样本。

### ACE

[原生 Rust 写入器](../src/archive/ace.rs)创建非固实、32 位 ACE 1.0 归档。方法 0 存储，方法 1 使用 [LZ77 和分块 Huffman 编码](../src/archive/ace/encode.rs)。字典 4096 字节，每块原文最多 32,767 字节。按 ACE 的等长码排序规则生成码表。级别 1–3、4–7、8–9 分别搜索最多 4、32、128 个匹配候选。级别 0、原文不足 64 字节、超过 16 MiB 或无压缩收益时存储。按文件记录 CRC32，头部使用低 16 位校验。

允许目录和空文件，写入路径最多 255 个 ASCII 字节，归档最多 256 MiB。不写固实流、原生分卷、加密、恢复记录或 ACE 2.0 方法。读取前先验证头长度、名称范围、校验和和数据边界。旧代码页、固实和原生多卷仍需独立样本复核。

[互读测试](../tests/ace.rs)使用 [acefile 0.6.14](https://pypi.org/project/acefile/0.6.14/) 的 acefile-unace 解压，二进制可由 PATH 或 `ACEFILE_BIN` 指定。运行 `cargo test --locked --release --test ace -- --include-ignored`。在级别 0、1、6、9 下每档创建 26 个文件并核对目录和内容。涵盖等长码、32,767 字节块边界、字典边界和不可压缩数据。反向读取[两份外部样本](https://github.com/mkrueger/unarc-rs/tree/51c06b434995940b64b1b5e2f6b97d5f1b19680d/tests/ace) license1.ace、license2.ace，均与 acefile 提取的 LICENSE 一致，SHA-256 为 `c71d239df91726fc519c6eb72d318ec65820627232b2f796219e87dcf35d0ab4`。未使用原版 WinACE 验证。


### DOS JAR

`.j` 对应 DOS JAR 1.02。无已知后缀的输入按魔数、版本与头校验识别。Java `.jar` 仍走 ZIP。读入和解码文件合计各限 256 MiB，目录解码上限 16 MiB，检查每个包的首尾及目录位，拒绝流越界和归档尾部多余数据。底层 unarc-rs 会在列出或选取条目时解码整个固实归档，校验文件记录和目录记录。内存占用还包括压缩数据和中间缓冲区。

运行 `cargo test --release --locked --lib tests::dos_jar`。对 [unarc-rs 0.8.1 的十份外部样本](https://github.com/mkrueger/unarc-rs/tree/51c06b434995940b64b1b5e2f6b97d5f1b19680d/tests/jar) 检查四档 LICENSE、四档多文件、短文件、第二个固实块提取，逐字节比对随机、差分和 UTF-16LE 内容。另测截断、目录位翻转、错误校验、路径选择和失败清理。根据[格式笔记](https://github.com/mkrueger/unarc-rs/blob/51c06b434995940b64b1b5e2f6b97d5f1b19680d/doc/jar.md)，头部偏移 0x18 和 0x24 的语义尚未完全确定。待获得独立写入与原版回读证据再开放创建。

### HA

[HA 容器](../src/archive/ha.rs)和 [ASC 编解码器](../src/archive/ha/asc.rs)采用 Rust 实现。参考 [HA 文件头布局](https://github.com/val-khokhlov/ha/blob/f112fbeb282c2393639393f759a11887c0dad3b5/format)和原版 HA 0.999 的互读结果。支持写入版本字段 2，方法 0 为 CPY 存储，1 为 ASC 压缩，2 为 HSC 压缩，14 为目录。最多 65,535 项。写入完整路径限 255 个 ASCII 字节。内部目录分隔符为 0xff。特殊文件和链接拒绝处理。支持数字分片。

单文件和压缩数据分别限 256 MiB。级别 0 直接存储。级别 1、6、9 在 31,200 字节窗口内分别尝试至多 1、8、64 个匹配位置，使用自适应算术编码。小于 4 字节、超过 16 MiB 或压缩没有变小的文件按 CPY 写入。CPY 可以流式读写。ASC 解码限制输出长度，最多补 16 位尾部零，检查回溯位置及 CRC-32。

[HSC 实现](../src/archive/ha/hsc.rs)使用 0 至 4 阶 PPM 和与 ASC 共享的 16 位算术编码器。模型最多保留 10,000 个上下文和 32,760 项频率。解码时每 4,096 字节检查取消请求，最多补 16 位尾部零。只在收到结束标记、字节数符合声明且 CRC 正确时接受结果。最高级别对 4 字节至 4 MiB 的文件额外尝试 HSC，仅当它比已有结果更小时才选用。指定 HSC 时每个非空文件都用方法 2，最多 16 MiB，可能比原文更大。空文件用 CPY，目录仍用方法 14。

`cargo test --locked --release --test ha` 检查由 HA 0.999 写出的样本、独立读取器、滑动窗口跨界、模型缩放、损坏、分片及路径。设置 `HA_BIN` 为 [HA 0.999 参考工具](https://github.com/val-khokhlov/ha/tree/f112fbeb282c2393639393f759a11887c0dad3b5) 的绝对路径，执行 `cargo test --locked --release --test ha -- --ignored`。测试对四种每份 320,000 字节的输入读取参考工具 `a1q`、`a2q` 创建的文件并逐字节比对。若原工具选用 HSC，还要求编码数据逐字节相同。以参考工具 `tq` 检查本项目四档以及指定 HSC 共 20 份输出。Windows 参考工具的提取命令在本机异常退出，因此此方向仅记录独立测试命令和 CRC 结果。发布程序不调用该工具。

### Amiga LZX

[Amiga LZX 实现](../src/archive/lzx.rs)使用 [amiga-lzx 0.1.5](https://github.com/bitplane/amiga-lzx/tree/daf42aeac50a1e4854b9b6cda286b02df309abf5) 的 Rust 匹配器及编码器，许可证标识为 WTFPL。[算法说明](https://github.com/bitplane/amiga-lzx/blob/master/ALGORITHM.md)适用于 Amiga 归档。CAB 和 WIM 使用微软的另一种 LZX 数据流。

写入级别 0 使用模式 0 直接存储。级别 1、6、9 依次使用 Quick、Normal、Max，产生模式 2 的第二类块。每个文件单独编码，每 256 KiB 重新建立匹配索引，跨块保留编码树的差分状态。文件不超过 64 字节或压缩后未缩小时存储。回退时从同一句柄重新读取并复核长度与 CRC。0.1.34 的 [Linux 互读测试](https://github.com/spacelibres/spacelibre-zip/actions/runs/52018785034/job/160837975662) 发现 unar 将显式父目录当作同名空文件，导致子文件提取失败。从 0.1.35 起非空目录由子项路径表示。如有末尾空文件，将最后一个非空成员移到末尾，以便读取器提交缓冲的记录。SpaceLibre ZIP 保留空目录和空文件。部分工具会将空目录当作文件，或忽略仅含空文件的包。完整路径最长 255 个 Latin-1 字节，目录计入末尾的斜杠。单文件、读取时的单组合并流和每组压缩数据分别限 256 MiB。加密、合并流写入和原生分卷未实现。

`cargo test --locked --release --test lzx` 用 unarc-rs 0.8.1 核对压缩模式、CRC 和还原字节，另测跨块、不易压缩的数据、损坏记录头、内容损坏、首块声明过长、路径、取消和数字分片。`cargo test --locked --release --lib external_archives` 读取 unarc-rs 样本 license.lzx 和 multi.lzx，后者含四个共用数据流的文件，单独提取末项并核对 40,960 字节。样本说明记录了 unlzx 和 unar 的验证。Linux 安装 unar 后，运行 `cargo test --locked --release --test interoperability amiga_lzx -- --ignored` 交叉解码四档输出。[0.1.35 Linux 互读记录](https://github.com/spacelibres/spacelibre-zip/actions/runs/52020266386/job/160842752482)中四档文件、子目录和末尾空文件均通过 unar 提取检查。

### ATR

[ATR 读写器](../src/archive/atr.rs)写入 Atari DOS 数据盘。参考 [atari-tools](https://github.com/jhallen/atari-tools) 和 [DOS 2.5 手册](https://www.atarimania.com/8bit/files/Atari_DOS_2.5%20_1050_Disk_Drive_Owners_Manual.pdf#page=124)。前三个启动扇区各为 128 字节，写入时清零。数据盘不能自行引导启动，无压缩、加密或文件内容校验和。仅写单层文件，最多 64 个。主名 1–8 个字符，可带 1–3 个字符的扩展名。只用大写英文字母、数字和下划线，不改写文件名。

| 盘型 | 镜像字节 | 可用数据块 | 每块净字节 | 单文件上限（字节） |
| --- | ---: | ---: | ---: | ---: |
| DOS 2.0S | 92,176 | 707 | 125 | 88,375 |
| DOS 2.5 | 133,136 | 1,010 | 125 | 126,250 |
| DOS 2.0D | 183,952 | 707 | 253 | 178,871 |

每个文件单独向上取整，空文件也占一块。默认按表中顺序选能容纳所有文件的首种盘型。指定盘型后，空间不足会拒绝创建。标准布局校验头部长度、目录记录、分配位图、扇区归属、交叉占用、循环链与路径。数据字节发生变化时，结构检查可能仍通过。其他布局沿用 unarc-rs 兼容读取，未实现 MyDOS、SpartaDOS 写入或启动盘复刻。

`cargo test --release --locked --lib external_archives` 提取 unarc-rs 0.8.1 测试目录中的三个 [atari-tools 835d5a6](https://github.com/jhallen/atari-tools/tree/835d5a6) 镜像，再按原目录顺序重建。DOS 2.0D 和 2.5 全盘逐字节相等。DOS 2.0S 对照时只清零原盘已删除的 GONE.TXT 目录记录和第 96 扇区。运行 `cargo test --release --locked --test atr`，用独立读取器核对满盘和 64 项目录，覆盖空文件、盘型切换、分片、选择提取及损坏清理。仅含空文件时，unarc-rs 0.8.1 可能无法识别文件系统，这一情形仅验证本项目回读。

### Amiga DMS

[unarc-rs 的 DMS 样本](https://github.com/mkrueger/unarc-rs/tree/51c06b434995940b64b1b5e2f6b97d5f1b19680d/tests/dms)中，modes.dms 的读取已进入本项目回归。单独尝试用 [Ancient 2.3.0](https://github.com/temisu/ancient/releases/tag/v2.3.0) 的 d 命令建立独立基准时，modes.dms 原文校验失败，hd.dms 解码失败。它可解出 ndos.dms，并对 partial.dms 补零到整盘。不能据此判断混合模式或高密度样本损坏。随后用 xDMS 1.3.2 复核，四份均成功。

[Rust 写入器](../src/archive/dms.rs)将普通文件和目录制作成 OFS 双密度或高密度数据盘，再编码 80 条磁道。每轨保存原文和、载荷 CRC16 和磁道头 CRC16，磁道间清空字典。级别 0 存储，1–3 增加 SIMPLE 游程编码，4–5 增加 QUICK，6–7 增加 MEDIUM，8–9 增加 DEEP 自适应 Huffman。每轨选候选中的最短结果。HEAVY1、HEAVY2 只读。暂不支持将已有 ADF 原样封装、稀疏磁道写入、附件写入、加密写入或 FMS。无可读文件系统的完整盘提取为 .adf，部分盘按顺序提取 .tracks。

[独立参考工具源包](https://deb.debian.org/debian/pool/main/x/xdms/xdms_1.3.2.orig.tar.gz) SHA-256 为 `40d3a9dee3eea5ef7b8bc4015458a6d4fe7214dacd1c4e53bc12654e37dc5c8f`。本机用 MSVC 构建 public domain 的 xDMS 1.3.2，Windows 适配使用 io.h，禁用需要 mkstemp 的 z、x 命令。只运行 u 命令，解码逻辑不变。可设置 `XDMS_BIN` 或从 PATH 使用 xdms，执行 `cargo test --locked --release --test dms -- --include-ignored`。[双向证据](../tests/dms.rs)覆盖 10 个自写文件，两种容量和级别 0、1、4、6、9，实际出现全部五种方法。xDMS 还原的磁盘与 Rust 读取结果逐字节一致，并核对目录中文件和空文件。普通测试还覆盖未知方法、校验损坏、伪造路径、缺卷、取消与容量超限。

[固定回归](../src/archive/tests.rs)以 xDMS 还原数据的 SHA-256 核对 modes、hd、ndos 和 partial。前两份另经 xdfscan 0.8.1 验证文件系统。partial 为磁道 0、1 和 40，共 33,792 字节，按原顺序核对，不将零填充视为恢复出的内容。


### Amiga ADF 和 HDF

[写入器](../src/archive/amiga.rs)依据 [ADFlib 文件系统说明](https://adflib.github.io/FAQ/adf_info.html)构造无压缩、无启动程序的 AmigaDOS 数据盘。ADF 为 DD 880 KiB、DOS0 OFS，每个 512 字节块最多存 488 字节。HDF 为 4 MiB 平面 DOS1 FFS，每块存 512 字节，使用三页分配位图。支持目录，每级限 1–30 个 Latin-1 字节，文件头和扩展块分别容纳 72 个数据块指针。未保留时间戳、权限、注释和链接。不写 RDB、目录缓存、非 512 字节块或可引导镜像。

[独立验收](../tests/amiga.rs)使用 [amitools 0.8.1](https://github.com/cnvogelg/amitools)。将 xdftool 和 xdfscan 加入 PATH，运行 `cargo test --locked --release --test amiga -- --include-ignored`。两种自写镜像均通过 xdfscan，由 xdftool 提取目录中文件，分别比对 700,001 和 3,000,001 字节。同时用 xdftool 创建同规格镜像，回读文件、空目录及空文件。另测试 81 个同目录文件、跨 72 项指针表、缺卷、路径穿越、容量和损坏。读取回归包含[五份外部镜像](https://github.com/mkrueger/unarc-rs/tree/51c06b434995940b64b1b5e2f6b97d5f1b19680d/tests/amiga)，包括 RDB 分区和 1024 字节文件系统块。未在真机验证。

OFS 数据块有校验和，FFS 文件内容无校验和。平面 HDF 没有独立记录总扇区数。测试中，4 MiB 镜像末尾少一个未用扇区时，根块位置和文件内容均未变，仍可解出。非整扇区截断及导致根块位置变化的截断会被拒绝。存档时请另存可信的整盘散列值核对完整性。

### Lynx

[原生 Rust 读写](../src/archive/lynx.rs)按 254 字节分块，无压缩、加密或校验码。写入含一行 BASIC 提示，程序数据不作转换。每个文件最多 65,535 块，最多 4096 个文件。主名唯一，限 1–16 个大写英文字母、数字、连字符和内部空格，扩展名为小写 .prg、.seq、.usr。读取目录上限 1 MiB。可以读取带或不带 BASIC 头的归档，REL 提取记录数据，不保留侧扇区或记录长度。兼容末项未声明长度且目录余下为空的文件。拒绝实际数据短于声明长度的文件。

[互读测试](../tests/lynx.rs)使用 [cbmconvert 2.1.7](https://github.com/dr-m/cbmconvert/releases/tag/cbmconvert-2.1.7) 的 Windows 版，安装包 SHA-256 为 `936a61367a0304e23f09d96e5f08c1ffbbc6e275eae4ba280b9c068143dc1652`。将 cbmconvert 加入 PATH，运行 `cargo test --locked --release --test lynx -- --include-ignored`。11 个文件双向核对名称、类型和内容，包括 253、254、255 字节及跨块目录。另用 unarc-rs 检查 128 项目录、空文件和分块边界，并对读 [basic.lnx 和 bare.lnx](https://github.com/mkrueger/unarc-rs/tree/51c06b434995940b64b1b5e2f6b97d5f1b19680d/tests/lynx)。尚未在 Commodore 真机上验证。


### D64

[Commodore 1541 读写器](../src/archive/d64.rs)参考 [D64 扇区、目录和块位图布局](https://www.theflatnet.de/pub/cbm/65xx/text/d64.html)。写入标准 35 磁道、174,848 字节的无压缩数据盘。第 18 磁道保留给位图与目录，其余 664 个数据块每块可用 254 字节。单个文件最多 168,656 字节。每个文件的块数单独向上取整，空文件也占一块。最多 144 个单层文件，主名规则同 T64，不同类型也不能同主名。按小写扩展名 `.prg`、`.seq` 或 `.usr` 写入对应类型，完整保留内容，不判断程序是否可执行。

读取验证通用 35 磁道的空闲块计数及分配位、文件和目录链。40 和 42 磁道仅验证标准镜像追加空白磁道的布局，不检查扩展区的非标准位图。可选的扇区错误表须全部为 1。按 PETSCII 显示规则转换名称，名称内的斜杠转换为下划线，再检查可移植路径和重名。读取 REL 数据链可提取内容，不恢复随机访问记录语义。镜像没有逐文件校验和，部分位翻转无法发现。不创建 REL、保护盘或带错误表的镜像。

- `cargo test --locked --release --test d64` 调用 unarc-rs 0.8.1 独立验证输出，覆盖完整目录、满盘、跨块、缺卷和损坏拒绝。
- `cargo test --locked --release --lib external_archives` 交叉读取该依赖自带的 `d64/test.d64`。样本随附说明记录了 VICE c1541 和 cbmconvert 的制作步骤，包含空 SEQ、REL、大小写名称及第二目录扇区。核对 10 个文件的内容。
- Linux 运行 `cargo test --locked --release --test interoperability d64_exchange -- --ignored`，用 [cbmconvert](https://manpages.debian.org/testing/cbmconvert/cbmconvert.1.en.html) 的 `-N -d` 提取本程序输出，再读取 `-n -D4` 创建的镜像。

### 磁盘镜像及其他格式

[软盘镜像测试](../tests/floppy.rs) 使用 dsk-floppy 0.2.2 交叉解码 MSA、IMD、D88、普通 TD0 和 CQM，并反向检查 MSA 和 D88。[D88 结构说明](https://www.pc98.org/project/doc/d88.html)用于核对磁道偏移和扇区标志。D88 双向测试用独立实现编码的 1440 KiB 2HD 镜像和本项目创建的 720 KiB 2DD 镜像，还覆盖旧磁道表与交错扇区。样本由测试生成。文件系统由 fatfs 写入、unarc-rs 读取。IMD 参考 [ImageDisk 手册第 6 节](https://oldcomputers.dyndns.org/public/pub/manuals/imd.pdf#page=29)。尚未验证真实软驱或复古硬件。

MacBinary III 和 BinHex 4.0 接受数据文件和可选的同名非空 `.rsrc`，只使用用户显式提供的路径。按上文 AppleSingle 的命令重建参考程序并运行 [apple 测试](../tests/apple.rs)，使用 newtua-mac 0.1.1 分别验证 5 份输出，数据分支长度为 1、127、128、129、65,537 字节，资源分支多 3 字节。另测空数据分支、重音字符、空资源拒绝、截断与单独提取。[MCP 测试](../tests/mcp.rs)覆盖两种格式的数字分卷。

[BinHex 测试](../tests/binhex.rs)使用 binhex-rs 0.1.1 的两份外部 HQX 样本，并由该库独立验证本程序写出的文件。离线供应商目录可通过 `BINHEX_FIXTURES` 指定样本路径。

[MacBinary 规范](https://files.stairways.com/other/macbinaryii-standard-info.txt)对应的回归包括双分支、头部 CRC 和截断，另有两个外部 `.sit.bin` 样本覆盖经典和 SIT5。

[StuffIt 测试](../tests/stuffit.rs) 使用 stuffit 0.4.2 源码包内的 SIT5 方法 0、13 和经典方法 3 样本。经典方法 1 采用 [RLE90](https://github.com/MacPaw/XADMaster/blob/master/XADRLE90Handle.m) 规则，由 Linux unar 交叉验证写入。使用该库生成 SIT5 方法 0、13、14、15 双分支样本。另测头校验、损坏后清理及第三方解码。其他方法仍需扩大样本覆盖。

[ZPAQ 互读测试](../tests/zpaq.rs) 使用 [zpaq 7.15](https://github.com/zpaq/zpaq/releases/tag/7.15) 的 `s0.0`、`s0.0c1.1` 和 `s0.0c64.1.255`。覆盖跨块续写、空文件和目录。仅识别受支持的模型描述，程序不执行归档内的字节码。[日志格式](https://mattmahoney.net/dc/zpaq206.pdf)测试包括上游方法 0、1、2 的样本、跨版本片段复用、删除、截断和反向提取本项目的前后两次快照。另对七代自建日志逐版比较目录、长度和字节，反读上游两代日志的首版和末版。仅覆盖这些样本使用的模型。

| 格式 | 已接入的实现 | 可复查的验证 |
| --- | --- | --- |
| PNA | [本项目的 Rust 实现](../src/archive/pna.rs) | [与上游 0.42.0 互读](../tests/pna.rs)。普通和固实模式均验证原生分卷双向互读。写入 Deflate，读取 Store、Deflate、Zstandard、XZ。上游 CLI 只用于验证。逐块检查 CRC，拒绝截断、链接和未知关键块 |
| LZOP | [rust-lzo1x](https://github.com/antimatter-studios/rust-lzo1x) | 单段 LZO1X、头及块校验，Linux 使用独立 lzop 命令行互读 |
| LZF | [lzf-rust](https://github.com/xorgy/lzf-rust) | ZV 流、原始块向量、压缩流回读、截断拒绝。尚未对照 liblzf 命令行 |
| LZFSE | [lzfse_rust](https://github.com/shampoofactory/lzfse_rust) | 原始块向量、可压缩数据与截断检查。尚未对照 Apple 的命令行 |
| Bzip3 | [bzip3-rs](https://github.com/ing-systems/bzip3-rs) | BZ3v1 流，4 份上游 CLI 样本、CRC、块上限。尚未运行独立的 C 版 CLI |
| SWM、ESD | [atlas-wim](https://github.com/05Narwhal/atlas-wim)、[ms-compress](https://github.com/CaddyGlow/ms-compress) 及本项目的分卷与固实容器实现 | [wimlib 双向互读](../tests/wim_variants.rs)。不覆盖启动部署、加密 ESD 或所有 Windows 元数据 |
| ZIP64 | [zip](https://github.com/zip-rs/zip2) 及本项目的跨卷目录转换 | [加密小分卷与超过 4 GiB 的 5 卷样本](../tests/zip64.rs)，由 7-Zip 检查大样本 |

单文件流和 TAR、CPIO 通过有界管道传递数据。把块大小、解压总量、路径和取消检查放在引擎中，外部工具只参与独立验证。每次增加格式时要验证空输入、不可压缩数据、正常压缩、多卷和损坏文件。独立工具或样本未验证的项目在表中单列。

## 检索方式与边界

2026-12-26，按[20 条检索式](github-queries.txt)查询 GitHub 公开非 fork 仓库。按星标排序，Rust 限定查询逐页收集，单条至多 1,000 项，跨语言查询取首 100 项。共取 35 页、2,486 条命中。按仓库全名去重并保留命中的查询行号。该范围不能覆盖全部公开项目或全球所有格式。

候选表含归档工具、编解码库、实验实现以及同名的非相关项目。GitHub 返回明确 SPDX 标识的条目有 1,413 个，其余为空或 NOASSERTION。检索结果不等同于许可审核、代码安全检查或应用支持。检索工具只读取公开元数据。请根据对应版本的 LICENSE、实现和测试再次评估。

下一步优先核查 ZPAQ 更多模型、StuffIt 变体和老式磁盘镜像样本。比如 [omnizip-rs](https://github.com/omnizip/omnizip-rs) 的 omnizip-zpaq 0.21.136 使用自有容器头，当前没有把它作为标准 .zpaq 处理。项目名含 Rust 也可能依赖 C/C++，接入前核对编译特性、传递依赖和源文件。

## 复现

- `cargo run --locked --release --example formats` 输出当前版本的格式表。
- `cargo run --locked --release --example codec_sources` 从本机 Cargo 缓存收集选定的源码包，核对锁文件中的 SHA-256，生成 `target/spacelibre-zip-codecs-版本号.zip`。ZIP 保留原始 .crate 文件及索引，解包后按各自的许可使用。它不包含全部界面依赖或 GitHub 仓库的提交历史。
- `cargo run --locked --release --example survey` 调用 GitHub CLI 查询元数据。缓存位于 `target/survey`，在干净工作区运行可重新抓取。仓库改名、上下架和排序变化会改变结果。
- 变更通过格式化、Clippy、发布版测试后递增补丁版本，分别提交到 Git。三平台构建按同一提交核对，保留[版本记录](../CHANGELOG.md)。

## CPCEMU DSK 和 EDSK

[镜像结构](https://www.cpcwiki.eu/index.php/Format%3ADSK_disk_image_file_format)区分固定磁道长度的标准 DSK 和带磁道长度表的扩展 EDSK。扇区按编号重排，仅处理完整、正常状态、统一 512 字节的扇区。用后缀选写入布局，读取时根据头部判别。写入 FAT12 时两种容器都用 80 柱面、双面、每磁道 9 扇区。不支持弱扇区、多份数据、变长扇区、缺失磁道和保护盘。容器没有数据校验和。

额外解析 40 磁道单面、每磁道 9 扇区的 AMSDOS Data 和带类型 0 描述的 Spectrum +3DOS。仅接受 CP/M 用户 0、1 KiB 分配块和 64 项目录。提取时保留[AMSDOS 程序头](https://www.cpcwiki.eu/imgs/b/bc/S968se09.pdf)或 +3DOS 文件头。按可识别头部的长度截去记录填充。无头文件保留完整的 128 字节记录。没有推断文本结束符、执行程序或恢复已删除的条目。

[互读测试](../tests/edsk.rs)运行命令为 `cargo test --release --locked --test edsk`。开发依赖 [format198x-amstrad-cpc-dsk 0.1.6](https://docs.rs/format198x-amstrad-cpc-dsk/0.1.6/) 以 MIT 或 Apache-2.0 授权，生成两种系统的标准盘和扩展盘，另对 FAT12 反转扇区顺序重新编码。用 dsk-floppy 和 fatfs 独立读回两个布局的文件。覆盖跨目录项文件、按名称提取、重复分配、路径越界、设备名、状态标志、截断和缺卷。数据来自独立库生成的样本，尚无真实硬件互读记录。

## TeleDisk 与 CopyQM 复核

参考 [TeleDisk 扇区结构](https://old-file-viewer.bobpritchett.com/docs/teledisk-format/)和 [CopyQM 头部布局](https://rio.early8bitz.de/cqm/cqm-format.pdf)。[固定样本](https://github.com/danifunker/rusty-backup/tree/19f2af3745c5175b2d41973fbb3bbf95af370dd9/tests/fixtures/td0-cqm)的普通 TD0 与 CQM 由 libdsk 1.5.9 生成，不含文件系统。把解开 Zstandard 外层的 `plain.td0`、`packed.td0` 和 `disk.cqm` 所在目录设为环境变量 `DSK_FIXTURES`，运行 `cargo test --release --locked --lib libdsk_reference -- --ignored`。检查三份扇区解码结果逐字节一致，且符合发布者记录的 720 KiB SHA-256。其中 `packed.td0` 由样本库使用自有程序对 `plain.td0` 进行 LZHUF 编码，属于额外的独立样本。

另用 `cargo test --release --locked --test floppy` 验证 FAT12 文件、目录、外部库解码以及损坏拒绝。TD0 支持大写 TD 和小写 td（2.x），按连续磁道顺序读取，扇区方法 0、1 和方法 2 的字面量及 2/4 字节模式。[LZHUF 实现](../src/archive/lzhuf.rs)使用 4 KiB 字典和自适应 Huffman 编码。四档 TD0 写入均通过 dsk-floppy 0.2.2 解码并读取 FAT12 文件，另测全部 4,096 种距离、字典重叠、模型重建、截断、追加数据、数字分卷缺失和提取清理。要求完整的四字节磁道结束标记和零填充，1.x 高级压缩与原生多盘集不在范围内。CQM 只处理完整柱面和从 1 起始的扇区，校验头部与 CopyQM 专用 CRC，不能保证检测所有位翻转。
