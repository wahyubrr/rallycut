//! Release selection and signed, platform-specific update downloads.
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

fn update_token() -> Option<String> {
    if let Ok(token) = std::env::var("RALLYCUT_GITHUB_TOKEN") {
        return (!token.trim().is_empty()).then(|| token.trim().to_owned());
    }
    // Finder launches don't normally include Homebrew in PATH.
    #[cfg(target_os = "macos")]
    for path in ["/opt/homebrew/bin/gh", "/usr/local/bin/gh"] {
        if let Ok(output) = std::process::Command::new(path)
            .args(["auth", "token", "--hostname", "github.com"])
            .output()
        {
            if output.status.success() {
                let token = String::from_utf8(output.stdout).ok()?;
                return (!token.trim().is_empty()).then(|| token.trim().to_owned());
            }
        }
    }
    None
}

fn github_get(
    client: &Client,
    url: &str,
    token: Option<&str>,
    accept: &str,
) -> Result<reqwest::blocking::Response> {
    let mut request = client.get(url).header("Accept", accept);
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    let response = request
        .send()
        .map_err(|_| "Could not reach GitHub. Check your connection and try again.")?;
    let status = response.status().as_u16();
    match status {
        200..=299 => Ok(response),
        429 | 403 if status == 429 || response.headers().get("x-ratelimit-remaining").is_some_and(|v| v == "0") || response.headers().contains_key("retry-after") =>
            Err("GitHub rate limit reached. Try again later or configure RALLYCUT_GITHUB_TOKEN.".into()),
        401 | 403 | 404 => Err(format!("GitHub HTTP {status}. Check access to wahyubrr/rallycut and the requested release. Set RALLYCUT_GITHUB_TOKEN with Contents read access.").into()),
        _ => Err(format!("GitHub returned HTTP {status}. Try again later.").into()),
    }
}

fn latest(beta: bool, token: Option<&str>) -> Result<(Value, Option<[u64; 2]>)> {
    let client = Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent(concat!("RallyCut/", env!("CARGO_PKG_VERSION")))
        .build()?;
    let response = github_get(&client, API, token, "application/vnd.github+json")?;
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
    let ids = latest.as_ref().and_then(|(v, _, r)| signed_asset(r, v));
    let result = match latest {
        Some((v, tag, r)) => json!({
            "available":v.cmp_precedence(&current).is_gt(),
            "installable": ids.is_some() && v.cmp_precedence(&current).is_gt(),
            "version":v.to_string(),
            "url":format!("{PAGE}/tag/{tag}"),
            "notes":r["body"].as_str().unwrap_or("").chars().take(6000).collect::<String>()
        }),
        None => json!({"available":false,"installable":false,"version":"","notes":"","url":PAGE}),
    };
    Ok((result, ids))
}

pub fn check(beta: bool) -> Result<()> {
    println!("{}", latest(beta, update_token().as_deref())?.0);
    Ok(())
}

fn filename(version: &Version) -> String {
    let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
    let arch = match arch {
        "aarch64" => "arm64",
        "x86_64" => "x64",
        other => other,
    };
    let ext = if os == "linux" { "tar.gz" } else { "zip" };
    format!("RallyCut-v{version}-{os}-{arch}.{ext}")
}

fn signed_asset(r: &Value, v: &Version) -> Option<[u64; 2]> {
    let file = filename(v);
    let assets = r["assets"].as_array()?;
    if r["tag_name"] != format!("v{v}") {
        return None;
    }
    let id = |name: &str| {
        assets
            .iter()
            .find(|a| a["name"] == name && a["state"] == "uploaded")?["id"]
            .as_u64()
    };
    Some([id(&file)?, id(&format!("{file}.sig"))?])
}

pub fn install(request: &str, beta: bool) -> Result<()> {
    use ring::{
        digest::{Context, SHA256},
        signature::{UnparsedPublicKey, ED25519},
    };
    use std::io::{Read, Write};
    let version = Version::parse(request)?;
    let token = update_token();
    let (info, ids) = latest(beta, token.as_deref())?;
    if info["installable"] != true || info["version"] != request {
        return Err("Release changed or has no signature. Check again.".into());
    }
    let name = filename(&version);
    let [archive_id, signature_id] = ids.ok_or("Missing release assets")?;
    let client = Client::builder()
        .https_only(true)
        .timeout(Duration::from_secs(300))
        .user_agent(concat!("RallyCut/", env!("CARGO_PKG_VERSION")))
        .build()?;
    let mut signature = vec![];
    let download = |id: u64| {
        github_get(
            &client,
            &format!("https://api.github.com/repos/wahyubrr/rallycut/releases/assets/{id}"),
            token.as_deref(),
            "application/octet-stream",
        )
    };
    download(signature_id)?
        .take(65)
        .read_to_end(&mut signature)?;
    if signature.len() != 64 {
        return Err("Invalid signature file".into());
    }
    let mut archive = tempfile::NamedTempFile::new()?;
    let mut hash = Context::new(&SHA256);
    let mut body = download(archive_id)?;
    let mut buf = [0u8; 65536];
    let mut total = 0usize;
    loop {
        let n = body.read(&mut buf)?;
        if n == 0 {
            break;
        }
        total += n;
        if total > 512 * 1024 * 1024 {
            return Err("Update exceeds 512 MiB".into());
        }
        hash.update(&buf[..n]);
        archive.write_all(&buf[..n])?;
    }
    archive.flush()?;
    let message = [name.as_bytes(), b"\n", hash.finish().as_ref()].concat();
    UnparsedPublicKey::new(&ED25519, include_bytes!("../release.pub"))
        .verify(&message, &signature)
        .map_err(|_| "Update signature failed. Nothing installed.")?;
    super::installer::apply(archive.path(), &version)
}

#[test]
fn signed_download_requires_both_uploaded_asset_ids() {
    let version = Version::new(1, 0, 0);
    let name = filename(&version);
    let mut release = json!({"tag_name":"v1.0.0","assets":[
        {"name":format!("{name}.sig"),"state":"uploaded","id":42},
        {"name":name,"state":"uploaded","id":21}
    ]});
    assert_eq!(signed_asset(&release, &version), Some([21, 42]));
    release["assets"][0]["id"] = Value::Null;
    assert_eq!(signed_asset(&release, &version), None);
}
