//! Portable executable, package and interpreter inventory.
//!
//! Only the small audited allowlist below is probed. Nothing is installed and
//! no environment values or raw paths are stored in shareable records.

use crate::util::run_bounded;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy)]
pub struct ToolSpec {
    pub tool: &'static str,
    pub package: &'static str,
    pub component: &'static str,
    pub version_args: &'static [&'static str],
}

/// Closed package allowlist used by inventory and patch generation.
pub const TOOL_SPECS: &[ToolSpec] = &[
    ToolSpec {
        tool: "rsync",
        package: "rsync",
        component: "main",
        version_args: &["--version"],
    },
    ToolSpec {
        tool: "jq",
        package: "jq",
        component: "universe",
        version_args: &["--version"],
    },
    ToolSpec {
        tool: "python3",
        package: "python3",
        component: "main",
        version_args: &["--version"],
    },
    ToolSpec {
        tool: "pip3",
        package: "python3-pip",
        component: "universe",
        version_args: &["--version"],
    },
];

pub fn spec_for_tool(tool: &str) -> Option<&'static ToolSpec> {
    TOOL_SPECS.iter().find(|s| s.tool == tool)
}

pub fn spec_for_package(package: &str) -> Option<&'static ToolSpec> {
    TOOL_SPECS.iter().find(|s| s.package == package)
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ToolCheck {
    pub tool: String,
    pub executable: String,
    pub package: String,
    pub resolved: bool,
    pub resolved_via: String,
    pub package_installed: Option<bool>,
    pub package_version: Option<String>,
    pub package_owner: String,
    pub path_mismatch: bool,
    pub binary_off_path: bool,
    pub version: Option<String>,
    #[serde(default)]
    pub module_pip_available: Option<bool>,
    #[serde(default)]
    pub module_pip_version: Option<String>,
    #[serde(default)]
    pub launcher_interpreter_version: Option<String>,
    pub diagnostic_codes: Vec<String>,
    pub evidence_origin: BTreeMap<String, String>,
}

#[derive(Debug, Clone)]
pub struct InventoryResult {
    pub tools: Vec<ToolCheck>,
    pub gaps: Vec<String>,
    pub origins: BTreeMap<String, String>,
}

pub fn collect_tools() -> InventoryResult {
    let path_dirs = path_directories();
    let debian_family = is_debian_family();
    let dpkg_available = find_on_path("dpkg-query", &path_dirs).is_some();
    let mut gaps: Vec<String> = Vec::new();
    let mut origins = BTreeMap::new();
    origins.insert("tools.executable".into(), "probe:PATH".into());
    origins.insert(
        "tools.package".into(),
        if dpkg_available {
            "probe:dpkg-query".into()
        } else {
            "unavailable:dpkg-query".into()
        },
    );
    origins.insert("tools.version".into(), "probe:<tool> --version".into());
    origins.insert(
        "tools.python_module".into(),
        "probe:python3 -m pip --version".into(),
    );

    if !debian_family {
        gaps.push(
            "Package ownership is only probed on Debian-family systems; this host is not one."
                .into(),
        );
    } else if !dpkg_available {
        gaps.push(
            "dpkg-query is unavailable in PATH; package ownership is unknown for probed tools."
                .into(),
        );
    }

    let mut tools = Vec::new();
    for spec in TOOL_SPECS {
        let mut check = ToolCheck {
            tool: spec.tool.into(),
            executable: spec.tool.into(),
            package: spec.package.into(),
            resolved: false,
            resolved_via: "not-found".into(),
            package_installed: None,
            package_version: None,
            package_owner: "unknown".into(),
            path_mismatch: false,
            binary_off_path: false,
            version: None,
            module_pip_available: None,
            module_pip_version: None,
            launcher_interpreter_version: None,
            diagnostic_codes: Vec::new(),
            evidence_origin: BTreeMap::new(),
        };
        check
            .evidence_origin
            .insert("executable".into(), "probe:PATH".into());
        check.evidence_origin.insert(
            "package".into(),
            if dpkg_available && debian_family {
                "probe:dpkg-query".into()
            } else {
                "unavailable:dpkg-query".into()
            },
        );
        check.evidence_origin.insert(
            "version".into(),
            "unavailable:executable-not-resolved".into(),
        );

        let executable_path = find_on_path(spec.tool, &path_dirs);
        check.resolved = executable_path.is_some();
        check.resolved_via = if check.resolved {
            "PATH".into()
        } else {
            "not-found".into()
        };

        if debian_family {
            match dpkg_available {
                true => match query_package(spec.package) {
                    PackageQuery::Installed(version) => {
                        check.package_installed = Some(true);
                        check.package_version = Some(version);
                        check.package_owner = "dpkg".into();
                    }
                    PackageQuery::NotInstalled => {
                        check.package_installed = Some(false);
                        check.package_owner = "dpkg".into();
                    }
                    PackageQuery::Unknown => {
                        check.package_installed = None;
                        check.package_owner = "unknown".into();
                        if !gaps
                            .iter()
                            .any(|g| g.contains("package ownership is unknown"))
                        {
                            gaps.push(format!(
                                "dpkg-query could not determine the owner of package {}.",
                                spec.package
                            ));
                        }
                    }
                },
                false => {
                    check.package_installed = None;
                    check.package_owner = "unknown".into();
                }
            }
        }

        if !check.resolved && check.package_installed == Some(true) {
            check.path_mismatch = true;
            check.binary_off_path = package_contains_executable(spec.package, spec.tool);
        }

        if let Some(exe) = &executable_path {
            check
                .evidence_origin
                .insert("version".into(), format!("probe:{} --version", spec.tool));
            match run_probe(exe, spec.version_args) {
                Some((true, stdout, _stderr)) => {
                    check.version = extract_version(spec.tool, &stdout);
                    if check.version.is_none() {
                        check.diagnostic_codes.push("VERSION_PROBE_FAILED".into());
                    }
                    if spec.tool == "pip3" {
                        check.launcher_interpreter_version = extract_python_version(&stdout);
                    }
                }
                Some((false, _stdout, _stderr)) => {
                    check.version = None;
                    if spec.tool == "pip3" {
                        check
                            .diagnostic_codes
                            .push("INTERPRETER_INCOMPATIBLE".into());
                    } else {
                        check.diagnostic_codes.push("VERSION_PROBE_FAILED".into());
                    }
                }
                None => {
                    check.diagnostic_codes.push("VERSION_PROBE_FAILED".into());
                }
            }
        }

        if spec.tool == "python3" {
            check
                .evidence_origin
                .insert("module_pip".into(), "probe:python3 -m pip --version".into());
            match &executable_path {
                Some(python) => match run_probe(python, &["-m", "pip", "--version"]) {
                    Some((true, stdout, _stderr)) => {
                        check.module_pip_available = Some(true);
                        check.module_pip_version = extract_version("pip3", &stdout);
                    }
                    Some((false, _stdout, _stderr)) => {
                        check.module_pip_available = Some(false);
                    }
                    None => {
                        check.diagnostic_codes.push("VERSION_PROBE_FAILED".into());
                    }
                },
                None => {
                    check.evidence_origin.insert(
                        "module_pip".into(),
                        "unavailable:python3-not-resolved".into(),
                    );
                }
            }
        }

        if !check.resolved {
            check.diagnostic_codes.push("MISSING_EXECUTABLE".into());
            match check.package_installed {
                Some(true) => check.diagnostic_codes.push("PATH_MISMATCH".into()),
                Some(false) => check.diagnostic_codes.push("PACKAGE_NOT_INSTALLED".into()),
                None => check.diagnostic_codes.push("UNKNOWN_PACKAGE_OWNER".into()),
            }
        }

        tools.push(check);
    }

    InventoryResult {
        tools,
        gaps,
        origins,
    }
}

fn path_directories() -> Vec<PathBuf> {
    let Some(path) = env::var_os("PATH") else {
        return Vec::new();
    };
    env::split_paths(&path).collect()
}

pub fn find_on_path(name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    for dir in dirs {
        let candidate = dir.join(name);
        if is_executable_file(&candidate) {
            return Some(candidate);
        }
    }
    None
}

fn is_executable_file(path: &Path) -> bool {
    match fs::metadata(path) {
        Ok(meta) => meta.is_file() && (meta.permissions().mode() & 0o111 != 0),
        Err(_) => false,
    }
}

pub fn is_debian_family() -> bool {
    let Ok(text) = fs::read_to_string("/etc/os-release") else {
        return false;
    };
    let mut id = String::new();
    let mut like = String::new();
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("ID=") {
            id = v.trim().trim_matches('"').to_ascii_lowercase();
        }
        if let Some(v) = line.strip_prefix("ID_LIKE=") {
            like = v.trim().trim_matches('"').to_ascii_lowercase();
        }
    }
    id == "debian" || id == "ubuntu" || like.contains("debian") || like.contains("ubuntu")
}

enum PackageQuery {
    Installed(String),
    NotInstalled,
    Unknown,
}

fn query_package(package: &str) -> PackageQuery {
    let output = run_bounded(
        Path::new("dpkg-query"),
        &["-W", "-f=${Status}\t${Version}\n", "--", package],
        64 * 1024,
    );
    match output {
        Ok(out) => {
            let text = String::from_utf8_lossy(&out.stdout);
            for line in text.lines() {
                let mut parts = line.splitn(2, '\t');
                let status = parts.next().unwrap_or("");
                let version = parts.next().unwrap_or("").trim();
                if status.contains("install ok installed") {
                    return PackageQuery::Installed(version.to_string());
                }
            }
            // dpkg-query prints "no packages found" and exits 1 for an
            // uninstalled package. Any other failure is an unknown owner, not
            // a false "not installed".
            let stderr = String::from_utf8_lossy(&out.stderr).to_ascii_lowercase();
            if out.success || stderr.contains("no packages found") {
                PackageQuery::NotInstalled
            } else {
                PackageQuery::Unknown
            }
        }
        Err(_) => PackageQuery::Unknown,
    }
}

fn package_contains_executable(package: &str, executable: &str) -> bool {
    let Ok(output) = run_bounded(Path::new("dpkg-query"), &["-L", "--", package], 64 * 1024) else {
        return false;
    };
    if !output.success {
        return false;
    }
    String::from_utf8_lossy(&output.stdout).lines().any(|line| {
        let path = Path::new(line.trim());
        path.file_name().map(|n| n == executable).unwrap_or(false) && is_executable_file(path)
    })
}

fn run_probe(executable: &Path, args: &[&str]) -> Option<(bool, String, String)> {
    let output = run_bounded(executable, args, 16 * 1024).ok()?;
    Some((
        output.success,
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    ))
}

pub fn extract_version(tool: &str, output: &str) -> Option<String> {
    match tool {
        "pip3" => {
            for token in output.split_whitespace() {
                if token
                    .chars()
                    .next()
                    .map(|c| c.is_ascii_digit())
                    .unwrap_or(false)
                    && token.chars().all(|c| c.is_ascii_digit() || c == '.')
                {
                    return Some(token.trim_end_matches('.').to_string());
                }
            }
            None
        }
        _ => {
            for raw in output.split_whitespace() {
                let token = raw
                    .trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '.' && c != '-')
                    .rsplit('-')
                    .next()
                    .unwrap_or(raw);
                let Some(start) = token.find(|c: char| c.is_ascii_digit()) else {
                    continue;
                };
                let candidate = &token[start..];
                if candidate.contains('.')
                    && candidate.chars().all(|c| c.is_ascii_digit() || c == '.')
                {
                    return Some(candidate.trim_end_matches('.').to_string());
                }
            }
            None
        }
    }
}

pub fn extract_python_version(output: &str) -> Option<String> {
    let lower = output.to_ascii_lowercase();
    let idx = lower.find("(python ").or_else(|| lower.find("python "))?;
    let rest = &output[idx..];
    let after = rest
        .trim_start_matches(|c: char| c.is_ascii_alphabetic() || c == '(' || c == ' ')
        .split_whitespace()
        .next()?;
    let version = after.trim_matches(|c: char| !c.is_ascii_digit() && c != '.');
    if version.chars().any(|c| c.is_ascii_digit()) {
        Some(version.to_string())
    } else {
        None
    }
}

/// Tools observed through successful exec events in an imported export.
pub fn imported_tool_checks(executed: &HashSet<String>, gaps: &mut Vec<String>) -> Vec<ToolCheck> {
    let mut tools = Vec::new();
    for spec in TOOL_SPECS {
        let executed_ok = executed.contains(spec.tool);
        let mut check = ToolCheck {
            tool: spec.tool.into(),
            executable: spec.tool.into(),
            package: spec.package.into(),
            resolved: executed_ok,
            resolved_via: if executed_ok {
                "imported:exec-event".into()
            } else {
                "not-recorded".into()
            },
            package_installed: None,
            package_version: None,
            package_owner: "unknown".into(),
            path_mismatch: false,
            binary_off_path: false,
            version: None,
            module_pip_available: None,
            module_pip_version: None,
            launcher_interpreter_version: None,
            diagnostic_codes: Vec::new(),
            evidence_origin: BTreeMap::new(),
        };
        check.evidence_origin.insert(
            "executable".into(),
            if executed_ok {
                "imported:undertow.exec-event(success)".into()
            } else {
                "not-recorded:undertow-v1".into()
            },
        );
        check
            .evidence_origin
            .insert("package".into(), "not-collected:undertow-v1".into());
        if !executed_ok {
            check.diagnostic_codes.push("NOT_OBSERVED".into());
        }
        tools.push(check);
    }
    gaps.push(
        "Undertow import does not run package probes on this host; missing records remain unknown."
            .into(),
    );
    tools
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_extraction_never_keeps_paths() {
        assert_eq!(
            extract_version("rsync", "rsync  version 3.2.8  protocol version 31").as_deref(),
            Some("3.2.8")
        );
        assert_eq!(extract_version("jq", "jq-1.7.1").as_deref(), Some("1.7.1"));
        assert_eq!(
            extract_version("python3", "Python 3.12.3").as_deref(),
            Some("3.12.3")
        );
        assert_eq!(
            extract_version(
                "pip3",
                "pip 24.0 from /usr/lib/python3/dist-packages/pip (python 3.12)"
            )
            .as_deref(),
            Some("24.0")
        );
    }

    #[test]
    fn python_interpreter_version_is_extracted_without_path() {
        let out = "pip 24.0 from /usr/lib/python3/dist-packages/pip (python 3.12)";
        assert_eq!(extract_python_version(out).as_deref(), Some("3.12"));
        assert_eq!(extract_version("pip3", out).as_deref(), Some("24.0"));
    }

    #[test]
    fn allowlist_is_closed() {
        assert!(spec_for_tool("rsync").is_some());
        assert!(spec_for_tool("curl").is_none());
        assert!(spec_for_package("jq").is_some());
        assert!(spec_for_package("bash").is_none());
    }
}
