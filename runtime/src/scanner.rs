//! Mod scanner: bounded inspection of JAR/ZIP archives, standalone Lua, Java
//! class files, and native libraries, plus built-in YARA-X rules.
//!
//! Static findings are advisory indicators, never a safety verdict. The
//! launcher still runs every mod inside the OS sandbox. The scanner treats all
//! mod content as untrusted input: symlinks/reparse points, non-regular files,
//! malformed archives/entries, traversal, size limits, nesting depth, and the
//! wall-clock budget all fail closed. Built-in rules are compiled from source;
//! no rule cache or external rule files are loaded.

use crate::integrity::{is_reparse_or_symlink, open_regular, sha256_bytes};
use crate::policy::ScanPolicy;
use anyhow::{Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs::File;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use yara_x::Rules;

pub const SCAN_SCHEMA: &str = "szb-scan/v1";
const BUILTIN_RULES: &str = include_str!("../rules/default.yar");
const MAX_NESTING: usize = 2;
const MAX_DIR_DEPTH: usize = 16;
const MAX_SCAN_TIME: Duration = Duration::from_secs(60);

/// Media and map assets that are not code-bearing and are excluded from
/// standalone target collection. They are still subject to symlink/reparse,
/// non-regular, and directory traversal checks. `.bin` is intentionally not
/// listed: binary mod data can carry arbitrary code and is always scanned.
const IRRELEVANT_MEDIA_EXTENSIONS: &[&str] = &[
    "png",
    "jpg",
    "jpeg",
    "gif",
    "webp",
    "bmp",
    "tga",
    "dds",
    "ico",
    "svg",
    "psd",
    "xcf",
    "ogg",
    "wav",
    "mp3",
    "flac",
    "mp4",
    "webm",
    "avi",
    "mov",
    "ttf",
    "otf",
    "woff",
    "woff2",
    "fbx",
    "obj",
    "glb",
    "gltf",
    "blend",
    "pack",
    "lotheader",
    "lotpack",
    "tile",
    "lot",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Low,
    Medium,
    High,
    Critical,
}

impl Severity {
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "low" => Some(Self::Low),
            "medium" => Some(Self::Medium),
            "high" => Some(Self::High),
            "critical" => Some(Self::Critical),
            _ => None,
        }
    }
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::Critical => "critical",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Finding {
    pub severity: Severity,
    pub rule: String,
    pub location: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TargetReport {
    pub path: PathBuf,
    pub sha256: String,
    pub size: u64,
    pub findings: Vec<Finding>,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanReport {
    pub schema: String,
    pub scanner_version: String,
    pub yara_engine: String,
    pub rules_sha256: String,
    pub result: String,
    pub max_severity: Option<Severity>,
    pub targets: Vec<TargetReport>,
    pub findings: Vec<Finding>,
}

impl ScanReport {
    /// Hard-block rejected targets and critical findings regardless of policy settings.
    pub fn should_block(&self, _policy: &ScanPolicy) -> bool {
        self.findings
            .iter()
            .any(|finding| finding.severity == Severity::Critical)
            || self
                .targets
                .iter()
                .any(|target| target.status == "rejected")
    }
}

/// Compile only the built-in rules from source. Extra rule directories and
/// serialized rule caches are deliberately ignored: neither is trusted input.
/// The returned hash keys the compiled rules to the engine and rule bytes.
pub fn load_rules(
    _extra_rules_dir: Option<&Path>,
    _cache_dir: Option<&Path>,
) -> Result<(Rules, String)> {
    let mut key_material = Vec::new();
    key_material.extend_from_slice(yara_x::VERSION.as_bytes());
    key_material.push(0);
    key_material.extend_from_slice(BUILTIN_RULES.as_bytes());
    let rules_hash = sha256_bytes(&key_material);

    let mut compiler = yara_x::Compiler::new();
    compiler
        .add_source(BUILTIN_RULES)
        .map_err(|e| anyhow!("compiling built-in YARA rules: {e}"))?;
    Ok((compiler.build(), rules_hash))
}

pub fn scan_paths(
    paths: &[PathBuf],
    policy: &ScanPolicy,
    cache_dir: Option<&Path>,
) -> Result<ScanReport> {
    // Cache directories are accepted for API compatibility but never read or
    // written: rule caches are untrusted serialized data.
    let _ = cache_dir;
    let (rules, rules_hash) = load_rules(None, None)?;

    let mut yara_scanner = yara_x::Scanner::new(&rules);
    let start = Instant::now();
    let mut candidates = Vec::new();
    let mut targets = Vec::new();
    let mut all_findings = Vec::new();

    for path in paths {
        if start.elapsed() > MAX_SCAN_TIME {
            bail!("mod scan exceeded time budget");
        }
        collect_path(
            path,
            0,
            &mut candidates,
            &mut targets,
            &mut all_findings,
            start,
        )?;
    }
    candidates.sort();
    candidates.dedup();

    for file in candidates {
        if start.elapsed() > MAX_SCAN_TIME {
            bail!("mod scan exceeded time budget");
        }
        let meta = match std::fs::symlink_metadata(&file) {
            Ok(m) => m,
            Err(e) => {
                push_rejected(
                    &file,
                    0,
                    "unreadable-path",
                    format!("cannot inspect mod path: {e}"),
                    &mut targets,
                    &mut all_findings,
                );
                continue;
            }
        };
        if is_reparse_or_symlink(&meta) {
            push_rejected(
                &file,
                meta.len(),
                "symlink-mod",
                "mod path is a symlink or reparse point; refusing to follow".into(),
                &mut targets,
                &mut all_findings,
            );
            continue;
        }
        if !meta.is_file() {
            push_rejected(
                &file,
                meta.len(),
                "non-regular-file",
                "mod path is not a regular file or directory".into(),
                &mut targets,
                &mut all_findings,
            );
            continue;
        }

        let outcome = scan_regular_file(&file, policy, &mut yara_scanner, start)?;
        let status = if outcome.hard_failed
            || outcome
                .findings
                .iter()
                .any(|f| f.severity == Severity::Critical)
        {
            "rejected"
        } else if outcome
            .findings
            .iter()
            .any(|f| f.severity >= Severity::High)
        {
            "findings"
        } else {
            "ok"
        };
        all_findings.extend(outcome.findings.clone());
        targets.push(TargetReport {
            path: file,
            sha256: outcome.sha256,
            size: outcome.size,
            findings: outcome.findings,
            status: status.into(),
        });
    }

    let max_severity = all_findings.iter().map(|f| f.severity).max();
    let result = if all_findings.is_empty() {
        "CLEAN"
    } else {
        "FINDINGS"
    };
    Ok(ScanReport {
        schema: SCAN_SCHEMA.into(),
        scanner_version: crate::VERSION.into(),
        yara_engine: yara_x::VERSION.into(),
        rules_sha256: rules_hash,
        result: result.into(),
        max_severity,
        targets,
        findings: all_findings,
    })
}

fn collect_path(
    path: &Path,
    depth: usize,
    candidates: &mut Vec<PathBuf>,
    targets: &mut Vec<TargetReport>,
    findings: &mut Vec<Finding>,
    start: Instant,
) -> Result<()> {
    if start.elapsed() > MAX_SCAN_TIME {
        bail!("mod scan exceeded time budget");
    }
    let meta = match std::fs::symlink_metadata(path) {
        Ok(m) => m,
        Err(e) => {
            push_rejected(
                path,
                0,
                "unreadable-path",
                format!("cannot inspect mod path: {e}"),
                targets,
                findings,
            );
            return Ok(());
        }
    };
    if is_reparse_or_symlink(&meta) {
        push_rejected(
            path,
            meta.len(),
            "symlink-mod",
            "mod path is a symlink or reparse point; refusing to follow".into(),
            targets,
            findings,
        );
        return Ok(());
    }
    if meta.is_dir() {
        if depth > MAX_DIR_DEPTH {
            push_rejected(
                path,
                0,
                "directory-depth-limit",
                format!("directory nesting exceeds limit {MAX_DIR_DEPTH}"),
                targets,
                findings,
            );
            return Ok(());
        }
        let mut entries = Vec::new();
        match std::fs::read_dir(path) {
            Ok(rd) => {
                for entry in rd {
                    if start.elapsed() > MAX_SCAN_TIME {
                        bail!("mod scan exceeded time budget");
                    }
                    match entry {
                        Ok(e) => entries.push(e.path()),
                        Err(e) => {
                            push_rejected(
                                path,
                                0,
                                "unreadable-directory",
                                format!("reading directory failed: {e}"),
                                targets,
                                findings,
                            );
                            return Ok(());
                        }
                    }
                }
            }
            Err(e) => {
                push_rejected(
                    path,
                    0,
                    "unreadable-directory",
                    format!("reading directory failed: {e}"),
                    targets,
                    findings,
                );
                return Ok(());
            }
        }
        entries.sort();
        for entry in entries {
            collect_path(&entry, depth + 1, candidates, targets, findings, start)?;
        }
        return Ok(());
    }
    if !meta.is_file() {
        push_rejected(
            path,
            meta.len(),
            "non-regular-file",
            "mod path is not a regular file or directory".into(),
            targets,
            findings,
        );
        return Ok(());
    }
    if is_irrelevant_media(path) {
        return Ok(());
    }
    candidates.push(path.to_path_buf());
    Ok(())
}

fn push_rejected(
    path: &Path,
    size: u64,
    rule: &str,
    message: String,
    targets: &mut Vec<TargetReport>,
    findings: &mut Vec<Finding>,
) {
    let finding = Finding {
        severity: Severity::Critical,
        rule: rule.into(),
        location: path.display().to_string(),
        message,
    };
    findings.push(finding.clone());
    targets.push(TargetReport {
        path: path.to_path_buf(),
        sha256: String::new(),
        size,
        findings: vec![finding],
        status: "rejected".into(),
    });
}

fn is_irrelevant_media(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| e.to_ascii_lowercase())
        .map(|e| IRRELEVANT_MEDIA_EXTENSIONS.contains(&e.as_str()))
        .unwrap_or(false)
}

fn is_archive_path(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| {
            let lower = e.to_ascii_lowercase();
            lower == "jar" || lower == "zip"
        })
        .unwrap_or(false)
}

fn is_native_library_name(lower: &str) -> bool {
    [".dll", ".so", ".dylib", ".jnilib", ".exe"]
        .iter()
        .any(|ext| lower.ends_with(ext))
}

struct ScanOutcome {
    sha256: String,
    size: u64,
    findings: Vec<Finding>,
    hard_failed: bool,
}

fn critical_finding(rule: &str, location: &str, message: String) -> Finding {
    Finding {
        severity: Severity::Critical,
        rule: rule.into(),
        location: location.into(),
        message,
    }
}

fn scan_regular_file(
    path: &Path,
    policy: &ScanPolicy,
    yara_scanner: &mut yara_x::Scanner<'_>,
    start: Instant,
) -> Result<ScanOutcome> {
    let location = path.display().to_string();
    let mut outcome = ScanOutcome {
        sha256: String::new(),
        size: 0,
        findings: Vec::new(),
        hard_failed: false,
    };
    let mut file = match open_regular(path) {
        Ok(f) => f,
        Err(e) => {
            outcome.hard_failed = true;
            outcome.findings.push(critical_finding(
                "unreadable-file",
                &location,
                format!("opening file failed: {e:#}"),
            ));
            return Ok(outcome);
        }
    };
    let meta = match file.metadata() {
        Ok(m) => m,
        Err(e) => {
            outcome.hard_failed = true;
            outcome.findings.push(critical_finding(
                "unreadable-file",
                &location,
                format!("inspecting file failed: {e}"),
            ));
            return Ok(outcome);
        }
    };
    outcome.size = meta.len();
    if !meta.is_file() {
        outcome.hard_failed = true;
        outcome.findings.push(critical_finding(
            "non-regular-file",
            &location,
            "mod path is not a regular file".into(),
        ));
        return Ok(outcome);
    }
    if meta.len() > policy.max_file_bytes {
        outcome.hard_failed = true;
        let rule = if is_archive_path(path) {
            "archive-too-large"
        } else {
            "file-too-large"
        };
        outcome.findings.push(critical_finding(
            rule,
            &location,
            format!(
                "file size {} exceeds limit {}",
                meta.len(),
                policy.max_file_bytes
            ),
        ));
        return Ok(outcome);
    }

    if is_archive_path(path) {
        match sha256_seekable(&mut file, start) {
            Ok(hash) => outcome.sha256 = hash,
            Err(e) => {
                outcome.hard_failed = true;
                outcome.findings.push(critical_finding(
                    "unreadable-file",
                    &location,
                    format!("hashing file failed: {e:#}"),
                ));
                return Ok(outcome);
            }
        }
        match zip::ZipArchive::new(file) {
            Ok(mut archive) => {
                let mut budget = ArchiveBudget {
                    entries_seen: 0,
                    total_uncompressed: 0,
                    max_entries: policy.max_entries,
                    max_entry_bytes: policy.max_entry_bytes,
                    max_total_bytes: policy.max_total_bytes,
                };
                scan_archive(
                    &mut archive,
                    &location,
                    yara_scanner,
                    &mut budget,
                    &mut outcome.findings,
                    &mut outcome.hard_failed,
                    0,
                    start,
                )?;
            }
            Err(e) => {
                outcome.hard_failed = true;
                outcome.findings.push(critical_finding(
                    "invalid-archive",
                    &location,
                    format!("not a readable ZIP/JAR: {e}"),
                ));
            }
        }
    } else {
        let data = match read_bounded_file(&mut file, policy.max_file_bytes, start) {
            Ok(d) => d,
            Err(ReadBoundedError::TooLarge) => {
                outcome.hard_failed = true;
                outcome.findings.push(critical_finding(
                    "file-too-large",
                    &location,
                    format!("file exceeds limit {} while reading", policy.max_file_bytes),
                ));
                return Ok(outcome);
            }
            Err(ReadBoundedError::Io(e)) => {
                outcome.hard_failed = true;
                outcome.findings.push(critical_finding(
                    "unreadable-file",
                    &location,
                    format!("reading file failed: {e}"),
                ));
                return Ok(outcome);
            }
            Err(ReadBoundedError::Time) => bail!("mod scan exceeded time budget"),
        };
        outcome.size = data.len() as u64;
        outcome.sha256 = sha256_bytes(&data);
        scan_data(
            &location,
            &data,
            yara_scanner,
            &mut outcome.findings,
            &mut outcome.hard_failed,
            start,
        )?;
    }
    Ok(outcome)
}

enum ReadBoundedError {
    TooLarge,
    Io(std::io::Error),
    Time,
}

fn read_bounded_file(
    file: &mut File,
    max: u64,
    start: Instant,
) -> std::result::Result<Vec<u8>, ReadBoundedError> {
    let mut data = Vec::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        if start.elapsed() > MAX_SCAN_TIME {
            return Err(ReadBoundedError::Time);
        }
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if (data.len() as u64).saturating_add(n as u64) > max {
                    return Err(ReadBoundedError::TooLarge);
                }
                data.extend_from_slice(&buf[..n]);
            }
            Err(e) => return Err(ReadBoundedError::Io(e)),
        }
    }
    Ok(data)
}

fn sha256_seekable(file: &mut File, start: Instant) -> Result<String> {
    file.seek(SeekFrom::Start(0))?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        if start.elapsed() > MAX_SCAN_TIME {
            bail!("mod scan exceeded time budget");
        }
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    file.seek(SeekFrom::Start(0))?;
    Ok(hex::encode(hasher.finalize()))
}

fn archive_name_is_safe(name: &str) -> bool {
    if name.is_empty() || name.contains('\0') || name.contains('\\') {
        return false;
    }
    let path = Path::new(name);
    if path.is_absolute() {
        return false;
    }
    !path.components().any(|c| {
        matches!(
            c,
            std::path::Component::ParentDir
                | std::path::Component::RootDir
                | std::path::Component::Prefix(_)
        )
    })
}

struct ArchiveBudget {
    entries_seen: usize,
    total_uncompressed: u64,
    max_entries: usize,
    max_entry_bytes: u64,
    max_total_bytes: u64,
}

#[allow(clippy::too_many_arguments)]
fn scan_archive<R: Read + Seek>(
    archive: &mut zip::ZipArchive<R>,
    prefix: &str,
    yara_scanner: &mut yara_x::Scanner<'_>,
    budget: &mut ArchiveBudget,
    findings: &mut Vec<Finding>,
    hard_failed: &mut bool,
    depth: usize,
    start: Instant,
) -> Result<()> {
    if archive.len() > budget.max_entries.saturating_sub(budget.entries_seen) {
        *hard_failed = true;
        findings.push(critical_finding(
            "archive-too-many-entries",
            prefix,
            format!(
                "archive has {} entries, exceeding remaining budget {}",
                archive.len(),
                budget.max_entries.saturating_sub(budget.entries_seen)
            ),
        ));
        return Ok(());
    }
    for i in 0..archive.len() {
        if start.elapsed() > MAX_SCAN_TIME {
            bail!("mod scan exceeded time budget");
        }
        budget.entries_seen += 1;
        if budget.entries_seen > budget.max_entries {
            *hard_failed = true;
            findings.push(critical_finding(
                "archive-too-many-entries",
                prefix,
                format!("archive entry count exceeds limit {}", budget.max_entries),
            ));
            break;
        }
        let mut entry = match archive.by_index(i) {
            Ok(e) => e,
            Err(e) => {
                *hard_failed = true;
                findings.push(critical_finding(
                    "invalid-entry",
                    &format!("{prefix}!#{i}"),
                    format!("cannot read archive entry: {e}"),
                ));
                continue;
            }
        };
        let name = match entry.name() {
            Ok(name) => name.into_owned(),
            Err(e) => {
                *hard_failed = true;
                findings.push(critical_finding(
                    "invalid-entry",
                    &format!("{prefix}!#{i}"),
                    format!("cannot read archive entry name: {e}"),
                ));
                continue;
            }
        };
        let location = format!("{prefix}!{name}");
        if !archive_name_is_safe(&name) || entry.enclosed_name().is_none() {
            *hard_failed = true;
            findings.push(critical_finding(
                "path-traversal-entry",
                &location,
                "archive entry path escapes the archive root".into(),
            ));
            continue;
        }
        if let Some(mode) = entry.unix_mode() {
            let kind = mode & 0o170000;
            if kind == 0o120000 {
                *hard_failed = true;
                findings.push(critical_finding(
                    "symlink-entry",
                    &location,
                    "archive contains a symbolic link entry".into(),
                ));
                continue;
            }
            if kind != 0 && kind != 0o100000 && kind != 0o040000 {
                *hard_failed = true;
                findings.push(critical_finding(
                    "non-regular-entry",
                    &location,
                    "archive contains a non-regular file entry".into(),
                ));
                continue;
            }
        }
        if entry.is_dir() {
            continue;
        }
        let declared = entry.size();
        if declared > budget.max_entry_bytes {
            *hard_failed = true;
            findings.push(critical_finding(
                "entry-too-large",
                &location,
                format!("declared entry size {declared} exceeds limit"),
            ));
            continue;
        }
        if budget.total_uncompressed.saturating_add(declared) > budget.max_total_bytes {
            *hard_failed = true;
            findings.push(critical_finding(
                "archive-expansion-limit",
                &location,
                "archive uncompressed size exceeds total limit".into(),
            ));
            break;
        }
        let remaining = budget
            .max_total_bytes
            .saturating_sub(budget.total_uncompressed);
        let cap = budget.max_entry_bytes.min(remaining);
        let mut data = Vec::new();
        let mut limited = (&mut entry).take(cap.saturating_add(1));
        let mut buf = [0u8; 64 * 1024];
        let mut read_error = false;
        loop {
            if start.elapsed() > MAX_SCAN_TIME {
                bail!("mod scan exceeded time budget");
            }
            match limited.read(&mut buf) {
                Ok(0) => break,
                Ok(n) => {
                    data.extend_from_slice(&buf[..n]);
                    if data.len() as u64 > cap {
                        break;
                    }
                }
                Err(e) => {
                    *hard_failed = true;
                    findings.push(critical_finding(
                        "entry-read-error",
                        &location,
                        format!("reading entry failed: {e}"),
                    ));
                    read_error = true;
                    break;
                }
            }
        }
        if read_error {
            continue;
        }
        if data.len() as u64 > cap {
            *hard_failed = true;
            if remaining <= budget.max_entry_bytes {
                findings.push(critical_finding(
                    "archive-expansion-limit",
                    &location,
                    "archive uncompressed size exceeds total limit while decompressing".into(),
                ));
                break;
            }
            findings.push(critical_finding(
                "entry-too-large",
                &location,
                "entry exceeded size limit while decompressing".into(),
            ));
            continue;
        }
        budget.total_uncompressed = budget.total_uncompressed.saturating_add(data.len() as u64);

        scan_data(&location, &data, yara_scanner, findings, hard_failed, start)?;

        let lower = location.to_ascii_lowercase();
        if lower.ends_with(".jar") || lower.ends_with(".zip") {
            if depth >= MAX_NESTING {
                *hard_failed = true;
                findings.push(critical_finding(
                    "nested-depth-limit",
                    &location,
                    format!("nested archive depth exceeds limit {MAX_NESTING}"),
                ));
                continue;
            }
            match zip::ZipArchive::new(Cursor::new(data)) {
                Ok(mut nested) => {
                    let nested_prefix = format!("{location}!");
                    scan_archive(
                        &mut nested,
                        &nested_prefix,
                        yara_scanner,
                        budget,
                        findings,
                        hard_failed,
                        depth + 1,
                        start,
                    )?;
                }
                Err(e) => {
                    *hard_failed = true;
                    findings.push(critical_finding(
                        "invalid-nested-archive",
                        &location,
                        format!("nested archive is not a readable ZIP/JAR: {e}"),
                    ));
                }
            }
        }
    }
    Ok(())
}

fn scan_data(
    location: &str,
    data: &[u8],
    yara_scanner: &mut yara_x::Scanner<'_>,
    findings: &mut Vec<Finding>,
    hard_failed: &mut bool,
    start: Instant,
) -> Result<()> {
    let lower = location.to_ascii_lowercase();
    if lower.ends_with(".class") {
        match analyze_class(data) {
            Ok(class) => analyze_class_findings(&class, location, findings),
            Err(e) => {
                *hard_failed = true;
                findings.push(critical_finding(
                    "invalid-class-file",
                    location,
                    format!("could not parse class file: {e}"),
                ));
            }
        }
    }
    if is_native_library_name(&lower) {
        findings.push(Finding {
            severity: Severity::High,
            rule: "native-library-entry".into(),
            location: location.to_string(),
            message: "mod contains a native library".into(),
        });
    }
    if start.elapsed() > MAX_SCAN_TIME {
        bail!("mod scan exceeded time budget");
    }
    yara_scanner.set_timeout(MAX_SCAN_TIME.saturating_sub(start.elapsed()));
    match yara_scanner.scan(data) {
        Ok(results) => {
            for rule in results.matching_rules() {
                let id = rule.identifier();
                let severity = yara_severity(id);
                findings.push(Finding {
                    severity,
                    rule: format!("yara:{id}"),
                    location: location.to_string(),
                    message: format!("YARA-X rule {id} matched"),
                });
            }
        }
        Err(e) => {
            *hard_failed = true;
            findings.push(critical_finding(
                "yara-scan-error",
                location,
                format!("YARA-X scan failed: {e}"),
            ));
        }
    }
    Ok(())
}

fn yara_severity(rule: &str) -> Severity {
    match rule {
        "szb_obfuscated_blob" => Severity::Low,
        "szb_credential_paths"
        | "szb_process_execution"
        | "szb_lua_dangerous"
        | "szb_network_access"
        | "szb_native_library_load"
        | "szb_dynamic_class_loading"
        | "szb_persistence_paths"
        | "szb_native_binary" => Severity::High,
        _ => Severity::Medium,
    }
}

#[derive(Debug, Default)]
struct ClassSummary {
    class_refs: BTreeSet<String>,
    method_refs: BTreeSet<(String, String)>,
    strings: BTreeSet<String>,
}

enum CpEntry {
    Utf8(String),
    Class(u16),
    NameAndType(u16),
    Ref(u16, u16),
    String(u16),
    Other,
}

fn analyze_class(bytes: &[u8]) -> Result<ClassSummary> {
    if bytes.len() < 10 {
        bail!("class file too short");
    }
    let mut r = ByteReader::new(bytes);
    if r.u32()? != 0xCAFEBABE {
        bail!("bad class file magic");
    }
    let _minor = r.u16()?;
    let _major = r.u16()?;
    let cp_count = r.u16()? as usize;
    if cp_count == 0 {
        bail!("empty constant pool");
    }
    let mut entries: Vec<CpEntry> = Vec::with_capacity(cp_count);
    entries.push(CpEntry::Other); // index 0 is unused
    let mut i = 1;
    while i < cp_count {
        let tag = r.u8()?;
        match tag {
            1 => {
                let len = r.u16()? as usize;
                let raw = r.bytes(len)?;
                entries.push(CpEntry::Utf8(String::from_utf8_lossy(raw).into_owned()));
            }
            3 | 4 => {
                r.skip(4)?;
                entries.push(CpEntry::Other);
            }
            5..=6 => {
                r.skip(8)?;
                entries.push(CpEntry::Other);
                entries.push(CpEntry::Other);
                i += 1;
            }
            7 => entries.push(CpEntry::Class(r.u16()?)),
            8 => entries.push(CpEntry::String(r.u16()?)),
            9..=11 => entries.push(CpEntry::Ref(r.u16()?, r.u16()?)),
            12 => {
                let name = r.u16()?;
                let _descriptor = r.u16()?;
                entries.push(CpEntry::NameAndType(name));
            }
            15 => {
                r.skip(3)?;
                entries.push(CpEntry::Other);
            }
            16 => {
                r.skip(2)?;
                entries.push(CpEntry::Other);
            }
            17 | 18 => {
                r.skip(4)?;
                entries.push(CpEntry::Other);
            }
            19 | 20 => {
                r.skip(2)?;
                entries.push(CpEntry::Other);
            }
            other => bail!("unknown constant pool tag {other}"),
        }
        i += 1;
    }
    let utf8 = |idx: u16| -> Option<String> {
        match entries.get(idx as usize) {
            Some(CpEntry::Utf8(s)) => Some(s.clone()),
            _ => None,
        }
    };
    let class_name = |idx: u16| -> Option<String> {
        match entries.get(idx as usize) {
            Some(CpEntry::Class(name_idx)) => utf8(*name_idx),
            _ => None,
        }
    };
    let mut summary = ClassSummary::default();
    for entry in &entries {
        match entry {
            CpEntry::Class(name_idx) => {
                if let Some(name) = utf8(*name_idx) {
                    summary.class_refs.insert(name);
                }
            }
            CpEntry::Ref(class_idx, nat_idx) => {
                if let (Some(class), Some(CpEntry::NameAndType(name_idx))) =
                    (class_name(*class_idx), entries.get(*nat_idx as usize))
                    && let Some(name) = utf8(*name_idx)
                {
                    summary.method_refs.insert((class, name));
                }
            }
            CpEntry::String(utf8_idx) => {
                if let Some(s) = utf8(*utf8_idx) {
                    summary.strings.insert(s);
                }
            }
            _ => {}
        }
    }
    Ok(summary)
}

struct ByteReader<'a> {
    bytes: &'a [u8],
    pos: usize,
}
impl<'a> ByteReader<'a> {
    fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, pos: 0 }
    }
    fn u8(&mut self) -> Result<u8> {
        let b = *self
            .bytes
            .get(self.pos)
            .ok_or_else(|| anyhow!("truncated class file"))?;
        self.pos += 1;
        Ok(b)
    }
    fn u16(&mut self) -> Result<u16> {
        let hi = self.u8()? as u16;
        let lo = self.u8()? as u16;
        Ok((hi << 8) | lo)
    }
    fn u32(&mut self) -> Result<u32> {
        let hi = self.u16()? as u32;
        let lo = self.u16()? as u32;
        Ok((hi << 16) | lo)
    }
    fn skip(&mut self, n: usize) -> Result<()> {
        if self
            .pos
            .checked_add(n)
            .map(|p| p <= self.bytes.len())
            .unwrap_or(false)
        {
            self.pos += n;
            Ok(())
        } else {
            bail!("truncated class file")
        }
    }
    fn bytes(&mut self, n: usize) -> Result<&'a [u8]> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or_else(|| anyhow!("class file length overflow"))?;
        if end > self.bytes.len() {
            bail!("truncated class file");
        }
        let slice = &self.bytes[self.pos..end];
        self.pos = end;
        Ok(slice)
    }
}

fn analyze_class_findings(class: &ClassSummary, location: &str, findings: &mut Vec<Finding>) {
    let dangerous_classes: &[(&str, &str)] = &[
        ("java/lang/ProcessBuilder", "process-exec"),
        ("java/lang/ProcessImpl", "process-exec"),
        ("java/lang/Runtime", "process-exec"),
        ("java/net/Socket", "network"),
        ("java/net/URL", "network"),
        ("java/net/URLConnection", "network"),
        ("java/net/http/HttpClient", "network"),
        ("javax/net/ssl/SSLSocket", "network"),
        ("java/nio/channels/SocketChannel", "network"),
        ("java/lang/System", "native-or-env"),
        ("java/lang/ClassLoader", "dynamic-class-loading"),
        (
            "java/lang/invoke/MethodHandles$Lookup",
            "dynamic-class-loading",
        ),
        ("sun/misc/Unsafe", "dynamic-class-loading"),
        ("jdk/internal/misc/Unsafe", "dynamic-class-loading"),
        ("java/lang/reflect/Method", "reflection"),
        ("java/lang/reflect/Field", "reflection"),
        ("com/sun/jna", "native"),
        ("java/lang/foreign", "native"),
    ];
    for (name, tag) in dangerous_classes {
        if class.class_refs.contains(*name) {
            let severity = if *tag == "reflection" || *tag == "native-or-env" {
                Severity::Low
            } else {
                Severity::High
            };
            findings.push(Finding {
                severity,
                rule: format!("class:{tag}"),
                location: location.to_string(),
                message: format!("references class {name}"),
            });
        }
    }
    let dangerous_methods: &[(&str, &str, Severity)] = &[
        ("java/lang/Runtime", "exec", Severity::High),
        ("java/lang/ProcessBuilder", "start", Severity::High),
        ("java/lang/System", "load", Severity::High),
        ("java/lang/System", "loadLibrary", Severity::High),
        ("java/lang/Runtime", "loadLibrary", Severity::High),
        ("java/lang/ClassLoader", "defineClass", Severity::High),
        (
            "java/lang/invoke/MethodHandles$Lookup",
            "defineClass",
            Severity::High,
        ),
        (
            "java/lang/reflect/AccessibleObject",
            "setAccessible",
            Severity::Medium,
        ),
        ("java/net/Socket", "connect", Severity::High),
        ("java/net/URL", "openConnection", Severity::High),
        ("java/net/URL", "openStream", Severity::High),
        ("java/net/http/HttpClient", "send", Severity::High),
        ("java/nio/file/Files", "readAllBytes", Severity::Low),
        ("java/nio/file/Files", "write", Severity::Low),
        ("java/lang/Runtime", "addShutdownHook", Severity::Low),
    ];
    for (cls, method, severity) in dangerous_methods {
        if class
            .method_refs
            .iter()
            .any(|(c, m)| c == cls && m == method)
        {
            findings.push(Finding {
                severity: *severity,
                rule: format!("call:{cls}.{method}"),
                location: location.to_string(),
                message: format!("calls {cls}.{method}"),
            });
        }
    }
    let suspicious_strings: &[(&str, &str, Severity)] = &[
        (".ssh", "credential-path", Severity::High),
        ("id_rsa", "credential-path", Severity::High),
        ("id_ed25519", "credential-path", Severity::High),
        (".aws", "credential-path", Severity::High),
        ("Login Data", "browser-data", Severity::High),
        ("Library/Keychains", "keychain", Severity::High),
        (".git-credentials", "credential-path", Severity::High),
        (".netrc", "credential-path", Severity::High),
        ("LaunchAgents", "persistence", Severity::High),
        ("LaunchDaemons", "persistence", Severity::High),
        ("CurrentVersion\\Run", "persistence", Severity::High),
        ("/etc/shadow", "credential-path", Severity::High),
        ("/bin/sh", "shell-command", Severity::Medium),
        ("/bin/bash", "shell-command", Severity::Medium),
        ("cmd.exe", "shell-command", Severity::Medium),
        ("powershell", "shell-command", Severity::Medium),
    ];
    for s in &class.strings {
        for (needle, tag, severity) in suspicious_strings {
            if s.contains(needle) {
                findings.push(Finding {
                    severity: *severity,
                    rule: format!("string:{tag}"),
                    location: location.to_string(),
                    message: format!("string literal contains {needle:?}"),
                });
            }
        }
    }
    // De-duplicate identical findings (same rule/location/message).
    findings.sort_by(|a, b| {
        (a.location.as_str(), a.rule.as_str(), a.message.as_str()).cmp(&(
            b.location.as_str(),
            b.rule.as_str(),
            b.message.as_str(),
        ))
    });
    findings
        .dedup_by(|a, b| a.location == b.location && a.rule == b.rule && a.message == b.message);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_rules_compile() {
        let (rules, hash) = load_rules(None, None).unwrap();
        assert!(!hash.is_empty());
        let mut scanner = yara_x::Scanner::new(&rules);
        let results = scanner
            .scan(b"java/lang/ProcessBuilder /bin/sh .ssh/id_rsa".as_slice())
            .unwrap();
        let ids: Vec<String> = results
            .matching_rules()
            .map(|r| r.identifier().to_string())
            .collect();
        assert!(ids.iter().any(|id| id == "szb_process_execution"));
        assert!(ids.iter().any(|id| id == "szb_credential_paths"));
    }

    #[test]
    fn builtin_rules_ignore_cache_and_extra_rules() {
        let dir = tempfile::tempdir().unwrap();
        let rules_dir = dir.path().join("rules");
        std::fs::create_dir_all(&rules_dir).unwrap();
        std::fs::write(
            rules_dir.join("extra.yar"),
            "rule szb_extra { strings: $a = \"EXTRA_MARKER\" condition: $a }",
        )
        .unwrap();
        let cache = dir.path().join("cache");
        let (rules, h1) = load_rules(Some(&rules_dir), Some(&cache)).unwrap();
        let mut scanner = yara_x::Scanner::new(&rules);
        let results = scanner.scan(b"EXTRA_MARKER".as_slice()).unwrap();
        assert!(
            !results
                .matching_rules()
                .any(|r| r.identifier() == "szb_extra")
        );
        assert!(!cache.exists());
        let (_, h2) = load_rules(Some(&rules_dir), Some(&cache)).unwrap();
        assert_eq!(h1, h2);
    }

    #[test]
    fn parses_minimal_class_file() {
        // Minimal class with a constant pool containing "java/lang/ProcessBuilder"
        // and a Class entry. Hand-assembled enough for the constant-pool parser.
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&[0xCA, 0xFE, 0xBA, 0xBE, 0, 0, 0, 65]);
        let cp_count: u16 = 3;
        bytes.extend_from_slice(&cp_count.to_be_bytes());
        // #1 Utf8 "java/lang/ProcessBuilder"
        bytes.push(1);
        let s = b"java/lang/ProcessBuilder";
        bytes.extend_from_slice(&(s.len() as u16).to_be_bytes());
        bytes.extend_from_slice(s);
        // #2 Class #1
        bytes.push(7);
        bytes.extend_from_slice(&1u16.to_be_bytes());
        let summary = analyze_class(&bytes).unwrap();
        assert!(summary.class_refs.contains("java/lang/ProcessBuilder"));
    }

    #[test]
    fn name_and_type_consumes_both_indexes_before_a_method_ref() {
        // JVM §4.4.6. The descriptor index is a separate u2.
        let mut data = vec![0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 65, 0, 7];
        for s in [
            "java/lang/Runtime",
            "exec",
            "(Ljava/lang/String;)Ljava/lang/Process;",
        ] {
            data.extend_from_slice(&[1, 0, s.len() as u8]);
            data.extend_from_slice(s.as_bytes());
        }
        data.extend_from_slice(&[7, 0, 1, 12, 0, 2, 0, 3, 10, 0, 4, 0, 5]);
        let summary = analyze_class(&data).unwrap();
        assert!(
            summary
                .method_refs
                .contains(&("java/lang/Runtime".into(), "exec".into()))
        );
        data.truncate(data.len() - 6);
        assert!(analyze_class(&data).is_err());
    }

    #[test]
    fn rejects_bad_class_magic() {
        assert!(analyze_class(b"not a class").is_err());
    }

    #[test]
    fn should_block_hard_blocks_critical_and_rejected_only() {
        let policy = ScanPolicy::default();
        let mut report = ScanReport {
            schema: SCAN_SCHEMA.into(),
            scanner_version: "test".into(),
            yara_engine: "test".into(),
            rules_sha256: String::new(),
            result: "FINDINGS".into(),
            max_severity: Some(Severity::High),
            targets: vec![],
            findings: vec![Finding {
                severity: Severity::High,
                rule: "test".into(),
                location: "x".into(),
                message: "x".into(),
            }],
        };
        assert!(!report.should_block(&policy));
        report.findings.push(Finding {
            severity: Severity::Critical,
            rule: "critical".into(),
            location: "x".into(),
            message: "x".into(),
        });
        assert!(report.should_block(&policy));
        report.findings.clear();
        report.targets.push(TargetReport {
            path: PathBuf::from("x"),
            sha256: String::new(),
            size: 0,
            findings: vec![],
            status: "rejected".into(),
        });
        assert!(report.should_block(&policy));
    }
}
