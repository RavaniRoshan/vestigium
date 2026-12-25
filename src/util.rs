//! Small helpers with no product policy.

use crate::error::{AppError, AppResult};
use serde::de::DeserializeOwned;
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn sha256_hex(bytes: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(bytes);
    to_hex(&h.finalize())
}

pub fn sha256_file(path: &Path) -> std::io::Result<String> {
    let bytes = fs::read(path)?;
    Ok(sha256_hex(&bytes))
}

fn to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

pub fn json_bytes_pretty<T: Serialize>(value: &T) -> AppResult<Vec<u8>> {
    let mut bytes = serde_json::to_vec_pretty(value)
        .map_err(|e| AppError::internal(format!("could not serialize JSON: {e}")))?;
    bytes.push(b'\n');
    Ok(bytes)
}

pub fn read_json<T: DeserializeOwned>(path: &Path, what: &str) -> AppResult<T> {
    let bytes = fs::read(path).map_err(|e| {
        AppError::new(
            crate::error::EXIT_UNSUPPORTED,
            format!("cannot read {what} at {}: {e}", path.display()),
        )
    })?;
    serde_json::from_slice(&bytes).map_err(|e| {
        AppError::new(
            crate::error::EXIT_UNSUPPORTED,
            format!("cannot parse {what} at {}: {e}", path.display()),
        )
    })
}

/// Write a file by creating a sibling temporary file and renaming it into place.
/// A failed write never truncates the previous file.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> AppResult<()> {
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty());
    let dir = parent.unwrap_or_else(|| Path::new("."));
    fs::create_dir_all(dir).map_err(|e| {
        AppError::internal(format!("cannot create directory {}: {e}", dir.display()))
    })?;
    let mut tmp = tempfile::Builder::new()
        .prefix(".vestigium-tmp-")
        .tempfile_in(dir)
        .map_err(|e| {
            AppError::internal(format!(
                "cannot create temporary file in {}: {e}",
                dir.display()
            ))
        })?;
    tmp.write_all(bytes).map_err(|e| {
        AppError::internal(format!(
            "cannot write temporary file for {}: {e}",
            path.display()
        ))
    })?;
    tmp.as_file().sync_all().ok();
    tmp.persist(path).map_err(|e| {
        AppError::internal(format!(
            "cannot finalize {} atomically: {}",
            path.display(),
            e.error
        ))
    })?;
    Ok(())
}

#[derive(Debug)]
pub struct BoundedOutput {
    pub success: bool,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

fn read_pipe_bounded<R: Read + Send + 'static>(
    mut reader: R,
    limit: usize,
) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut kept = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            match reader.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if kept.len() < limit {
                        let take = (limit - kept.len()).min(n);
                        kept.extend_from_slice(&buf[..take]);
                    }
                }
            }
        }
        kept
    })
}

/// Run a short-lived probe with piped output bounded in memory. Used for
/// inventory commands (`--version`, dpkg-query), not for the build command
/// (which has the process-group supervisor in `capture`).
pub fn run_bounded(program: &Path, args: &[&str], limit: usize) -> std::io::Result<BoundedOutput> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let out_reader = child.stdout.take().map(|p| read_pipe_bounded(p, limit));
    let err_reader = child.stderr.take().map(|p| read_pipe_bounded(p, limit));
    let status = child.wait()?;
    let stdout = out_reader
        .map(|h| h.join().unwrap_or_default())
        .unwrap_or_default();
    let stderr = err_reader
        .map(|h| h.join().unwrap_or_default())
        .unwrap_or_default();
    Ok(BoundedOutput {
        success: status.success(),
        stdout,
        stderr,
    })
}

pub fn basename(path: &Path) -> String {
    path.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| path.to_string_lossy().into_owned())
}

pub fn validate_relative_path(value: &str) -> AppResult<()> {
    let path = Path::new(value);
    if value.is_empty()
        || value.contains('\0')
        || path.is_absolute()
        || path.components().any(|c| {
            matches!(
                c,
                std::path::Component::ParentDir
                    | std::path::Component::RootDir
                    | std::path::Component::Prefix(_)
                    | std::path::Component::CurDir
            )
        })
    {
        return Err(AppError::usage(format!(
            "path must be relative to the repository and must not contain '..': {value}"
        )));
    }
    Ok(())
}

/// Quote a value for a copyable POSIX shell command shown in a report.
pub fn shell_quote(value: &str) -> String {
    if !value.is_empty()
        && value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "_-./:@%+=".contains(c))
    {
        value.to_string()
    } else {
        format!("'{}'", value.replace('\'', "'\\''"))
    }
}

pub fn is_absolute_path_token(token: &str) -> bool {
    token.starts_with('/')
}

pub fn looks_like_secret(value: &str) -> bool {
    let v = value;
    v.contains("ghp_")
        || v.contains("github_pat_")
        || v.contains("sk-")
        || v.contains("AKIA")
        || v.contains("-----BEGIN")
        || v.contains("xoxb-")
}

fn sensitive_assignment_key(key: &str) -> bool {
    let k = key.to_ascii_uppercase();
    [
        "PASSWORD",
        "SECRET",
        "TOKEN",
        "API_KEY",
        "APIKEY",
        "ACCESS_KEY",
        "PRIVATE_KEY",
        "CREDENTIAL",
        "AUTH",
    ]
    .iter()
    .any(|needle| k.contains(needle))
}

/// Replace values that look like credentials, URLs or absolute paths.
/// The original value is only ever used for hashing, never for display.
/// Replace control characters that are not ordinary whitespace so untrusted
/// text cannot smuggle terminal/HTML control bytes into a rendered report.
/// This is a cosmetic layer; HTML escaping is still required afterwards.
pub fn safe_sanitize(input: &str) -> String {
    input
        .chars()
        .map(|c| {
            if c == '\n' || c == '\r' || c == '\t' {
                c
            } else if c.is_control() {
                '\u{FFFD}'
            } else {
                c
            }
        })
        .collect()
}

pub fn redact_token(token: &str) -> String {
    if token.is_empty() {
        return String::new();
    }
    if let Some((key, value)) = token.split_once('=') {
        let key_ok = !key.is_empty()
            && key
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-');
        if key_ok {
            if sensitive_assignment_key(key) {
                return format!("{key}=<redacted>");
            }
            if value.starts_with('/') {
                return format!("{key}=<redacted-path>");
            }
            if value.contains("://") || value.starts_with("git@") {
                return format!("{key}=<redacted-url>");
            }
            if looks_like_secret(value) {
                return format!("{key}=<redacted>");
            }
        }
    }
    if is_absolute_path_token(token) {
        return "<redacted-path>".into();
    }
    if token.contains("://") || token.starts_with("git@") {
        return "<redacted-url>".into();
    }
    if looks_like_secret(token) {
        return "<redacted>".into();
    }
    token.to_string()
}

/// Redact credentials, URLs and absolute paths in free text before it is
/// placed in a report. HTML escaping is a separate, later layer.
pub fn redact_text(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while !rest.is_empty() {
        let (ws, after) = split_leading_whitespace(rest);
        out.push_str(ws);
        rest = after;
        if rest.is_empty() {
            break;
        }
        let end = rest.find(|c: char| c.is_whitespace()).unwrap_or(rest.len());
        let token = &rest[..end];
        out.push_str(&redact_token(token));
        rest = &rest[end..];
    }
    out
}

fn split_leading_whitespace(input: &str) -> (&str, &str) {
    let end = input
        .find(|c: char| !c.is_whitespace())
        .unwrap_or(input.len());
    (&input[..end], &input[end..])
}

pub fn redact_argv(argv: &[String]) -> Vec<String> {
    let mut out: Vec<String> = argv.iter().map(|arg| redact_token(arg)).collect();
    if let Some(first) = out.first_mut() {
        if !first.starts_with("<redacted") {
            if let Some(base) = Path::new(first.as_str()).file_name() {
                *first = base.to_string_lossy().into_owned();
            }
        }
    }
    out
}

pub fn normalized_argv(argv: &[String]) -> Vec<String> {
    let mut out = argv.to_vec();
    if let Some(first) = out.first_mut() {
        if let Some(base) = Path::new(first.as_str()).file_name() {
            *first = base.to_string_lossy().into_owned();
        }
    }
    out
}

/// Fingerprint of the normalized argv. Executable directories are dropped so
/// `/usr/bin/bash site/build.sh` and `bash site/build.sh` are the same command.
pub fn command_fingerprint(argv: &[String]) -> String {
    let normalized = normalized_argv(argv);
    let joined = normalized.join("\u{0}");
    sha256_hex(joined.as_bytes())
}

pub fn display_command(redacted_argv: &[String]) -> String {
    redacted_argv
        .iter()
        .map(|arg| {
            if arg.is_empty() || arg.chars().any(|c| c.is_whitespace()) {
                format!("{arg:?}")
            } else {
                arg.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn now_utc() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    format_utc(secs)
}

pub fn unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn format_utc(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (year, month, day) = civil_from_days(days);
    let hour = rem / 3600;
    let minute = (rem % 3600) / 60;
    let second = rem % 60;
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

/// Howard Hinnant's civil_from_days algorithm, valid for the Unix epoch forward.
fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11]
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    (if m <= 2 { y + 1 } else { y }, m as u32, d as u32)
}

pub fn timestamp_compact() -> String {
    let s = now_utc();
    s.chars().filter(|c| c.is_ascii_digit()).collect::<String>()
}

/// A simple glob matcher for output exclusions. Supports '*' and '?'.
pub fn glob_match(pattern: &str, text: &str) -> bool {
    let p: Vec<char> = pattern.chars().collect();
    let t: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star, mut mark) = (usize::MAX, 0usize);
    while ti < t.len() {
        if pi < p.len() && (p[pi] == '?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star = pi;
            mark = ti;
            pi += 1;
        } else if star != usize::MAX {
            pi = star + 1;
            mark += 1;
            ti = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

pub fn canonical_parent(path: &Path) -> PathBuf {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn epoch_formats_as_rfc3339() {
        assert_eq!(format_utc(0), "1970-01-01T00:00:00Z");
        assert_eq!(format_utc(1_700_000_000), "2023-11-14T22:13:20Z");
    }

    #[test]
    fn glob_matches_basic_patterns() {
        assert!(glob_match("*.map", "app.js.map"));
        assert!(glob_match("build/*.txt", "build/a.txt"));
        assert!(!glob_match("*.map", "app.js"));
        assert!(glob_match("**", "a/b"));
    }

    #[test]
    fn redaction_hides_paths_urls_and_secret_assignments() {
        assert_eq!(redact_token("/home/shiva/private"), "<redacted-path>");
        assert_eq!(redact_token("TOKEN=abc"), "TOKEN=<redacted>");
        assert_eq!(redact_token("https://example.com/x"), "<redacted-url>");
        assert_eq!(redact_token("ghp_123456"), "<redacted>");
        assert_eq!(redact_token("site/build.sh"), "site/build.sh");
    }

    #[test]
    fn fingerprint_ignores_executable_directory() {
        let a = vec!["/bin/bash".to_string(), "site/build.sh".to_string()];
        let b = vec!["bash".to_string(), "site/build.sh".to_string()];
        assert_eq!(command_fingerprint(&a), command_fingerprint(&b));
        let c = vec!["bash".to_string(), "site/other.sh".to_string()];
        assert_ne!(command_fingerprint(&a), command_fingerprint(&c));
    }
}
