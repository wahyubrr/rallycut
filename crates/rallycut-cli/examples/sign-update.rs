//! Offline release signing. Never ship the signing key with the app.
use ring::{
    digest::{digest, SHA256},
    rand::SystemRandom,
    signature::{Ed25519KeyPair, KeyPair},
};
use std::{fs, io::Write, path::Path};
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let private = Path::new(".rallycut-keys/release.pk8");
    let public = Path::new("crates/rallycut-cli/release.pub");
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() == 1 && args[0] == "--init" {
        if public.exists() || private.exists() {
            return Err("Existing signing identity. Refusing to overwrite.".into());
        }
        let doc = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())
            .map_err(|_| "Key generation failed")?;
        let pair = Ed25519KeyPair::from_pkcs8(doc.as_ref()).map_err(|_| "Invalid key")?;
        fs::create_dir_all(private.parent().unwrap())?;
        let mut options = fs::OpenOptions::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options
            .write(true)
            .create_new(true)
            .open(private)?
            .write_all(doc.as_ref())?;
        fs::write(public, pair.public_key().as_ref())?;
        return Ok(());
    }
    if args.is_empty() {
        return Err("Pass one or more versioned release archives".into());
    }
    let pair =
        Ed25519KeyPair::from_pkcs8(&fs::read(private)?).map_err(|_| "Invalid release key")?;
    if pair.public_key().as_ref() != fs::read(public)? {
        return Err("Signing identity does not match release.pub".into());
    }
    for arg in args {
        let path = Path::new(&arg);
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("Invalid filename")?;
        if !name.starts_with("RallyCut-v") || !(name.ends_with(".zip") || name.ends_with(".tar.gz"))
        {
            return Err("Use a versioned RallyCut archive".into());
        }
        let hash = digest(&SHA256, &fs::read(path)?);
        let message = [name.as_bytes(), b"\n", hash.as_ref()].concat();
        let signature = pair.sign(&message);
        ring::signature::UnparsedPublicKey::new(&ring::signature::ED25519, pair.public_key())
            .verify(&message, signature.as_ref())
            .map_err(|_| "Signature verification failed")?;
        fs::write(
            path.with_file_name(format!("{name}.sig")),
            signature.as_ref(),
        )?;
        println!("Signed {name}");
    }
    Ok(())
}
