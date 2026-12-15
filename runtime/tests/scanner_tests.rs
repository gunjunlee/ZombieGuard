use secure_zombie_buddy::policy::ScanPolicy;
use secure_zombie_buddy::scanner::{Severity, scan_paths};
use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;

fn minimal_class_with(strings: &[&str]) -> Vec<u8> {
    // Build a valid-enough class constant pool: magic/version + Utf8 entries +
    // String entries referencing them. No methods/fields/attributes are needed
    // for the constant-pool scanner.
    let mut utf8s: Vec<Vec<u8>> = strings.iter().map(|s| s.as_bytes().to_vec()).collect();
    // Ensure ProcessBuilder class ref is present too.
    utf8s.push(b"java/lang/ProcessBuilder".to_vec());
    let cp_count = 1 + utf8s.len() * 2;
    let mut out = Vec::new();
    out.extend_from_slice(&[0xCA, 0xFE, 0xBA, 0xBE, 0, 0, 0, 65]);
    out.extend_from_slice(&(cp_count as u16).to_be_bytes());
    for (i, s) in utf8s.iter().enumerate() {
        let utf8_idx = (1 + i * 2) as u16;
        // Utf8
        out.push(1);
        out.extend_from_slice(&(s.len() as u16).to_be_bytes());
        out.extend_from_slice(s);
        // Class entry for ProcessBuilder, String entry for others
        if s == b"java/lang/ProcessBuilder" {
            out.push(7);
            out.extend_from_slice(&utf8_idx.to_be_bytes());
        } else {
            out.push(8);
            out.extend_from_slice(&utf8_idx.to_be_bytes());
        }
    }
    out
}

fn jar_bytes(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
        for (name, data) in entries {
            zip.start_file(*name, opts).unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
    }
    cursor.into_inner()
}

fn write_jar(path: &std::path::Path, entries: &[(&str, &[u8])]) {
    std::fs::write(path, jar_bytes(entries)).unwrap();
}

fn write_deflated_jar(path: &std::path::Path, name: &str, data: &[u8]) {
    let file = std::fs::File::create(path).unwrap();
    let mut zip = zip::ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    zip.start_file(name, opts).unwrap();
    zip.write_all(data).unwrap();
    zip.finish().unwrap();
}

#[test]
fn scans_jar_and_flags_exec_and_credentials() {
    let dir = tempfile::tempdir().unwrap();
    let jar = dir.path().join("EvilMod.jar");
    let class = minimal_class_with(&["/bin/sh", ".ssh/id_rsa"]);
    write_jar(
        &jar,
        &[("evil/Evil.class", &class), ("mod.info", b"id=Evil")],
    );
    let policy = ScanPolicy::default();
    let report = scan_paths(&[jar], &policy, None).unwrap();
    assert_eq!(report.result, "FINDINGS");
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.rule.contains("process-exec"))
    );
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.rule == "yara:szb_credential_paths")
    );
    assert!(report.findings.iter().any(|f| f.severity >= Severity::High));
    assert!(
        !report
            .findings
            .iter()
            .any(|f| f.severity == Severity::Critical)
    );
    assert!(!report.should_block(&policy));
    assert_eq!(report.targets.len(), 1);
    assert_eq!(report.targets[0].sha256.len(), 64);
}

#[test]
fn scans_bin_extension_instead_of_skipping() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("payload.bin");
    std::fs::write(&bin, b"os.execute('id') .ssh/id_rsa").unwrap();

    let report = scan_paths(&[bin], &ScanPolicy::default(), None).unwrap();
    assert_eq!(report.targets.len(), 1);
    assert!(report.targets[0].path.ends_with("payload.bin"));
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.rule == "yara:szb_lua_dangerous")
    );
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.rule == "yara:szb_credential_paths")
    );
}

#[test]
fn rejects_entry_exceeding_size_limit_with_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let jar = dir.path().join("Bomb.jar");
    let big = vec![b'A'; 32 * 1024 * 1024 + 1];
    write_deflated_jar(&jar, "big.bin", &big);
    let policy = ScanPolicy::default();
    let report = scan_paths(&[jar], &policy, None).unwrap();
    assert!(report.findings.iter().any(|f| f.rule == "entry-too-large"));
    assert!(report.should_block(&policy));
}

#[test]
fn rejects_path_traversal_and_symlink_entries() {
    let dir = tempfile::tempdir().unwrap();
    let jar = dir.path().join("Traversal.jar");
    let file = std::fs::File::create(&jar).unwrap();
    let mut zip = zip::ZipWriter::new(file);
    let opts = SimpleFileOptions::default().compression_method(zip::CompressionMethod::Stored);
    zip.start_file("../escape.txt", opts).unwrap();
    zip.write_all(b"escape").unwrap();
    zip.start_file("..\\escape.txt", opts).unwrap();
    zip.write_all(b"escape").unwrap();
    zip.add_symlink("link", "/etc/passwd", opts).unwrap();
    zip.finish().unwrap();
    let policy = ScanPolicy::default();
    let report = scan_paths(&[jar], &policy, None).unwrap();
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.rule == "path-traversal-entry")
    );
    assert!(report.findings.iter().any(|f| f.rule == "symlink-entry"));
    assert!(report.should_block(&policy));
}

#[test]
fn builtin_rules_only_and_no_rule_cache() {
    let dir = tempfile::tempdir().unwrap();
    let rules = dir.path().join("rules");
    std::fs::create_dir_all(&rules).unwrap();
    std::fs::write(
        rules.join("extra.yar"),
        "rule szb_extra { strings: $a = \"EXTRA_MARKER\" condition: $a }",
    )
    .unwrap();
    let cache = dir.path().join("cache");
    let jar = dir.path().join("Mod.jar");
    write_jar(&jar, &[("mod.info", b"EXTRA_MARKER")]);
    let report = scan_paths(&[jar], &ScanPolicy::default(), Some(&cache)).unwrap();
    assert!(!report.findings.iter().any(|f| f.rule.contains("szb_extra")));
    assert!(!cache.exists());
}

#[test]
fn scans_standalone_lua_class_and_native_and_excludes_media() {
    let dir = tempfile::tempdir().unwrap();
    let mod_dir = dir.path().join("Mod");
    std::fs::create_dir_all(&mod_dir).unwrap();
    std::fs::write(mod_dir.join("script.lua"), b"os.execute('id')\n").unwrap();
    let class = minimal_class_with(&["/bin/sh", ".ssh/id_rsa"]);
    std::fs::write(mod_dir.join("Thing.class"), &class).unwrap();
    std::fs::write(mod_dir.join("libevil.so"), b"\x7fELF\x02\x01\x01\x00").unwrap();
    std::fs::write(mod_dir.join("icon.png"), b"os.execute('id') .ssh/id_rsa").unwrap();

    let report = scan_paths(&[mod_dir], &ScanPolicy::default(), None).unwrap();
    assert_eq!(report.targets.len(), 3);
    assert!(report.targets.iter().all(|t| !t.path.ends_with("icon.png")));
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.rule == "yara:szb_lua_dangerous" && f.location.ends_with("script.lua"))
    );
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.rule.contains("process-exec") && f.location.ends_with("Thing.class"))
    );
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.rule == "native-library-entry" && f.location.ends_with("libevil.so"))
    );
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.rule == "yara:szb_native_binary" && f.location.ends_with("libevil.so"))
    );
}

#[cfg(unix)]
#[test]
fn rejects_symlink_dirs_files_and_non_regular_files() {
    use std::os::unix::fs::symlink;

    let dir = tempfile::tempdir().unwrap();
    let outside = dir.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("outside.lua"), b"os.execute('id')").unwrap();
    let mod_dir = dir.path().join("Mod");
    std::fs::create_dir_all(&mod_dir).unwrap();
    symlink(&outside, mod_dir.join("linked-dir")).unwrap();
    symlink(outside.join("outside.lua"), mod_dir.join("linked.lua")).unwrap();

    let policy = ScanPolicy::default();
    let report = scan_paths(&[mod_dir], &policy, None).unwrap();
    assert!(report.should_block(&policy));
    assert!(report.findings.iter().any(|f| f.rule == "symlink-mod"));
    assert!(
        report
            .targets
            .iter()
            .any(|t| t.status == "rejected" && t.path.ends_with("linked-dir"))
    );

    let report = scan_paths(&[std::path::PathBuf::from("/dev/null")], &policy, None).unwrap();
    assert!(report.should_block(&policy));
    assert!(report.findings.iter().any(|f| f.rule == "non-regular-file"));
}

#[test]
fn rejects_malformed_archives_nested_archives_and_depth_limit() {
    let dir = tempfile::tempdir().unwrap();
    let policy = ScanPolicy::default();

    let bad = dir.path().join("Bad.jar");
    std::fs::write(&bad, b"not a zip archive").unwrap();
    let report = scan_paths(&[bad], &policy, None).unwrap();
    assert!(report.findings.iter().any(|f| f.rule == "invalid-archive"));
    assert!(report.should_block(&policy));

    let nested_bad = dir.path().join("NestedBad.jar");
    write_jar(&nested_bad, &[("inner.jar", b"not a zip archive")]);
    let report = scan_paths(&[nested_bad], &policy, None).unwrap();
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.rule == "invalid-nested-archive")
    );
    assert!(report.should_block(&policy));

    let level3 = jar_bytes(&[("x.txt", b"hi")]);
    let level2 = jar_bytes(&[("c.jar", &level3)]);
    let level1 = jar_bytes(&[("b.jar", &level2)]);
    let too_deep = jar_bytes(&[("a.jar", &level1)]);
    let deep_path = dir.path().join("Deep.jar");
    std::fs::write(&deep_path, too_deep).unwrap();
    let report = scan_paths(&[deep_path], &policy, None).unwrap();
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.rule == "nested-depth-limit")
    );
    assert!(report.should_block(&policy));
}

#[test]
fn rejects_malformed_class_files_standalone_and_in_archive() {
    let dir = tempfile::tempdir().unwrap();
    let policy = ScanPolicy::default();

    let mod_dir = dir.path().join("Mod");
    std::fs::create_dir_all(&mod_dir).unwrap();
    std::fs::write(mod_dir.join("Bad.class"), b"not a class file").unwrap();
    let report = scan_paths(&[mod_dir], &policy, None).unwrap();
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.rule == "invalid-class-file")
    );
    assert!(report.should_block(&policy));

    let jar = dir.path().join("BadClass.jar");
    write_jar(&jar, &[("evil/Bad.class", b"not a class file")]);
    let report = scan_paths(&[jar], &policy, None).unwrap();
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.rule == "invalid-class-file")
    );
    assert!(report.should_block(&policy));
}

#[test]
fn enforces_archive_total_and_entry_count_limits() {
    let dir = tempfile::tempdir().unwrap();
    let policy = ScanPolicy {
        max_entry_bytes: 16,
        max_total_bytes: 24,
        max_entries: 10,
        max_file_bytes: 1024,
    };

    let jar = dir.path().join("Many.jar");
    write_jar(
        &jar,
        &[
            ("a.txt", b"1234567890"),
            ("b.txt", b"1234567890"),
            ("c.txt", b"1234567890"),
        ],
    );
    let report = scan_paths(&[jar], &policy, None).unwrap();
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.rule == "archive-expansion-limit")
    );
    assert!(report.should_block(&policy));

    let jar2 = dir.path().join("TooMany.jar");
    write_jar(&jar2, &[("a.txt", b"a"), ("b.txt", b"b")]);
    let policy2 = ScanPolicy {
        max_entries: 1,
        ..policy
    };
    let report2 = scan_paths(&[jar2], &policy2, None).unwrap();
    assert!(
        report2
            .findings
            .iter()
            .any(|f| f.rule == "archive-too-many-entries")
    );
    assert!(report2.should_block(&policy2));
}
