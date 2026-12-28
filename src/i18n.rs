use crate::archive::Error;
use serde::{Deserialize, Serialize};

// The original language names are preserved for settings compatibility.
use std::sync::OnceLock;
macro_rules! languages {
    ($arg:ident; $($lang:ident => $code:literal),*; $($extra:ident => ($tag:literal,$label:literal),)*) => {
        #[derive(Debug,Clone,Copy,PartialEq,Serialize,Deserialize)]
        pub enum Lang { Hans,Hant,En,Ja,$($lang,)* $(#[serde(rename=$tag)] $extra,)* }
        impl Lang {
            pub const ALL: &'static [Self] = &[Self::Hans,Self::Hant,Self::En,Self::Ja,$(Self::$lang,)* $(Self::$extra,)*];
            pub fn code(self)->&'static str {
                match self { Self::Hans=>"zh-CN",Self::Hant=>"zh-TW",Self::En=>"en", Self::Ja=>"ja", $(Self::$lang=>$code,)* $(Self::$extra=>$tag,)* }
            }
            pub fn global(self) -> Option<&'static str> {
                match self {
                    $(Self::$extra=>{
                        static DATA:OnceLock<String>=OnceLock::new();
                        Some(DATA.get_or_init(||unpack_table(include_bytes!(concat!(env!("OUT_DIR"),"/",$tag,".deflate")))))
                    },)*
                    _=>None,
                }
            }
            fn catalog(self, $arg: Key)->Option<&'static str>{
                Some(match self {
                    Self::Hans|Self::Hant|Self::En|Self::Ja=>return None,
                    $(Self::$lang=>include!(concat!(env!("CARGO_MANIFEST_DIR"),"/src/locales/", $code, ".rs")),)*
                    $(Self::$extra if matches!($arg,Key::Language)=>$label,)*
                    _=>self.global()?.split('\t').nth($arg as usize).expect("validated catalog"),
                })
            }
        }
    }
}
fn unpack_table(data: &[u8]) -> String {
    use std::io::Read;
    let mut text = String::new();
    flate2::read::DeflateDecoder::new(data)
        .read_to_string(&mut text)
        .expect("embedded translation");
    text
}
macro_rules! global_languages {
    ($key:ident; $($extra:tt)*)=>{languages! { $key;
    Ko => "ko",
    Es => "es",
    Pt => "pt",
    Fr => "fr",
    De => "de",
    It => "it",
    Ru => "ru",
    Uk => "uk",
    Ar => "ar",
    Hi => "hi",
    Tr => "tr",
    Id => "id",
    Vi => "vi",
    Th => "th",
    Nl => "nl",
    Pl => "pl",
    Fa => "fa",
    He => "he",
    Sv => "sv",
    Ms => "ms",
    Bn => "bn",
    Ur => "ur",
    El => "el",
    Ro => "ro",
    Cs => "cs",
    Fi => "fi",
    Da => "da",
    Hu => "hu"; $($extra)*
    }}
}
include!(concat!(env!("OUT_DIR"), "/languages.rs"));
macro_rules! strings {
    ($($key:ident: $cn:literal,$tw:literal,$en:literal,$ja:literal;)*) => {
        #[derive(Debug,Clone,Copy)]
        #[allow(dead_code, reason="installer and desktop use different keys in the same catalog")]
        pub enum Key { $($key,)* }
        #[allow(dead_code)]
        impl Key { pub const ALL: &[Key] = &[$(Self::$key,)*]; }
        impl Lang {
            pub fn t(self, key: Key) -> &'static str {
                if let Some(value)=self.catalog(key) {return value;}
                match key { $(Key::$key => [$cn,$tw,$en,$ja][self as usize],)* }
            }
        }
    };
}
strings! {
    Install:"安装 SpaceLibre ZIP 并添加右键压缩？安装后自动打开。自动下载变化的部分，空闲时自动重启。","安裝 SpaceLibre ZIP 並加入右鍵壓縮？安裝後自動開啟。自動下載變更的部分，閒置時自動重新啟動。","Install SpaceLibre ZIP with right-click compression? It opens after installation. Downloads changes automatically and restarts when idle.","SpaceLibre ZIP と右クリック圧縮をインストールしますか？完了後に起動します。変更分を自動で取得し、待機時に再起動します。";
    QuickZip:"压缩到 ZIP · SpaceLibre","壓縮至 ZIP · SpaceLibre","Compress to ZIP · SpaceLibre","ZIP に圧縮 · SpaceLibre";
    InstallFailed:"安装失败","安裝失敗","Installation failed","インストールに失敗しました";
    UpdateFailed:"更新失败，保留原版本","更新失敗，保留原版本","Update failed. Version kept.","更新失敗。現行版を保持";
    UpdatesOn:"自动更新已开启，单击检查，右键关闭","自動更新已開啟，按一下檢查，右鍵關閉","Auto-update on. Click to check, right-click to disable.","自動更新オン。クリックで確認、右クリックでオフ";
    UpdatesOff:"单击开启自动更新","按一下開啟自動更新","Click to enable automatic updates.","クリックで自動更新を有効化";
    Upgrade:"点击升级","點選升級","Click to upgrade","クリックして更新";
    Updating:"正在更新","正在更新","Updating","更新中";
    Waiting:"等待空闲后重启","等待閒置後重新啟動","Restarting when idle","待機時に再起動";
    Language:"简体中文","繁體中文","English","日本語";
    Theme:"主题","主題","Theme","テーマ";
    Home:"主页","首頁","Home","ホーム";
    Title:"压缩与解压","壓縮與解壓縮","Pack & unpack","圧縮と展開";
    Hint:"拖入压缩包直接打开，或拖入文件和文件夹进行压缩。","拖入壓縮檔直接開啟，或拖入檔案和資料夾進行壓縮。","Drop an archive to open it, or drop files to pack them.","書庫をドロップして開くか、ファイルを追加して圧縮します。";
    Open:"打开压缩包","開啟壓縮檔","Open archive","書庫を開く";
    Create:"新建压缩包","建立壓縮檔","New archive","書庫を作成";
    Recent:"最近打开","最近開啟","Recent archives","最近開いた書庫";
    Clear:"清空记录","清除紀錄","Clear history","履歴を消去";
    Empty:"打开或创建的压缩包会显示在这里","開啟或建立的壓縮檔會顯示在這裡","Archives you open or create will appear here","開いた書庫や作成した書庫がここに表示されます";
    Ready:"就绪","就緒","Ready","準備完了";
    Name:"名称","名稱","Name","名前";
    Size:"大小","大小","Size","サイズ";
    Packed:"压缩后","壓縮後","Packed","圧縮後";
    Items:"项","項","items","項目";
    Selected:"已选","已選","Selected","選択中";
    Search:"搜索压缩包","搜尋壓縮檔","Search archive","書庫内を検索";
    Nothing:"没有匹配的文件","找不到符合的檔案","No matching files","一致するファイルがありません";
    Blank:"此压缩包为空","此壓縮檔是空的","Empty archive","空の書庫です";
    Extract:"全部解压","全部解壓縮","Extract all","すべて展開";
    ExtractSome:"解压选中项","解壓縮所選項目","Extract selected","選択項目を展開";
    Check:"测试压缩包","測試壓縮檔","Test archive","書庫をテスト";
    Checked:"测试通过","測試通過","Test passed","テストに合格しました";
    Done:"解压完成","解壓縮完成","Extraction complete","展開が完了しました";
    Created:"压缩完成","壓縮完成","Archive created","圧縮が完了しました";
    Folder:"打开文件夹","開啟資料夾","Show folder","フォルダーを開く";
    Target:"选择解压位置，将自动新建子文件夹","選擇解壓縮位置，將自動建立子資料夾","Choose a location for a new subfolder","展開先を選択してください（サブフォルダーを作成）";
    Files:"添加文件","新增檔案","Add files","ファイルを追加";
    AddFolder:"添加文件夹","新增資料夾","Add folder","フォルダーを追加";
    Drop:"拖入文件或文件夹","拖入檔案或資料夾","Drop files or folders here","ファイルやフォルダーをドロップ";
    Level:"压缩级别","壓縮等級","Compression","圧縮レベル";
    Tape:"T64 无压缩，最多 63 个 .prg 文件。主名限 1 至 16 个大写英文字母、数字、连字符或内部空格。","T64 無壓縮，最多 63 個 .prg 檔案。主檔名限 1 至 16 個大寫英文字母、數字、連字號或內部空格。","Uncompressed T64, up to 63 .prg files. Use 1–16 uppercase letters, digits, hyphens or internal spaces before .prg.","T64 は非圧縮で .prg を最大 63 個格納。拡張子の前は英大文字・数字・ハイフン・途中の空白で 1～16 文字です。";
    PrgRange:"PRG 需两字节加载地址及数据，加载地址加数据长度不可超过 65535","PRG 需兩位元組載入位址及資料，載入位址加資料長度不可超過 65535","PRG requires a two-byte load address and data. Address plus data length must be at most 65535.","PRG には 2 バイトのロードアドレスとデータが必要です。アドレスとデータ長の合計は 65535 以下です。";
    AtrAuto:"自动选最小盘","自動選最小磁碟","Smallest fit","最小サイズを自動選択";
    AtrHint:"ATR 无压缩数据盘，最多 64 个单层文件。8.3 文件名只用大写英文字母、数字和下划线。","ATR 無壓縮資料磁碟，最多 64 個單層檔案。8.3 檔名限大寫英文字母、數字和底線。","Uncompressed ATR data disk. Up to 64 files, no folders. Use 8.3 names with uppercase ASCII letters, digits and underscores.","非圧縮の ATR データディスク。最大 64 ファイル、フォルダー不可。8.3 形式の名前には半角英大文字、数字、下線のみ使用できます。";
    RpmData:"RPM v4 数据包，无签名和安装脚本。安装路径位于 /opt 下的独立目录。最多 8192 项、原文共 64 MiB，路径最多 1024 字节。","RPM v4 資料套件，無簽章及安裝指令碼。安裝路徑位於 /opt 下的獨立目錄。最多 8192 項、原文共 64 MiB，路徑最多 1024 位元組。","Unsigned RPM v4 data package under a dedicated /opt directory, without scripts. Up to 8192 entries, 64 MiB of input and 1024 bytes per path.","RPM v4 データパッケージ。署名とスクリプトはなく、/opt 配下の専用ディレクトリを使用。最大 8192 項目、入力合計 64 MiB、パスは 1024 バイトまで。";
    AppleForkHint:"AppleSingle 接受一个数据文件，可另选同名 .rsrc。AppleDouble 仅接受一个 .rsrc。主名限 1–255 个 Mac Roman 字节。","AppleSingle 接受一個資料檔，可另選同名 .rsrc。AppleDouble 僅接受一個 .rsrc。主檔名限 1–255 個 Mac Roman 位元組。","AppleSingle takes a file and optionally its matching .rsrc. AppleDouble takes one .rsrc only. Use 1–255 Mac Roman bytes for the base name.","AppleSingle はファイルと任意の同名 .rsrc、AppleDouble は .rsrc 1 個のみ。名前は Mac Roman で 1～255 バイト。";
    AceHint:"ACE 1.0 非固实归档。路径限 255 个 ASCII 字节，归档最多 256 MiB。超过 16 MiB 的文件仅存储。","ACE 1.0 非固實封存。路徑限 255 個 ASCII 位元組，封存最多 256 MiB。超過 16 MiB 的檔案僅儲存。","ACE 1.0, non-solid. Up to 255 ASCII bytes per path and 256 MiB per archive. Files above 16 MiB are stored.","ACE 1.0 非ソリッド。パスは ASCII で最大 255 バイト、書庫は最大 256 MiB。16 MiB を超えるファイルは無圧縮です。";
    DmsDisk:"DMS 按容量选择 880 或 1760 KiB OFS 数据盘。每级名称最多 30 个 Latin-1 字节。逐磁道选择较小的编码，最高使用 DEEP。","DMS 依容量選擇 880 或 1760 KiB OFS 資料盤。每層名稱最多 30 個 Latin-1 位元組。逐磁軌選用較小的編碼，最高使用 DEEP。","DMS chooses 880 or 1760 KiB OFS by capacity. Use up to 30 Latin-1 bytes per name. Tracks use the smallest candidate up to DEEP.","DMS は容量に応じて 880 または 1760 KiB の OFS を選択。各階層の名前は Latin-1 で最大 30 バイト。トラックごとに DEEP までの候補から最小の方式を選びます。";
    AmigaDisk:"ADF 写入 880 KiB OFS，HDF 写入 4 MiB 无分区 FFS。名称最多 30 个 Latin-1 字节。无压缩，不可引导。","ADF 寫入 880 KiB OFS，HDF 寫入 4 MiB 無分割區 FFS。名稱最多 30 個 Latin-1 位元組。無壓縮，不可開機。","ADF writes 880 KiB OFS, HDF writes 4 MiB flat FFS. Names up to 30 Latin-1 bytes. Uncompressed data disks without boot code.","ADF は 880 KiB の OFS、HDF は 4 MiB の非分割 FFS で作成。名前は Latin-1 で最大 30 バイト。非圧縮のデータ用で起動不可。";
    CbmLynx:"Lynx 无压缩。最多 4096 个 .prg、.seq 或 .usr 文件。主名限 1–16 个大写字母、数字、连字符或内部空格。","Lynx 無壓縮。最多 4096 個 .prg、.seq 或 .usr 檔案。主檔名限 1–16 個大寫字母、數字、連字號或內部空格。","Lynx stores up to 4096 .prg, .seq or .usr files without compression. Use 1–16 uppercase letters, digits, hyphens or internal spaces.","Lynx は非圧縮で .prg、.seq、.usr を最大 4096 個格納。拡張子の前は英大文字・数字・ハイフン・途中の空白で 1～16 文字です。";
    CbmDisk:"D64 无压缩。最多 144 个 .prg、.seq 或 .usr 文件，共 664 块。主名限 1–16 个大写字母、数字、连字符或内部空格。","D64 無壓縮。最多 144 個 .prg、.seq 或 .usr 檔案，共 664 區塊。主檔名限 1–16 個大寫字母、數字、連字號或內部空格。","Uncompressed D64, 664 blocks, up to 144 .prg, .seq or .usr files. Use 1–16 uppercase letters, digits, hyphens or internal spaces.","D64 は非圧縮、664 ブロックで .prg、.seq、.usr を最大 144 個格納。拡張子の前は英大文字・数字・ハイフン・途中の空白で 1～16 文字です。";
    DosName:"仅限 ASCII 8.3 文件名，每个文件最多 256 MiB","僅限 ASCII 8.3 檔名，每個檔案最多 256 MiB","ASCII 8.3 names only, up to 256 MiB per file","ASCII 8.3 形式のファイル名のみ、各ファイルは 256 MiB までです";
    MacForkHint:"选择一个数据文件，可另选同名非空 .rsrc 文件。","選擇一個資料檔，可另選同名非空 .rsrc 檔案。","Choose a file and optionally its matching nonempty .rsrc file.","データファイルと、必要に応じて同名の空でない .rsrc ファイルを選択します。";
    CptHint:"支持多层目录。每级名称限 31 个 Mac Roman 字节。每个文件含资源分支最多 64 MiB，总计最多 256 MiB。","支援多層目錄。每層名稱限 31 個 Mac Roman 位元組。每個檔案含資源分支最多 64 MiB，合計最多 256 MiB。","Folders supported. Limit each name to 31 Mac Roman bytes, each file including both forks to 64 MiB and the total to 256 MiB.","フォルダーに対応。各階層の名前は Mac Roman 31 バイト、両フォーク合計で各ファイル 64 MiB、全体 256 MiB まで。";
    CptPair:"将同名 .rsrc 文件合并为资源分支","將同名 .rsrc 檔案合併為資源分支","Pair matching .rsrc files as resource forks","同名の .rsrc ファイルをリソースフォークとして結合";
    CptPairHint:"每个 .rsrc 都须与同目录、同名的数据文件一起选入，且两者均非空。","每個 .rsrc 都須與同目錄、同名的資料檔一起選入，且兩者皆不可為空。","Include each .rsrc together with its matching file in the same folder. Neither file may be empty.","各 .rsrc と同じフォルダーにある同名のファイルを一緒に選択してください。どちらも空にはできません。";
    MacName:"文件名限 31 字节 Mac Roman","檔名限 31 位元組 Mac Roman","Names require Mac Roman, up to 31 bytes","名前は Mac Roman で 31 バイトまでです";
    SolidPna:"固实压缩","固實壓縮","Solid compression","ソリッド圧縮";
    Journal:"日志备份","日誌備份","Journal backup","履歴バックアップ";
    Snapshot:"快照","快照","Snapshot","履歴";
    Previous:"选择上次备份","選擇上次備份","Choose previous backup","前回のバックアップを選択";
    ClearBase:"不沿用上次备份","不沿用上次備份","Start a new history","新しい履歴を開始";
    SnapshotHint:"请添加完整快照。未选文件只保留在历史版本中。本程序仅提取最新版。","請加入完整快照。未選檔案只保留在歷史版本中。本程式僅解壓最新版。","Add the full snapshot. Omitted files remain only in history. This app extracts the latest version only.","全ファイルを選択してください。省略したファイルは履歴にのみ残ります。このアプリでは最新版のみ展開できます。";
    SolidHint:"多个文件共用压缩流，提取单个文件也需展开整个块。","多個檔案共用壓縮流，擷取單一檔案也需展開整個區塊。","Files share a stream. Extracting one file requires decoding the entire block.","ファイルをまとめて圧縮します。個別の展開でもブロック全体の復号が必要です。";
    Store:"仅存储","僅儲存","Store","無圧縮";
    Fast:"快速","快速","Fast","高速";
    Standard:"标准","標準","Normal","標準";
    Best:"极限","最高","Best","最高";
    AdvancedTd:"高级 LZHUF","進階 LZHUF","Advanced LZHUF","高度な LZHUF";
    DiskLayout:"磁盘布局","磁碟配置","Disk layout","ディスク構成";
    Encrypt:"设置密码","設定密碼","Set password","パスワードを設定";
    Password:"输入密码","輸入密碼","Enter password","パスワードを入力";
    Confirm:"再次输入密码","再次輸入密碼","Confirm password","パスワードを再入力";
    Save:"保存","儲存","Save","保存";
    Type:"格式","格式","Format","形式";
    FindFormat:"搜索格式或扩展名","搜尋格式或副檔名","Search formats or extensions","形式や拡張子で検索";
    Formats:"支持的格式","支援的格式","Formats","対応形式";
    Single:"此格式仅支持单个文件","此格式僅支援單一檔案","One regular file only","単一ファイル専用";
    Latin:"仅支持 Latin-1 文件名，中文请选 ZIP 或 7Z","僅支援 Latin-1 檔名，中文請選 ZIP 或 7Z","Latin-1 names only. Use ZIP or 7Z for Unicode.","Latin-1 の名前のみ対応。日本語には ZIP か 7Z を選択してください";
    PackIceHint:"Atari Pack-Ice（.pi9）限一个非空文件，最大 32 MiB。无校验码，提取名取自压缩包名。","Atari Pack-Ice（.pi9）限一個非空檔案，最大 32 MiB。無校驗碼，提取名取自壓縮檔名。","Atari Pack-Ice (.pi9) takes one nonempty file up to 32 MiB. No checksum. The archive name determines the output name.","Atari Pack-Ice（.pi9）は空でない 32 MiB 以下の 1 ファイル用です。チェックサムはなく展開名は書庫名から決まります。";
    PackIceRun:"Pack-Ice 无法编码空文件或超过 33,037 字节的连续字面量。","Pack-Ice 無法編碼空檔或超過 33,037 位元組的連續字面值。","Pack-Ice cannot encode an empty file or a literal run longer than 33,037 bytes.","Pack-Ice は空ファイルまたは 33,037 バイトを超える連続リテラルを符号化できません。";
    IceHint:"DOS ICE 使用 LH1 压缩，限一个文件，最大 256 MiB。无校验码，解压文件名取自压缩包名。","DOS ICE 使用 LH1 壓縮，限一個檔案，最大 256 MiB。無校驗碼，解壓檔名取自壓縮檔名。","DOS ICE uses LH1 for one file up to 256 MiB. No checksum. The output name comes from the archive name.","DOS ICE は 256 MiB 以下の 1 ファイルを LH1 で圧縮します。チェックサムはなく、展開名は書庫名から決まります。";
    HypHint:"HYP 限单层 ASCII 8.3 文件名。最多对 16 MiB 的文件尝试 HP 压缩，未缩小时按 ST 存储。","HYP 限單層 ASCII 8.3 檔名。最多對 16 MiB 的檔案嘗試 HP 壓縮，未縮小時以 ST 儲存。","HYP requires flat ASCII 8.3 names. HP is tried up to 16 MiB per file. Otherwise files are stored as ST.","HYP は階層のない ASCII 8.3 形式です。16 MiB 以下で HP 圧縮を試し、縮小しない場合は ST で保存します。";
    SqzHint:"SQZ 限单层 ASCII 8.3 文件名。超过 16 MiB 或压缩后不变小的文件原样存储。","SQZ 限單層 ASCII 8.3 檔名。超過 16 MiB 或壓縮後未變小的檔案原樣儲存。","SQZ requires flat ASCII 8.3 file names. Files over 16 MiB or without compression savings are stored.","SQZ には階層のない ASCII 8.3 形式のファイル名を使用します。16 MiB を超える場合や縮小しない場合は無圧縮で保存します。";
    Uc2Hint:"UC2 只打包单层文件，使用大写 ASCII 8.3 名称，每个文件最多 64 MiB。","UC2 僅封裝單層檔案，使用大寫 ASCII 8.3 名稱，每個檔案最多 64 MiB。","UC2 requires flat files with uppercase ASCII 8.3 names, up to 64 MiB each.","UC2 では階層のない大文字 ASCII 8.3 形式のファイル名を使用します。1 ファイル最大 64 MiB。";
    DosJarHint:"DOS JAR 1.02（.j）只读，固实解码上限 256 MiB。Java .jar 使用 ZIP。","DOS JAR 1.02（.j）唯讀，固實解碼上限 256 MiB。Java .jar 使用 ZIP。","DOS JAR 1.02 (.j) is read-only with a 256 MiB solid decode limit. Java .jar uses ZIP.","DOS JAR 1.02（.j）は読み取り専用。ソリッド展開の上限は 256 MiB です。Java .jar は ZIP です。";
    ForceHsc:"强制用 HSC 压缩非空文件","強制以 HSC 壓縮非空檔案","Force HSC for nonempty files","空でないファイルに HSC を指定";
    HscHint:"每个文件最多 16 MiB，路径限 255 个 ASCII 字节。压缩后可能变大，空文件按原样存储。","每個檔案最多 16 MiB，路徑限 255 個 ASCII 位元組。壓縮後可能變大，空檔案原樣儲存。","Up to 16 MiB per file and 255 ASCII bytes per path. HSC can increase size. Empty files are stored.","1 ファイル 16 MiB、パスは ASCII で 255 バイトまで。圧縮後に大きくなる場合があります。空ファイルは非圧縮です。";
    HaHint:"HA 路径限 255 个 ASCII 字节。单文件最多 256 MiB，超过 16 MiB 时仅存储。最高级别对不超过 4 MiB 的文件也尝试 HSC。","HA 路徑限 255 個 ASCII 位元組。單檔最多 256 MiB，超過 16 MiB 時僅儲存。最高等級對不超過 4 MiB 的檔案也嘗試 HSC。","HA paths are limited to 255 ASCII bytes. Up to 256 MiB per file. Files over 16 MiB are stored directly. Best also tries HSC up to 4 MiB.","HA のパスは ASCII で 255 バイトまで。各ファイルは最大 256 MiB、16 MiB を超える場合は非圧縮で格納します。最高圧縮では 4 MiB まで HSC も試します。";
    AmigaLzx:"每条路径最多 255 个 Latin-1 字节，每个文件最多 256 MiB。未变小的文件原样存储。跨软件保留空目录建议选 ZIP。","每條路徑最多 255 個 Latin-1 位元組，每個檔案最多 256 MiB。未變小的檔案原樣儲存。跨軟體保留空目錄建議選 ZIP。","Up to 255 Latin-1 bytes per path and 256 MiB per file. Files that do not shrink are stored as-is. Use ZIP for portable empty folders.","パスは Latin-1 で 255 バイトまで、ファイルは各 256 MiB まで。圧縮で小さくならない場合はそのまま格納します。他のソフトでも空フォルダーを残すには ZIP を推奨します。";
    CramLimit:"单文件小于 16 MiB，镜像最大 256 MiB","單檔小於 16 MiB，映像上限 256 MiB","Files under 16 MiB, image up to 256 MiB","各ファイルは16 MiB未満、イメージは最大256 MiB";
    Flat:"此格式仅支持文件，不支持目录","此格式只支援檔案，不支援目錄","Files only, no directories","フォルダーは非対応です";
    Multi:"归档","封存檔","Archives","書庫";
    Streams:"单文件","單一檔案","Single file","単一ファイル";
    ReadOnly:"仅解压","僅解壓縮","Extract only","展開のみ";
    Unsupported:"不支持该格式或选项","不支援此格式或選項","Unsupported format or option","未対応の形式またはオプション";
    Choose:"选择格式","選擇格式","Choose format","形式を選択";
    Cancel:"取消","取消","Cancel","キャンセル";
    Ok:"确定","確定","OK","OK";
    Busy:"正在处理","正在處理","Working","処理中";
    OutputPrepare:"无法创建解压临时目录","無法建立解壓暫存目錄","Cannot create the extraction staging folder","展開用の一時フォルダーを作成できません";
    OutputDirectory:"无法创建解压子目录","無法建立解壓子目錄","Cannot create an extracted folder","展開先のサブフォルダーを作成できません";
    OutputCreate:"无法新建解压文件","無法建立解壓檔案","Cannot create an extracted file","展開先のファイルを作成できません";
    OutputWrite:"无法写入解压文件","無法寫入解壓檔案","Cannot write an extracted file","展開先のファイルに書き込めません";
    OutputPublish:"无法将临时目录移动到解压目标","無法將暫存目錄移至解壓目標","Cannot move the temporary folder to the extraction destination","一時フォルダーを展開先に移動できません";
    Cancelled:"已取消","已取消","Cancelled","キャンセルしました";
    Failed:"操作失败","操作失敗","Operation failed","操作に失敗しました";
    Denied:"不支持的路径或链接","不支援的路徑或連結","Unsupported path or link","未対応のパスまたはリンク";
    Duplicate:"文件名冲突","檔名衝突","Conflicting names","名前が重複しています";
    Limit:"超出格式或资源限制","超出格式或資源限制","Format or resource limit exceeded","形式またはリソースの上限を超えました";
    Wrong:"需要密码或密码错误","需要密碼或密碼錯誤","Password required or incorrect","パスワードが必要か、正しくありません";
    SwmLimit:"SWM 按资源分卷，单个大文件可超过设定大小。","SWM 按資源分卷，單個大檔案可超過設定大小。","An SWM part may exceed the target for a single large file.","SWM は大きなファイルがあると指定サイズを超えることがあります。";
    Split:"分卷压缩","分卷壓縮","Split into parts","分割圧縮";
    Parts:"分卷","分卷","Parts","分割数";
    PartSize:"每卷大小，点击数字可输入","每卷大小，按數字可輸入","Click the number to enter the size of each part","数値をクリックして分割サイズを入力";
    Classic:"原生 .z01 分卷，大归档自动使用 ZIP64","原生 .z01 分卷，大歸檔自動使用 ZIP64","Native .z01 volumes, automatic ZIP64 for large archives","ネイティブ .z01 分割、大容量は自動で ZIP64";
    Force64:"强制写入 ZIP64 目录，使用 .z01 分卷","強制寫入 ZIP64 目錄，使用 .z01 分卷","Always write a ZIP64 directory with .z01 volumes","常に ZIP64 ディレクトリで .z01 分割";
    BadVolume:"缺少分卷或分卷损坏","缺少分卷或分卷損壞","Missing or damaged part","分割ファイルが見つからないか破損しています";
    Changed:"文件已更改或大小不匹配","檔案已變更或大小不符","File changed or size mismatch","ファイルが変更されたかサイズが一致しません";
    Exists:"文件已存在，请换一个名称","檔案已存在，請使用其他名稱","File already exists. Choose another name.","同名のファイルがあります。別の名前を指定してください";
}
impl Lang {
    #[allow(dead_code)] // Setup on all platforms, plus Windows desktop settings.
    pub fn shell_labels(self) -> [&'static str; 4] {
        let (_, line) = include_str!("locales/shell.tsv")
            .lines()
            .filter_map(|s| s.split_once('\t'))
            .find(|(code, _)| *code == self.code())
            .expect("shell labels");
        let mut cells = line.split('\t');
        std::array::from_fn(|_| cells.next().expect("shell label"))
    }
    pub fn model_labels(self) -> [&'static str; 4] {
        let (_, line) = include_str!("locales/preview.tsv")
            .lines()
            .filter_map(|s| s.split_once('\t'))
            .find(|(code, _)| *code == self.code())
            .expect("model labels");
        let mut cells = line.split('\t');
        std::array::from_fn(|_| cells.next().expect("model label"))
    }
    pub fn rtl(self) -> bool {
        matches!(
            self.code(),
            "ar" | "he" | "fa" | "ur" | "ckb" | "yi" | "ps" | "sd" | "ug" | "bal"
        )
    }
    pub fn from_tag(tag: &str) -> Option<Self> {
        let normalized = tag
            .split(['.', '@'])
            .next()?
            .trim()
            .replace('_', "-")
            .to_ascii_lowercase();
        let mut parts = normalized.split('-');
        let primary = match parts.next()? {
            "zh" => {
                let mut traditional = false;
                for part in parts {
                    match part {
                        "hant" => return Some(Self::Hant),
                        "hans" => return Some(Self::Hans),
                        "hk" | "mo" | "tw" => traditional = true,
                        p if p.len() == 1 => break,
                        _ => {}
                    }
                }
                return Some(if traditional { Self::Hant } else { Self::Hans });
            }
            "iw" => "he",
            "jw" => "jv",
            "fil" => "tl",
            "in" => "id",
            other => other,
        };
        Self::ALL
            .iter()
            .copied()
            .find(|lang| lang.code().split('-').next() == Some(primary))
    }
}
impl Default for Lang {
    fn default() -> Self {
        sys_locale::get_locales()
            .find_map(|s| Self::from_tag(&s))
            .unwrap_or(Self::En)
    }
}
impl Lang {
    pub fn error(self, e: &Error) -> String {
        use Key::*;
        match e {
            Error::Unsafe(s) => format!("{} · {s}", self.t(Denied)),
            Error::Duplicate(s) => format!("{} · {s}", self.t(Duplicate)),
            Error::SingleFile => self.t(Single).into(),
            Error::Unsupported => self.t(Unsupported).into(),
            Error::LatinOnly(s) => format!("{} · {s}", self.t(Latin)),
            Error::ArcName(s) | Error::ZooName(s) | Error::SqName(s) => {
                format!("{} · {s}", self.t(DosName))
            }
            Error::MacName(s) => format!("{} · {s}", self.t(MacName)),
            Error::D64Name(s) => format!("{} · {s}", self.t(CbmDisk)),
            Error::LynxName(s) => format!("{} · {s}", self.t(CbmLynx)),
            Error::AmigaName(s) => format!("{} · {s}", self.t(AmigaDisk)),
            Error::AppleFork => self.t(AppleForkHint).into(),
            Error::MacFork => self.t(MacForkHint).into(),
            Error::CptFork => self.t(CptPairHint).into(),
            Error::AceName(s) => format!("{} · {s}", self.t(AceHint)),
            Error::AtrName(s) => format!("{} · {s}", self.t(AtrHint)),
            Error::Uc2Name(s) => format!("{} · {s}", self.t(Uc2Hint)),
            Error::SqzName(s) => format!("{} · {s}", self.t(SqzHint)),
            Error::HypName(s) => format!("{} · {s}", self.t(HypHint)),
            Error::PackIceRun => self.t(PackIceRun).into(),
            Error::HaName(s) => format!("{} · {s}", self.t(HaHint)),
            Error::PrgName(s) => format!("{} · {s}", self.t(Tape)),
            Error::PrgAddress(s) => format!("{} · {s}", self.t(PrgRange)),
            Error::FlatOnly => self.t(Flat).into(),
            Error::Limit => self.t(Limit).into(),
            Error::Password => self.t(Wrong).into(),
            Error::Cancelled => self.t(Cancelled).into(),
            Error::Volume(n) => format!("{} · {n}", self.t(BadVolume)),
            Error::Changed => self.t(Changed).into(),
            Error::Exists => self.t(Exists).into(),
            Error::Output(stage, e) => {
                use crate::archive::OutputStage;
                let key = match stage {
                    OutputStage::Prepare => OutputPrepare,
                    OutputStage::Directory => OutputDirectory,
                    OutputStage::Create => OutputCreate,
                    OutputStage::Write => OutputWrite,
                    OutputStage::Publish => OutputPublish,
                };
                format!("{} · {e}", self.t(key))
            }
            Error::Other(s) => format!("{} · {s}", self.t(Failed)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn desktop_languages_match_website() {
        let web = include_str!("../tools/site/public/languages.js");
        let mut codes: Vec<_> = web
            .lines()
            .filter_map(|s| s.strip_prefix('\'')?.split_once("':").map(|p| p.0))
            .collect();
        codes.sort_unstable();
        let mut desktop: Vec<_> = Lang::ALL.iter().map(|l| l.code()).collect();
        desktop.sort_unstable();
        assert_eq!(desktop, codes);
        assert_eq!(Lang::ALL.len(), 228);
        assert_eq!(
            desktop
                .iter()
                .map(|s| s.split('-').next().unwrap())
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            227
        );
        for &lang in Lang::ALL {
            assert_eq!(Lang::from_tag(lang.code()), Some(lang));
            assert!(lang.model_labels().iter().all(|s| !s.is_empty()));
            assert!(lang.shell_labels().iter().all(|s| !s.trim().is_empty()));
            if let Some(data) = lang.global() {
                assert_eq!(data.split('\t').count(), Key::ALL.len() + 8);
            }
            assert_eq!(
                serde_json::from_str::<Lang>(&serde_json::to_string(&lang).unwrap()).unwrap(),
                lang
            );
            for &key in Key::ALL {
                assert!(!lang.t(key).trim().is_empty(), "{lang:?} {key:?}");
            }
        }
        for (tag, expected) in [
            ("zh_HK.UTF-8", Lang::Hant),
            ("zh-Hans-TW", Lang::Hans),
            ("ZH-hant", Lang::Hant),
            ("pt_BR", Lang::Pt),
            ("iw-IL", Lang::He),
            ("in-ID", Lang::Id),
            ("ur-PK", Lang::Ur),
        ] {
            assert_eq!(Lang::from_tag(tag), Some(expected));
        }
        assert_eq!(Lang::from_tag("unknown"), None);
    }
}
