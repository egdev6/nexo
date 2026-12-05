//! Author and verify a local private-profile catalog without handling the signing key.
use nexo_catalog::{
    PrivateCatalogV5, format_generated_at, parse_generated_at, parse_private_catalog_v5,
};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::{
    env,
    ffi::{OsStr, OsString},
    fmt::Write as _,
    fs::{self, File},
    io::{self, Read, Write},
    path::{self, Path, PathBuf},
    process::{Command, ExitCode, Stdio},
    time::{SystemTime, UNIX_EPOCH},
};

mod signature;

const CATALOG_LIMIT: u64 = 2 * 1024 * 1024;
const SIGNATURE_LIMIT: u64 = 16 * 1024;
const FUTURE_GUARD_SECONDS: i64 = 24 * 60 * 60;
const USAGE: &str = "\
Usage:
  nexo-private-catalog check <catalog.json>
  nexo-private-catalog sign <catalog.json> [--last <published.json or generatedAt>]
  nexo-private-catalog verify <catalog.json> <public-key or file.pub>

check validates the private profile and lists app and action ids.
sign replaces only generatedAt and writes the sibling .sig with the Tauri signer.
  Without --last, use <catalog.json>.previous (a copy of the last published JSON).
  With neither reference nor an existing .sig this is a first signing.
  Set TAURI_SIGNING_PRIVATE_KEY or TAURI_SIGNING_PRIVATE_KEY_PATH in the environment,
  and TAURI_SIGNING_PRIVATE_KEY_PASSWORD for a password-protected key.
verify checks the sibling .sig against the supplied public key. Run it before publishing.
";

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_os_string();
    name.push(suffix);
    name.into()
}

fn read_bounded(path: &Path, limit: u64) -> io::Result<Vec<u8>> {
    if !path.metadata()?.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    let mut bytes = Vec::new();
    File::open(path)?.take(limit + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err(io::Error::other(format!("exceeds {limit} bytes")));
    }
    Ok(bytes)
}

fn read_named(path: &Path, limit: u64, what: &str) -> Result<Vec<u8>, String> {
    read_bounded(path, limit).map_err(|error| format!("could not read {what}: {error}"))
}

fn validate(bytes: &[u8]) -> Result<PrivateCatalogV5, String> {
    let text = std::str::from_utf8(bytes)
        .map_err(|_| "invalid catalog: the catalog is not valid UTF-8".to_owned())?;
    parse_private_catalog_v5(text).map_err(|error| format!("invalid catalog: {error}"))
}

fn check(path: &Path) -> Result<String, String> {
    let catalog = validate(&read_named(path, CATALOG_LIMIT, "catalog")?)?;
    let actions: usize = catalog
        .apps
        .iter()
        .filter_map(|app| app.actions.as_ref())
        .map(Vec::len)
        .sum();
    let mut report = format!(
        "Valid private catalog: apps={}, actions={actions}",
        catalog.apps.len()
    );
    for app in catalog.apps {
        let ids = app.actions.unwrap_or_default();
        let ids = if ids.is_empty() {
            "(no actions)".to_owned()
        } else {
            ids.iter()
                .map(|action| action.id.escape_debug().to_string())
                .collect::<Vec<_>>()
                .join(", ")
        };
        write!(report, "\n  {}: {ids}", app.id).expect("writing to a String cannot fail");
    }
    Ok(report)
}

fn last_generated_at(path: &Path, last: Option<&OsStr>) -> Result<Option<i64>, String> {
    if let Some(seconds) = last
        .and_then(OsStr::to_str)
        .and_then(|value| parse_generated_at(value).ok())
    {
        return Ok(Some(seconds));
    }
    let previous = with_suffix(path, ".previous");
    let reference = last.map(Path::new).unwrap_or(&previous);
    let bytes = match read_bounded(reference, CATALOG_LIMIT) {
        Ok(bytes) => bytes,
        Err(error) if last.is_none() && error.kind() == io::ErrorKind::NotFound => {
            return match with_suffix(path, ".sig").symlink_metadata() {
                Ok(_) => Err("an existing .sig needs a last published reference; save <catalog.json>.previous or use --last".into()),
                Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
                Err(error) => Err(format!("could not inspect the existing .sig: {error}")),
            };
        }
        Err(error) => return Err(format!("could not read last published catalog: {error}")),
    };
    validate(&bytes)
        .and_then(|catalog| {
            catalog
                .generated_at_unix()
                .map_err(|error| error.to_string())
        })
        .map(Some)
        .map_err(|error| format!("last published reference: {error}"))
}

#[derive(Deserialize)]
struct StampField<'a> {
    #[serde(borrow, rename = "generatedAt")]
    generated_at: &'a RawValue,
}

fn stamp(mut text: String, stamp: &str) -> Result<String, String> {
    let field: StampField<'_> = serde_json::from_str(&text)
        .map_err(|_| "invalid catalog: expected one top-level generatedAt field".to_owned())?;
    let raw = field.generated_at.get();
    if !raw.starts_with('"') {
        return Err("invalid catalog: generatedAt must be a JSON string".into());
    }
    // A borrowed RawValue points into the input. Replace exactly this token; a JSON
    // round-trip would also rearrange keys, defaults, escaping, indentation and line endings.
    let start = raw.as_ptr() as usize - text.as_ptr() as usize;
    let end = start + raw.len();
    text.replace_range(start..end, &format!("\"{stamp}\""));
    Ok(text)
}

fn sign_catalog(
    path: &Path,
    last: Option<&OsStr>,
    now: i64,
    signer: impl FnOnce(&Path) -> Result<(), String>,
) -> Result<String, String> {
    let generated_at = format_generated_at(now)
        .ok_or_else(|| "system clock cannot be represented as generatedAt".to_owned())?;
    let text = String::from_utf8(read_named(path, CATALOG_LIMIT, "catalog")?)
        .map_err(|_| "invalid catalog: the catalog is not valid UTF-8".to_owned())?;
    let text = stamp(text, &generated_at)?;
    if text.len() as u64 > CATALOG_LIMIT {
        return Err(format!("stamped catalog exceeds {CATALOG_LIMIT} bytes"));
    }
    validate(text.as_bytes())?;
    if let Some(previous) = last_generated_at(path, last)?
        && now <= previous
    {
        let last = format_generated_at(previous).expect("the reference is a parsed generatedAt");
        return Err(format!(
            "generatedAt {generated_at} must be later than last published generatedAt {last}"
        ));
    }

    // Keep the draft and any old signature untouched until the signer succeeds. Stage on the
    // same filesystem, with the original basename for Tauri's trusted comment.
    let path =
        path::absolute(path).map_err(|error| format!("could not resolve catalog: {error}"))?;
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Err("catalog must be a file".into());
    };
    let staging = tempfile::Builder::new()
        .prefix(".nexo-private-catalog-")
        .tempdir_in(parent)
        .map_err(|error| format!("could not stage catalog: {error}"))?;
    let staged = staging.path().join(name);
    fs::write(&staged, text).map_err(|error| format!("could not write staged catalog: {error}"))?;
    signer(&staged)?;
    let staged_signature = with_suffix(&staged, ".sig");
    if read_named(&staged_signature, SIGNATURE_LIMIT, "generated signature")?
        .trim_ascii()
        .is_empty()
    {
        return Err("Tauri signer produced an empty signature".into());
    }
    fs::rename(&staged, &path).map_err(|error| format!("could not replace catalog: {error}"))?;
    fs::rename(staged_signature, with_suffix(&path, ".sig"))
        .map_err(|error| format!("could not replace signature: {error}"))?;
    Ok(format!(
        "Signed generatedAt={generated_at}. Run verify before publishing."
    ))
}

fn tauri_sign(path: &Path) -> Result<(), String> {
    let modules = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../apps/hub/node_modules");
    #[cfg(not(windows))]
    let mut command = Command::new(modules.join(".bin/tauri"));
    #[cfg(windows)]
    let mut command = {
        // Microsoft's npm shim is a .cmd file. Run the same CLI entry point without cmd quoting.
        let mut node = Command::new("node");
        node.arg(modules.join("@tauri-apps/cli/tauri.js"));
        node
    };
    // Only the child reads TAURI_SIGNING_*; passing no key arguments and forwarding no child
    // output prevents a signer error from leaking key material.
    let status = command
        .args(["signer", "sign"])
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|error| format!("could not start the Tauri signer from apps/hub: {error}"))?;
    if !status.success() {
        return Err(format!(
            "Tauri signer failed ({status}); check the signing key and password environment variables"
        ));
    }
    Ok(())
}

fn verify(path: &Path, key: &OsStr, now: i64) -> Result<String, String> {
    let key_path = Path::new(key);
    let key = if key_path
        .extension()
        .and_then(OsStr::to_str)
        .is_some_and(|extension| extension.eq_ignore_ascii_case("pub"))
    {
        String::from_utf8(read_named(key_path, SIGNATURE_LIMIT, "public key")?)
            .map_err(|_| "invalid public key".to_owned())?
    } else {
        key.to_str().ok_or("invalid public key")?.to_owned()
    };
    let catalog = read_named(path, CATALOG_LIMIT, "catalog")?;
    let signature = read_named(&with_suffix(path, ".sig"), SIGNATURE_LIMIT, "signature")?;
    let key_id = signature::verify(&key, &catalog, &signature)?;
    let document = validate(&catalog)?;
    let generated_at = document
        .generated_at_unix()
        .map_err(|error| error.to_string())?;
    if generated_at > now.saturating_add(FUTURE_GUARD_SECONDS) {
        return Err("invalid catalog: generatedAt is more than 24 hours in the future".into());
    }
    Ok(format!(
        "Verified private catalog: key={key_id:016X}, generatedAt={}",
        document.generated_at
    ))
}

fn unix_now() -> Result<i64, String> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .ok()
        .and_then(|duration| i64::try_from(duration.as_secs()).ok())
        .ok_or_else(|| "system clock cannot be represented as Unix seconds".to_owned())
}

fn run(
    args: &[OsString],
    now: impl FnOnce() -> Result<i64, String>,
    signer: impl FnOnce(&Path) -> Result<(), String>,
    mut stdout: impl Write,
    mut stderr: impl Write,
) -> io::Result<u8> {
    let result = match args {
        [help] if help == "--help" || help == "-h" => {
            write!(stdout, "{USAGE}")?;
            return Ok(0);
        }
        [command, path] if command == "check" => check(Path::new(path)),
        [command, path] if command == "sign" => {
            now().and_then(|now| sign_catalog(Path::new(path), None, now, signer))
        }
        [command, path, flag, last] if command == "sign" && flag == "--last" => {
            now().and_then(|now| sign_catalog(Path::new(path), Some(last), now, signer))
        }
        [command, path, key] if command == "verify" => {
            now().and_then(|now| verify(Path::new(path), key, now))
        }
        _ => {
            write!(stderr, "{USAGE}")?;
            return Ok(2);
        }
    };
    match result {
        Ok(report) => {
            writeln!(stdout, "{report}")?;
            Ok(0)
        }
        Err(error) => {
            writeln!(stderr, "error: {error}")?;
            Ok(1)
        }
    }
}

fn main() -> ExitCode {
    let args: Vec<_> = env::args_os().skip(1).collect();
    ExitCode::from(run(&args, unix_now, tauri_sign, io::stdout(), io::stderr()).unwrap_or(1))
}

#[cfg(test)]
mod tests;
