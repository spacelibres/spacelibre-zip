//! Exercise the shipped server over stdio, without linking a second copy of the MCP SDK.
use serde_json::{Value, json};
use spacelibre_zip::archive::FORMATS;
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::Path,
    process::{Child, Command, Stdio},
    sync::mpsc,
    time::Duration,
};

struct Client {
    child: Child,
    replies: mpsc::Receiver<String>,
    id: u64,
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl Client {
    fn new(root: &Path, write: bool) -> Self {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_spacelibre-zip-mcp"));
        cmd.arg("--root").arg(root);
        if write {
            cmd.arg("--allow-write");
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let (tx, replies) = mpsc::channel();
        let output = child.stdout.take().unwrap();
        std::thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut client = Self {
            child,
            replies,
            id: 0,
        };
        let init=client.rpc("initialize",json!({"protocolVersion":"2025-11-25","clientInfo":{"name":"interop","version":"1"},"capabilities":{}}));
        assert_eq!(init["result"]["protocolVersion"], "2025-11-25", "{init}");
        assert_eq!(
            init["result"]["serverInfo"]["version"],
            env!("CARGO_PKG_VERSION")
        );
        writeln!(
            client.child.stdin.as_mut().unwrap(),
            "{}",
            json!({"jsonrpc":"2.0","method":"notifications/initialized"})
        )
        .unwrap();
        assert!(client.rpc("ping", json!({}))["result"].is_object());
        client
    }
    fn rpc(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        writeln!(
            self.child.stdin.as_mut().unwrap(),
            "{}",
            json!({"jsonrpc":"2.0","id":self.id,"method":method,"params":params})
        )
        .unwrap();
        let line = self.replies.recv_timeout(Duration::from_secs(45)).unwrap();
        let v: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(v["jsonrpc"], "2.0");
        assert_eq!(v["id"], self.id, "{v}");
        v
    }
    fn call(&mut self, name: &str, args: Value) -> Value {
        self.rpc("tools/call", json!({"name":name,"arguments":args}))
    }
    fn ok(&mut self, name: &str, args: Value) -> Value {
        let response = self.call(name, args.clone());
        assert_eq!(
            response["result"]["isError"], false,
            "{name} {args} {response}"
        );
        let data = response["result"]["structuredContent"].clone();
        assert!(data.is_object());
        data
    }
    fn denied(&mut self, name: &str, args: Value) {
        let response = self.call(name, args);
        assert!(
            response["error"].is_object() || response["result"]["isError"] == true,
            "{response}"
        );
    }
}

#[test]
fn every_writable_suffix_round_trips_over_stdio() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    let data = b"spacelibre\nMCP\0test";
    fs::write(root.join("note.bin"), data).unwrap();
    let mut c = Client::new(root, true);
    let tools = c.rpc("tools/list", json!({}));
    assert_eq!(tools["result"]["tools"].as_array().unwrap().len(), 5);
    let caps = c.ok("archive_formats", json!({}));
    assert_eq!(caps["allow_write"], true);
    let pna = c.ok("archive_formats", json!({"suffix":".PNA"}));
    assert_eq!(pna["formats"].as_array().unwrap().len(), 1);
    assert_eq!(pna["formats"][0]["profile"]["write"], json!(["deflate"]));
    assert_eq!(pna["formats"][0]["profile"]["solid"], true);
    assert_eq!(pna["formats"][0]["profile"]["native_split"], true);
    c.ok(
        "archive_create",
        json!({"inputs":["note.bin"],"output":"backup.zpaq","journal":true}),
    );
    fs::write(root.join("note.bin"), b"changed").unwrap();
    c.ok("archive_create",json!({"inputs":["note.bin"],"output":"backup2.zpaq","journal":true,"previous":"backup.zpaq"}));
    fs::write(root.join("note.bin"), data).unwrap();
    assert_eq!(
        c.ok("archive_test", json!({"archive":"backup2.zpaq"}))["snapshot"],
        2
    );
    let first = json!({"archive":"backup2.zpaq","snapshot":1});
    let page = c.ok("archive_inspect", first.clone());
    assert_eq!(page["snapshot_count"], 2);
    assert_eq!(page["history"][0]["snapshot"], 1);
    assert_eq!(page["entries"][0]["size"], data.len());
    assert_eq!(c.ok("archive_test", first)["snapshot"], 1);
    let saved = c.ok(
        "archive_extract",
        json!({"archive":"backup2.zpaq","snapshot":1,"entries":["note.bin"]}),
    );
    assert_eq!(
        fs::read(
            root.join(saved["directory"].as_str().unwrap())
                .join("note.bin")
        )
        .unwrap(),
        data
    );
    c.denied(
        "archive_inspect",
        json!({"archive":"backup2.zpaq","history_offset":3}),
    );
    c.denied(
        "archive_test",
        json!({"archive":"backup2.zpaq","snapshot":0}),
    );
    c.denied(
        "archive_extract",
        json!({"archive":"backup2.zpaq","snapshot":3,"all":true}),
    );
    for extra in [
        json!({"journal":true,"part_bytes":4096}),
        json!({"previous":"backup.zpaq"}),
        json!({"journal":true,"previous":"../bad.zpaq"}),
    ] {
        let mut q = extra;
        q["inputs"] = json!(["note.bin"]);
        q["output"] = json!("invalid.zpaq");
        c.denied("archive_create", q);
    }
    let created=c.ok("archive_create",json!({"inputs":["note.bin"],"output":"native.pna","part_bytes":4096,"split":"pna","solid":true}));
    assert_eq!(created["open_path"], "native.part1.pna");
    assert!(created["manifest"].is_null());
    c.ok("archive_test", json!({"archive":"native.part1.pna"}));
    c.denied(
        "archive_create",
        json!({"inputs":["note.bin"],"output":"bad.zip","part_bytes":4096,"split":"pna"}),
    );
    fs::write(root.join("lengthy-name.txt"), "x").unwrap();
    c.denied(
        "archive_create",
        json!({"inputs":["lengthy-name.txt"],"output":"bad.arc"}),
    );
    c.denied(
        "archive_create",
        json!({"inputs":["note.bin"],"output":"bad.pak"}),
    );
    for level in [0, 1, 6, 9] {
        let lzx = format!("level{level}.lzx");
        c.ok(
            "archive_create",
            json!({"inputs":["note.bin"],"output":lzx,"level":level}),
        );
        assert_eq!(
            c.ok("archive_test", json!({"archive":lzx}))["read_complete"],
            true
        );
        let name = format!("level{level}.arc");
        c.ok(
            "archive_create",
            json!({"inputs":["note.bin"],"output":name,"level":level}),
        );
        assert_eq!(
            c.ok("archive_test", json!({"archive":name}))["read_complete"],
            true
        );
    }
    let fork = (0..16385).map(|i| i as u8).collect::<Vec<_>>();
    fs::write(root.join("note.bin.rsrc"), &fork).unwrap();
    for ext in ["macbin", "hqx"] {
        let fmt = c.ok("archive_formats", json!({"suffix":ext}));
        assert_eq!(fmt["formats"][0]["single_file"], false);
        let made=c.ok("archive_create",json!({"inputs":["note.bin.rsrc","note.bin"],"output":format!("pair.{ext}"),"part_bytes":4096}));
        let path = &made["open_path"];
        let list = c.ok("archive_inspect", json!({"archive":path}));
        assert_eq!(list["entry_count"], 2);
        assert_eq!(
            c.ok("archive_test", json!({"archive":path}))["read_complete"],
            true
        );
        let out = c.ok(
            "archive_extract",
            json!({"archive":path,"entries":["note.bin.rsrc"]}),
        );
        let dir = root.join(out["directory"].as_str().unwrap());
        assert!(fs::read(dir.join("note.bin.rsrc")).unwrap() == fork);
        assert!(!dir.join("note.bin").exists());
    }
    for name in ["alias.sq2", "alias.qqq"] {
        c.denied(
            "archive_create",
            json!({"inputs":["note.bin"],"output":name}),
        );
    }
    c.denied(
        "archive_create",
        json!({"inputs":["lengthy-name.txt"],"output":"bad.sq"}),
    );
    c.denied(
        "archive_create",
        json!({"inputs":["note.bin"],"output":"bad.t64"}),
    );
    for (suffix, key, value) in [
        ("d64", "write", json!(["prg", "seq", "usr"])),
        ("d64", "write_data_blocks", json!(664)),
        ("lnx", "write", json!(["prg", "seq", "usr"])),
        ("lnx", "compressed", json!(false)),
        (
            "dms",
            "max_method_by_level",
            json!([0, 1, 1, 1, 2, 2, 3, 3, 4, 4]),
        ),
        ("applesingle", "optional_explicit_pair", json!(true)),
        ("cpt", "write", json!(["rle8182"])),
        ("cpt", "flat", json!(false)),
        ("cpt", "cpt_resource_forks", json!(true)),
        ("macbin", "optional_explicit_pair", json!(true)),
        ("hqx", "empty_resource_allowed", json!(false)),
        ("appledouble", "resource_only", json!(true)),
        ("rpm", "write", json!(["cpio", "cpio.gz"])),
        ("rpm", "scripts", json!(false)),
        ("ace", "write", json!(["store", "lz77"])),
        ("ace", "max_write_path_bytes", json!(255)),
        ("dms", "write_tracks", json!(80)),
        ("adf", "write_filesystem", json!("OFS")),
        ("hdf", "write_image_bytes", json!(4194304)),
        ("atr", "write_layouts", json!(["dos20s", "dos25", "dos20d"])),
        ("atr", "default_layout", json!("auto")),
        ("lzx", "write", json!([0, 2])),
        ("uc2", "write", json!([3])),
        ("hyp", "write", json!(["ST", "HP"])),
        ("ice", "write", json!(["LH1"])),
        ("pi9", "write", json!(["ICE!"])),
        ("pi9", "max_literal_run", json!(33037)),
        ("ice", "checksum", json!(false)),
        ("ice", "stored_filename", json!(false)),
        (".HYP", "verified_version", json!("0x25")),
        ("sqz", "read", json!([0, 1, 2, 3, 4])),
        ("sqz", "write", json!([0, 1])),
        (".J", "verified_presets", json!([1, 2, 3, 4])),
        ("j", "write", json!([])),
        ("ha", "write", json!([0, 1, 2, 14])),
        ("ha", "ha_hsc", json!(true)),
        ("ha", "max_hsc_write_bytes", json!(16777216)),
        ("ha", "read", json!([0, 1, 2, 14])),
        ("lzx", "read_merged", json!(true)),
        ("lzx", "write_merged", json!(false)),
        ("t64", "compressed", json!(false)),
        ("t64", "write", json!(["prg"])),
        ("t64", "max_write_files", json!(63)),
        ("sq", "write", json!(["sq"])),
        ("sq", "read", json!(["sq", "sq2"])),
        ("msa", "write_image_bytes", json!(737280)),
        ("arc", "write", json!([2, 3, 4, 8, 9])),
        ("zoo", "write", json!([0, 1, 2])),
        ("zoo", "flat_files_only", json!(true)),
        ("zoo", "lh5_max_bytes", json!({"6":4194304,"9":16777216})),
        ("arc", "flat_files_only", json!(true)),
        ("imd", "write_image_bytes", json!(1474560)),
        ("d88", "write_image_bytes", json!(737280)),
        ("td0", "write_image_bytes", json!(737280)),
        ("td0", "advanced_lzhuf", json!(true)),
        ("cqm", "write_image_bytes", json!(737280)),
        ("edsk", "write_image_bytes", json!(737280)),
        (".DSK", "compressed", json!(false)),
        ("img", "filesystem", json!("FAT12")),
        ("sit", "max_write_name_bytes", json!(31)),
        ("zpaq", "journaling", json!(true)),
    ] {
        let reply = c.ok("archive_formats", json!({"suffix":suffix}));
        assert_eq!(reply["formats"][0]["profile"][key], value);
    }
    c.denied(
        "archive_create",
        json!({"inputs":["note.bin"],"output":"bad.zip","solid":true}),
    );
    c.ok(
        "archive_create",
        json!({"inputs":["note.bin"],"output":"plain.dsk"}),
    );
    assert!(
        fs::read(root.join("plain.dsk"))
            .unwrap()
            .starts_with(b"MV - CPCEMU")
    );
    c.ok("archive_test", json!({"archive":"plain.dsk"}));
    c.denied(
        "archive_extract",
        json!({"archive":"plain.dsk","parent":"../","all":true}),
    );
    c.denied(
        "archive_create",
        json!({"inputs":["note.bin"],"output":"../outside.edsk"}),
    );
    c.ok(
        "archive_create",
        json!({"inputs":["note.bin"],"output":"solid.pna","solid":true,"part_bytes":4096}),
    );
    c.ok("archive_test", json!({"archive":"solid.pna.001"}));
    c.ok(
        "archive_create",
        json!({"inputs":["note.bin"],"output":"advanced.td0","level":9}),
    );
    assert!(
        fs::read(root.join("advanced.td0"))
            .unwrap()
            .starts_with(b"td")
    );
    c.ok("archive_test", json!({"archive":"advanced.td0"}));
    c.denied(
        "archive_extract",
        json!({"archive":"advanced.td0","parent":"../","all":true}),
    );
    c.denied(
        "archive_create",
        json!({"inputs":["note.bin"],"output":"../bad.td0","level":9}),
    );
    c.denied(
        "archive_create",
        json!({"inputs":["note.bin"],"output":"bad.td0","level":8}),
    );
    let advanced = c.ok(
        "archive_extract",
        json!({"archive":"advanced.td0","entries":["note.bin"]}),
    );
    assert_eq!(
        fs::read(
            root.join(advanced["directory"].as_str().unwrap())
                .join("note.bin")
        )
        .unwrap(),
        data
    );
    c.ok(
        "archive_create",
        json!({"inputs":["note.bin"],"output":"hsc.ha","ha_hsc":true}),
    );
    assert_eq!(fs::read(root.join("hsc.ha")).unwrap()[4], 0x22);
    assert_eq!(
        c.ok("archive_test", json!({"archive":"hsc.ha"}))["read_complete"],
        true
    );
    c.denied(
        "archive_create",
        json!({"inputs":["note.bin"],"output":"bad.ha","ha_hsc":true,"level":9}),
    );
    c.denied(
        "archive_create",
        json!({"inputs":["note.bin"],"output":"bad.zip","ha_hsc":true}),
    );
    let rows = caps["formats"].as_array().unwrap();
    let program = [&[1, 8][..], data].concat();
    fs::write(root.join("DEMO.prg"), &program).unwrap();
    fs::write(root.join("ATARI.BIN"), data).unwrap();
    for (layout, len) in [
        ("auto", 92176),
        ("dos20s", 92176),
        ("dos25", 133136),
        ("dos20d", 183952),
    ] {
        let name = format!("{layout}.atr");
        c.ok(
            "archive_create",
            json!({"inputs":["ATARI.BIN"],"output":name,"atr_layout":layout}),
        );
        assert_eq!(fs::metadata(root.join(name)).unwrap().len(), len);
    }
    c.denied(
        "archive_create",
        json!({"inputs":["ATARI.BIN"],"output":"bad.zip","atr_layout":"auto"}),
    );
    c.denied(
        "archive_create",
        json!({"inputs":["note.bin"],"output":"bad.atr"}),
    );
    let parts = c.ok(
        "archive_create",
        json!({"inputs":["ATARI.BIN"],"output":"parts.atr","atr_layout":"dos25","part_bytes":4096}),
    );
    assert_eq!(parts["manifest"], "parts.atr.parts.json");
    assert_eq!(parts["volumes"], 33);
    assert_eq!(
        c.ok("archive_test", json!({"archive":parts["open_path"]}))["read_complete"],
        true
    );
    assert_eq!(rows.len(), FORMATS.len());
    for (row, fmt) in rows.iter().zip(FORMATS) {
        assert_eq!(row["suffix"], fmt.suffix);
        assert_eq!(row["create"], fmt.writable());
        let (input, expected) = if matches!(fmt.suffix, "atr" | "uc2") {
            ("ATARI.BIN", data.as_slice())
        } else if fmt.kind == spacelibre_zip::archive::Kind::AppleDouble {
            fs::write(root.join("note.rsrc"), data).unwrap();
            ("note.rsrc", data.as_slice())
        } else if matches!(fmt.suffix, "t64" | "d64" | "lnx") {
            ("DEMO.prg", program.as_slice())
        } else {
            ("note.bin", data.as_slice())
        };
        let name = format!("{input}.{}", fmt.suffix);
        let args = json!({"inputs":[input],"output":name});
        if !fmt.writable() {
            c.denied("archive_create", args);
            assert!(!root.join(name).exists());
            continue;
        }
        assert_eq!(c.ok("archive_create", args)["open_path"], name);
        assert_eq!(
            c.ok("archive_inspect", json!({"archive":name}))["entries"][0]["name"],
            input
        );
        assert_eq!(
            c.ok("archive_test", json!({"archive":name}))["read_complete"],
            true
        );
        let dir = c.ok("archive_extract", json!({"archive":name,"all":true}));
        let out = root.join(dir["directory"].as_str().unwrap()).join(input);
        assert_eq!(fs::read(out).unwrap(), expected, "{name}");
    }
}

#[test]
fn permissions_selection_paging_and_integrity() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("工作区");
    fs::create_dir(&root).unwrap();
    fs::write(temp.path().join("outside"), b"external").unwrap();
    fs::write(root.join("a.txt"), b"one").unwrap();
    fs::write(root.join("乙.txt"), b"two").unwrap();
    let write = json!({"inputs":["a.txt","乙.txt"],"output":"out.zip"});
    let mut ro = Client::new(&root, false);
    let tools = ro.rpc("tools/list", json!({}));
    let tools = tools["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 3);
    assert!(
        tools
            .iter()
            .all(|t| t["annotations"]["readOnlyHint"] == true)
    );
    ro.denied("archive_create", write.clone());
    assert!(!root.join("out.zip").exists());
    let mut c = Client::new(&root, true);
    for path in [
        "../outside",
        "..\\outside",
        "C:/outside",
        "/outside",
        "a.txt:ads",
        "NUL",
        "//server/share",
    ] {
        c.denied("archive_create", json!({"inputs":[path],"output":"x.zip"}));
        c.denied(
            "archive_create",
            json!({"inputs":["a.txt"],"output":format!("{path}/x.zip")}),
        );
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(temp.path(), root.join("link")).unwrap();
        c.denied(
            "archive_create",
            json!({"inputs":["link/outside"],"output":"x.zip"}),
        );
        c.denied(
            "archive_create",
            json!({"inputs":["a.txt"],"output":"link/x.zip"}),
        );
    }
    c.denied(
        "archive_create",
        json!({"inputs":["a.txt"],"output":"x.zip","password":"never"}),
    );
    c.denied(
        "archive_create",
        json!({"inputs":["a.txt"],"output":"x.zip","split":"zip64"}),
    );
    c.denied(
        "archive_create",
        json!({"inputs":["a.txt"],"output":"x.tar","level":9}),
    );
    assert!(!root.join("x.zip").exists());
    c.ok("archive_create", write.clone());
    c.denied("archive_create", write);
    let page = ro.ok("archive_inspect", json!({"archive":"out.zip","limit":1}));
    assert_eq!(page["next_offset"], 1);
    let end = ro.ok("archive_inspect", json!({"archive":"out.zip","offset":1}));
    assert_eq!(end["entries"][0]["name"], "乙.txt");
    assert!(end["next_offset"].is_null());
    let args = json!({"archive":"out.zip","entries":["乙.txt"]});
    ro.denied("archive_extract", args.clone());
    for invalid in [
        json!({"entries":[]}),
        json!({"entries":["乙.txt","missing"]}),
        json!({"all":true,"entries":["乙.txt"]}),
        json!({"all":true,"parent":".."}),
    ] {
        let mut request = invalid;
        request["archive"] = json!("out.zip");
        c.denied("archive_extract", request);
    }
    assert!(!root.join("out").exists());
    let out = c.ok("archive_extract", args);
    assert_eq!(out["entry_count"], 1);
    assert!(!root.join("out/a.txt").exists());
    assert_eq!(fs::read(root.join("out/乙.txt")).unwrap(), b"two");
    let second = c.ok("archive_extract", json!({"archive":"out.zip","all":true}));
    assert_eq!(second["directory"], "out (1)");
    assert!(root.join("out (1)/a.txt").is_file());
    assert!(!root.join("out/a.txt").exists());
    fs::write(root.join("bad.zip"), b"corrupt").unwrap();
    c.denied("archive_test", json!({"archive":"bad.zip"}));
    c.denied("archive_extract", json!({"archive":"bad.zip","all":true}));
    assert!(!root.join("bad").exists());
}

#[test]
fn compact_pro_pairs_and_directory_selection() {
    let t = tempfile::tempdir().unwrap();
    let root = t.path();
    fs::create_dir_all(root.join("Docs/empty")).unwrap();
    let bytes = (0..=255).cycle().take(16000).collect::<Vec<u8>>();
    fs::write(root.join("Docs/Guide"), b"document").unwrap();
    fs::write(root.join("Docs/Guide.rsrc"), &bytes).unwrap();
    let mut c = Client::new(root, true);
    c.denied(
        "archive_create",
        json!({"inputs":["Docs"],"output":"wrong.zip","cpt_resource_forks":true}),
    );
    c.denied(
        "archive_create",
        json!({"inputs":["Docs/Guide.rsrc"],"output":"orphan.cpt","cpt_resource_forks":true}),
    );
    assert!(!root.join("orphan.cpt").exists());
    let made=c.ok("archive_create",json!({"inputs":["Docs"],"output":"manual.cpt","part_bytes":4096,"cpt_resource_forks":true}));
    assert_eq!(made["manifest"], "manual.cpt.parts.json");
    assert!(made["volumes"].as_u64().unwrap() > 1);
    let path = &made["open_path"];
    let inspected = c.ok("archive_inspect", json!({"archive":path}));
    assert_eq!(inspected["entry_count"], 4);
    assert_eq!(
        c.ok("archive_test", json!({"archive":path}))["read_complete"],
        true
    );
    let extracted = c.ok(
        "archive_extract",
        json!({"archive":path,"entries":["Docs/Guide.rsrc"]}),
    );
    let dest = root.join(extracted["directory"].as_str().unwrap());
    assert_eq!(fs::read(dest.join("Docs/Guide.rsrc")).unwrap(), bytes);
    assert!(!dest.join("Docs/Guide").exists());
}

#[test]
fn split_and_missing_volumes() {
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path();
    fs::write(root.join("large"), vec![42; 150000]).unwrap();
    let mut c = Client::new(root, true);
    for mode in ["auto", "z01", "zip64"] {
        let out=c.ok("archive_create",json!({"output":format!("{mode}.zip"),"inputs":["large"],"level":0,"part_bytes":65536,"split":mode}));
        assert_eq!(out["volumes"], 3);
        if mode == "auto" {
            assert_eq!(out["manifest"], "auto.zip.parts.json");
            assert!(root.join("auto.zip.parts.json").is_file());
        }
        let query = json!({"archive":out["open_path"]});
        assert_eq!(c.ok("archive_test", query.clone())["volumes"], 3);
        fs::remove_file(root.join(if mode == "auto" {
            "auto.zip.002".into()
        } else {
            format!("{mode}.z02")
        }))
        .unwrap();
        c.denied("archive_test", query);
    }
}
