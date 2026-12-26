//! Refresh metadata with "cargo run --example survey". Requires GitHub CLI.
//! This utility never clones, builds, or executes any repository in the search.
use serde::Deserialize;
use std::{collections::BTreeMap, fs, process::Command};

type Item = (String, Option<String>, Option<String>, bool, u64);
#[derive(Deserialize)]
struct Page {
    total: usize,
    incomplete: bool,
    items: Vec<Item>,
}
fn page(i: usize, n: usize, q: &str) -> Page {
    let cache = if n == 1 {
        format!("target/survey/{i}.json")
    } else {
        format!("target/survey/{i}-{n}.json")
    };
    let data = if let Ok(s) = fs::read(&cache) {
        s
    } else {
        let result=Command::new("gh").args(["api","-X","GET","search/repositories","-f",&format!("q={q} fork:false"),"-f","sort=stars","-f","per_page=100","-f",&format!("page={n}"),"--jq","{total:.total_count,incomplete:.incomplete_results,items:[.items[]|[.full_name,.language,.license.spdx_id,.archived,.stargazers_count]]}"]).output().expect("GitHub CLI");
        assert!(
            result.status.success(),
            "query {i} page {n} {}",
            String::from_utf8_lossy(&result.stderr)
        );
        result.stdout
    };
    let page: Page = serde_json::from_slice(&data).unwrap();
    assert!(!page.incomplete, "incomplete query {i}, page {n}");
    fs::write(cache, data).unwrap();
    page
}
fn main() {
    fs::create_dir_all("target/survey").unwrap();
    let mut repos = BTreeMap::new();
    let mut hits = 0;
    for (i, q) in include_str!("../docs/github-queries.txt")
        .lines()
        .enumerate()
    {
        let i = i + 1;
        let mut n = 1;
        loop {
            let result = page(i, n, q);
            hits += result.items.len();
            for (name, lang, license, archived, _) in result.items {
                assert!(
                    name.split('/').count() == 2
                        && name
                            .bytes()
                            .all(|c| c.is_ascii_alphanumeric() || b"_./-".contains(&c))
                );
                let row = repos.entry(name).or_insert_with(|| {
                    (
                        lang.unwrap_or_default(),
                        license.unwrap_or_default(),
                        archived,
                        Vec::new(),
                    )
                });
                if row.3.last() != Some(&i) {
                    row.3.push(i);
                }
            }
            if !q.contains("language:Rust") || n * 100 >= result.total.min(1000) {
                break;
            }
            n += 1;
        }
        eprintln!("query {i} / {n} pages");
    }
    let mut index = String::from("repository\tlanguage\tgithub_spdx\tarchived\tquery_numbers\n");
    let mut identified = 0;
    for (name, (lang, license, archived, queries)) in &repos {
        let list = queries
            .iter()
            .map(usize::to_string)
            .collect::<Vec<_>>()
            .join(",");
        if !license.is_empty() && license != "NOASSERTION" {
            identified += 1;
        }
        index.push_str(&format!(
            "https://github.com/{name}\t{lang}\t{license}\t{archived}\t{list}\n"
        ));
    }
    println!(
        "hits {hits}, unique {}, SPDX reported {identified}",
        repos.len()
    );
    fs::write("docs/github-candidates.tsv", index).unwrap();
}
