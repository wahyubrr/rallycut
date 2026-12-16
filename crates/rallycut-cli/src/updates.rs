//! Never execute remote content. Only link to version tags under our repository.
use super::Result;
use reqwest::blocking::Client;
use semver::Version;
use serde_json::{json, Value};
use std::time::Duration;

const API: &str = "https://api.github.com/repos/wahyubrr/rallycut/releases?per_page=100";
const PAGE: &str = "https://github.com/wahyubrr/rallycut/releases";

fn compatible(asset: &Value) -> bool {
    let Some(name) = asset["name"].as_str() else {
        return false;
    };
    let name = name.to_ascii_lowercase();
    let os = std::env::consts::OS;
    let arch = match std::env::consts::ARCH {
        "aarch64" => &["arm64", "aarch64"][..],
        "x86_64" => &["x64", "x86_64", "amd64"][..],
        _ => return false,
    };
    name.contains(os)
        && arch.iter().any(|a| name.contains(a))
        && (name.ends_with(".zip") || name.ends_with(".tar.gz") || name.ends_with(".dmg"))
}

pub fn check(beta: bool) -> Result<()> {
    let client = Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent(concat!("RallyCut/", env!("CARGO_PKG_VERSION")))
        .build()?;
    let response = client
        .get(API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .map_err(|_| "Could not reach GitHub. Check your connection and try again.")?;
    if !response.status().is_success() {
        return Err(format!(
            "GitHub returned HTTP {}. Try again later.",
            response.status().as_u16()
        )
        .into());
    }
    let releases: Vec<Value> = serde_json::from_reader(response)?;
    let current = Version::parse(env!("CARGO_PKG_VERSION"))?;
    let latest = releases
        .iter()
        .filter_map(|r| {
            if r["draft"] != false || (!beta && r["prerelease"] != false) {
                return None;
            }
            let tag = r["tag_name"].as_str()?;
            let version = Version::parse(tag.strip_prefix('v').unwrap_or(tag)).ok()?;
            if (!beta && !version.pre.is_empty()) || !r["assets"].as_array()?.iter().any(compatible)
            {
                return None;
            }
            Some((version, tag, r))
        })
        .max_by(|a, b| a.0.cmp_precedence(&b.0));
    let result = match latest {
        Some((v, tag, r)) => json!({
            "available":v.cmp_precedence(&current).is_gt(),
            "version":v.to_string(),
            "url":format!("{PAGE}/tag/{tag}"),
            "notes":r["body"].as_str().unwrap_or("").chars().take(6000).collect::<String>()
        }),
        None => json!({"available":false,"version":"","notes":"","url":PAGE}),
    };
    println!("{result}");
    Ok(())
}
