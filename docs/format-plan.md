# 格式兼容性迭代计划

[版本记录](../CHANGELOG.md)说明已交付的变化。[可执行格式表](formats.tsv)来自程序注册表，列出当前操作入口。[样本与互读记录](README.md)说明验证到了哪一层。本页跟踪尚未解决的部分，不计入格式数量。

[新增格式调查与验收顺序](format-research.md) 记录本轮 GitHub 来源、3D 资产和 Google 压缩实现。

## 交接记录

| 已交付 | 可复查证据 | 仍需补齐 |
|---|---|---|
| 0.1.18 PNA 原生分卷 | [普通与固实双向互读、缺卷、错序、CRC](../tests/pna.rs) | 更多原生卷命名、不同分卷工具样本、Zstd 和 XZ 写入 |
| 0.1.19、0.1.23 ZPAQ 日志备份 | [七代快照逐版恢复、上游双向验证与损坏](../tests/zpaq.rs) | 更多模型、E8/E9 过滤器和中断日志救援 |
| 0.1.20 StuffIt | [SIT5 双分支 0/13/14/15、经典 RLE90](../tests/stuffit.rs) | 更多真实旧版软件样本、非连续索引、资源分支回写、SITX |
| 0.1.21 MacBinary | [双分支、CRC 和截断](../src/archive/macbinary.rs)及两份 .sit.bin | 辅助头、Finder 属性 |
| 0.1.22 BinHex 4.0 | [外部样本与独立解码](../tests/binhex.rs) | 大文件流式解码、更多邮件封装样本 |
| 0.1.24 D88 | [独立工具生成和解码、两种磁道表、交错编号及损坏拒绝](../tests/floppy.rs) | 实机样本、非 FAT12 系统、混合扇区、多盘和保护盘 |
| 0.1.25、0.1.26 TeleDisk 和 CopyQM | [普通 TD0、2.x 高级 TD0 与 CQM 的原始扇区比对](../src/archive/floppy/sydex.rs)与[四档独立解码和文件提取](../tests/floppy.rs) | 1.x LZW、更多压缩模式、原生多盘集、省略柱面、真实软件互读 |
| 0.1.27 CPCEMU DSK/EDSK | [两种布局 FAT12 互读、AMSDOS 和 +3DOS 的多段文件、异常磁道和目录测试](../tests/edsk.rs) | CP/M 写入、其他用户区、保护盘、真实硬件样本 |
| 0.1.28 ARC | [方法 2、3、4、8、9 分别交叉解码，验证大小、CRC、路径和缺卷](../tests/arc.rs)及[外部样本](../src/archive/tests.rs) | 早期固定码表方法 5 至 7、PAK 扩展、非 ASCII 文件名和实机样本 |
| 0.1.29 ZOO | [存储、LZD、LH5、目录链校验、分片和损坏测试](../tests/zoo.rs)及[三份外部样本](../src/archive/tests.rs) | 长文件名、目录层次、历史版本、目录 CRC 告警展示和 13 位 LZD 真实样本 |
| 0.1.30 SQ | [独立解码、时间戳、CP/M 填充、路径与异常树测试](../tests/sq.rs)及[SQ、SQ2 两份外部样本](../src/archive/tests.rs) | SQ2 日期后两个字节的语义尚未确定，暂不写入。继续收集扩展名片段、历史字符集及原始工具样本 |
| 0.1.31 T64 | [PRG 独立解码、地址边界、目录损坏、选择提取和缺卷](../tests/t64.rs)及[两份外部镜像](../src/archive/tests.rs) | 写入限普通 PRG。带磁带头的记录、FRZ 快照、更多 PETSCII 名称和模拟器实测待补 |
| 0.1.32 D64 | [35 磁道独立解码、满盘、满目录、链损坏测试](../tests/d64.rs)和[外部镜像](../src/archive/tests.rs) | REL 写入、扩展磁道分配表、非标准 DOS、保护盘及实机样本 |
| 0.1.33 ATR | [三种 DOS 2 数据盘、满盘、分片、损坏检查](../tests/atr.rs)和[外部镜像逐字节重建](../src/archive/tests.rs) | MyDOS、SpartaDOS 写入，更多真实启动盘、非标准布局和全空文件样本 |
| 0.1.34 Amiga LZX | [模式 0、2 写入与损坏测试](../tests/lzx.rs)、[外部合并流读取](../src/archive/tests.rs)及 [Linux unar 互读用例](../tests/interoperability.rs) | 合并流写入、对齐偏移与编码树复用写入、更多原始 Amiga 样本 |
| 0.1.35 Amiga LZX 互读修复 | [嵌套目录与末尾空文件](../tests/lzx.rs)、[unar 逐文件验证](../tests/interoperability.rs) | 部分工具将单独的空目录标记当作空文件，或遗漏仅有空文件的归档 |
| 0.1.36 HA | [CPY、ASC、目录、CRC、原版工具互读](../tests/ha.rs)和[原版三种方法样本](../src/archive/tests.rs) | HSC 解码过程配额和写入、更多平台名称与元数据、扩大独立提取比对 |
| 0.1.37 HA HSC | [限长解码、自动比选、指定 HSC、HA 0.999 双向验证](../tests/ha.rs) | 非 ASCII 文件名、其他平台的系统属性和更多原始软件样本 |
| 0.1.38 DOS JAR | [十份样本、固实块、分包校验与损坏回归](../src/archive/tests/dos_jar.rs) | 头部 0x18、0x24 语义与原版写入互读待确认，保持只读 |
| 0.1.39 UC2 | [方法 3 写入、独立提取与四档互读](../tests/uc2.rs)、[向量与路径](../src/archive/uc2/tests.rs) | 原版 DOS 工具、显式树写入、更多差分样本、损坏保护区、长名、修订和 Turbo |
| 0.1.40 SQZ | [存储、方法 1 编码与独立读取](../tests/sqz.rs)、[六个外部样本和路径拒绝](../src/archive/tests.rs) | 原版 SQZ.EXE 提取、方法 2–4 写入、注释与其他平台时间格式 |
| 0.1.41 Hyper | [ST/HP 选择、损坏和分片](../tests/hyp.rs)、[满表保留](../src/archive/hyp/codec/tests.rs)与 [116 个文件独立解码](../tests/dos_boundaries.rs) | 原版 HYPER.EXE 互读、其他版本样本、路径和系统属性 |
| 0.1.42 DOS ICE | [LH1 流式压缩、独立提取与边界](../tests/ice.rs)和 [TD0 共用编解码器回归](../tests/floppy.rs) | 原版 DOS 工具互读及更多存量样本。格式本身无校验码 |
| 0.1.43 Atari Pack-Ice | [字节流写入、字流及位平面读取测试](../tests/pack_ice.rs)和 [Ancient 交叉验证](README.md#atari-pack-ice) | 早期版本真实样本、更多图片变体及原版编码器互读 |
| 0.1.44 Lynx | [cbmconvert 双向交换、分块与路径测试](../tests/lynx.rs)，支持 PRG、SEQ、USR 无压缩写入 | REL、DEL 仅读取。未验证真机 |
| 0.1.45 Amiga ADF、HDF | [OFS DD、平面 FFS 双向互读与损坏测试](../tests/amiga.rs) | 不写 RDB 分区、启动代码、DOS2–5 和非 512 字节块。尚未验证真机 |
| 0.1.46 Amiga DMS | [五种方法和两种容量的 xDMS 互读](../tests/dms.rs)，[四份外部样本整盘或磁道核对](README.md#amiga-dms) | HEAVY1、HEAVY2 仅解码。未写入附件、加密或稀疏轨道 |
| 0.1.47 ACE | [非固实 ACE 1.0 存储、LZ77 和独立提取](../tests/ace.rs)，两份外部样本互读 | 旧代码页、固实压缩、原生分卷及更多 ACE 2.0 方法待验收 |
| 0.1.48 RPM | [v4 数据包、CPIO/Gzip、元数据和 libarchive 互读](../tests/rpm.rs) | 源码包只读，未提供签名和安装脚本 |
| 0.1.49 AppleSingle、AppleDouble | [v1/v2 分支读取、v2 写入及独立读取器验证](../tests/apple.rs) | AppleDouble 仅资源分支，Finder 属性与扩展属性未还原，不自动配对相邻文件 |
| 0.1.50 解压输出 | [文件和目录占用、取消、并发目标保护及分阶段错误](../src/archive/extraction.rs) | 旧日志无法确认失败阶段。持续占用可能导致临时目录清理失败 |
| 0.1.51 MacBinary III、BinHex 4.0 | [双分支写入、分卷、选择提取和独立验证](../tests/apple.rs) | 资源分支长度为零时无法表达存在性，显式输入空资源文件会被拒绝 |
| 0.1.52 Compact Pro | [单卷 RLE 读写、LZH 读取、分支 CRC 和独立读取](../tests/cpt.rs) | LZH 编码、原生分卷、加密待补 |
| 0.1.53 Compact Pro | [多层目录、空目录、资源分支配对和互读](../tests/cpt.rs) | 配对要求两个非空分支。未验证原版应用和仅含资源分支的创建 |
| 0.1.54 桌面分发 | [安装、更新和快捷压缩](install.md) | 未增加格式数。[经典 StuffIt 外部样本](https://sembiance.com/fileFormatSamples/archive/sit/) 初筛 17 份，7 份完整校验通过，4 份目录记录长度非零、5 份外层资源分支、1 份非法路径被拒。下一步先核对 LOOPDELO.SIT 和 blackfor.sit 的目录区间与 CRC。保留路径检查 |

## Windows 稳定性跟踪

0.1.49 首轮 `cargo test --release --locked --test dos_boundaries -- --ignored` 的 `uc2_sizes` 在 `unpack` 返回系统错误 5。使用相同二进制和样本重新执行通过，尚未定位具体的文件操作。此前 D88 和 KOERPER.PI9 也出现过间歇性拒绝访问。0.1.50 已复现 Windows 打开的文件或目录句柄阻止改名，分别返回 5 和 32。新增分阶段诊断和限次重试。旧日志没有阶段信息，继续跟踪复发。

## 待办顺序

1. 已完成 ZPAQ 快照列表和按版本恢复。新增、删除、重命名、修改、无变化和空目录逐版对比。截断事务拒绝恢复，源归档保持不变。
2. 已完成 D88、普通 TD0、TeleDisk 2.x 高级 TD0、CQM、CPCEMU DSK/EDSK 的 FAT12 子集。TeleDisk 1.x LZW 尚缺独立样本，单独收集。CP/M 写入需先确定 8.3 文件名、程序头、记录填充和精确长度的处理。继续第 3 步未完成项并推进第 4 步。
3. 缩小只读差距。已交付 ARC、ZOO 常用方法和经典 SQ。T64 已支持普通 PRG 写入。D64 已支持 35 磁道数据盘。ATR 已支持三种 DOS 2 数据盘。Amiga LZX 已支持模式 0、2 分文件写入。HA 已实现 CPY、ASC、HSC 读写和解码配额。DOS JAR 目前只读。UC2 已支持单层短文件名与 Ultra 方法 3 写入。SQZ 已支持方法 0、1 写入。Hyper 已支持 ST、HP 读写。DOS ICE 已支持 LH1 流式读写。Atari Pack-Ice 已修复反向引用并支持 ICE! 写入。Lynx 已支持 PRG、SEQ、USR 存储。ADF、HDF 支持两种无压缩数据盘写入。DMS 已支持五种编码写入。ACE 已支持非固实方法 0、1。RPM 已支持 v4 无脚本数据包。继续收集 DOS JAR 原版互读证据，缺少原版验证时先推进经典 Mac 格式。每项说明哪些方法压缩、哪些仅存储。软件包须单独验证目录结构与元数据。
4. 已交付 AppleSingle 和 AppleDouble 资源分支。已交付 Compact Pro 单卷 RLE 读写、目录与资源分支配对写入和 LZH 读取。接下来收集 MacZip、StuffIt 变体的外部样本。覆盖重复名称、空分支、目录、中文和不可编码名称，不能静默丢失资源分支。
5. 补主流归档及镜像的变体。按用户文件和独立样本优先处理编码、分卷互读、大目录、固实选择性提取、损坏诊断、内存上限及取消响应。按相同硬件和数据集记录性能，保留不占优势的结果。
6. 扩充候选池。复查[公开代码候选清单](github-candidates.tsv)，另查标准、博物馆样本库和原始工具。按容器版本、编码方法、分卷方式归类。新发现的独立格式继续入队，别名和组合单列。缺少规格、授权或样本时记录具体缺口，推进其他有证据的项目。

## 每次验收

- 查阅相应版本的规范、参考实现与许可证。记录来源、版本、特性、样本来源和实际操作。应用执行路径保持 Rust，外部程序只用于验证。
- 测试创建、查看、测试、完整与选择性提取，覆盖空文件、随机数据、重复内容、大文件和分卷。读写两向优先使用独立工具，明确标记只有自测的一向。
- 检查截断、错误校验、路径越界、重复名称、异常声明长度、解压配额、取消、失败清理以及已有文件保护。没有内容校验的格式要注明边界。
- 同步注册表、格式说明、桌面提示、MCP 能力和 Skill。运行发布版测试和 Clippy，验证成功后单独提交补丁版本。跟踪三平台构建、实际互读和成品校验。
- 更新交接记录和剩余缺口。未解决的项保持可见。已知样本全部通过只能证明这些样本通过，不能据此声称覆盖全球所有格式。
