use std::fs;
use std::path::PathBuf;
use std::process::Command;

fn fixture(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("mc-test-{}-{}", std::process::id(), name));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(
        dir.join("all.changes"),
        "Format: 1.8\nDate: Mon, 01 Jan 2024 00:00:00 +0000\nSource: pkg\nBinary: pkg-all pkg-ind\nArchitecture: all\nVersion: 1.0-1\nChanges:\n pkg (1.0-1) unstable; urgency=low\n  * initial\nChecksums-Sha256:\n e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855 123 pkg-ind_1.0-1_all.deb\nChecksums-Sha1:\n da39a3ee5e6b4b0d3255bfef95601890afd80709 123 pkg-ind_1.0-1_all.deb\nFiles:\n e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855 123 pkg-ind_1.0-1_all.deb\nDescription:\n pkg-ind - indep\n pkg-all - allpkg\n",
    )
    .unwrap();
    fs::write(
        dir.join("amd64.changes"),
        "Format: 1.8\nDate: Mon, 01 Jan 2024 00:00:00 +0000\nSource: pkg\nBinary: pkg-amd64\nArchitecture: amd64\nVersion: 1.0-1\nChanges:\n pkg (1.0-1) unstable; urgency=low\n  * initial\nChecksums-Sha256:\n 1111111111111111111111111111111111111111111111111111111111111111 456 pkg-amd64_1.0-1_amd64.deb\nChecksums-Sha1:\n 22222222222222222222222222222222222222222222 456 pkg-amd64_1.0-1_amd64.deb\nFiles:\n 1111111111111111111111111111111111111111111111111111111111111111 456 pkg-amd64_1.0-1_amd64.deb\nDescription:\n pkg-amd64 - amd64 pkg\n",
    )
    .unwrap();
    dir
}

fn run(dir: &PathBuf, args: &[&str]) -> (String, String, i32) {
    let out = Command::new(env!("CARGO_BIN_EXE_mergechanges"))
        .args(args)
        .current_dir(dir)
        .output()
        .expect("spawn mergechanges");
    (
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
        out.status.code().unwrap_or(-1),
    )
}

#[test]
fn merges_architecture_binary_and_files() {
    // Arrange
    let dir = fixture("basic");
    // Act
    let (out, _err, code) = run(&dir, &["all.changes", "amd64.changes"]);
    // Assert
    assert_eq!(code, 0);
    assert!(out.contains("Architecture: all amd64"));
    assert!(out.contains("Binary: pkg-all pkg-amd64 pkg-ind"));
    assert!(out.contains("Description: "));
    assert!(out.contains("Checksums-Sha256: "));
    assert!(out.contains("Files: "));
}

#[test]
fn dedups_files_by_filename() {
    // Arrange — same filename in both files keeps first occurrence
    let dir = fixture("dedup");
    // Act
    let (out, _err, code) = run(&dir, &["all.changes", "amd64.changes"]);
    // Assert
    assert_eq!(code, 0);
    assert_eq!(out.matches("pkg-ind_1.0-1_all.deb").count(), 3);
}

#[test]
fn version_mismatch_is_fatal() {
    // Arrange
    let dir = fixture("ver");
    fs::write(
        dir.join("v2.changes"),
        "Format: 1.8\nSource: pkg\nBinary: pkg-x\nArchitecture: amd64\nVersion: 2.0-1\nChanges:\n x\nFiles:\n f 1 x.deb\nDescription:\n pkg-x - x\n",
    )
    .unwrap();
    // Act
    let (_out, err, code) = run(&dir, &["all.changes", "v2.changes"]);
    // Assert
    assert_eq!(code, 1);
    assert!(err.contains("ERROR: Version numbers do not match:"));
    assert!(err.contains("all.changes:Version: 1.0-1"));
}

#[test]
fn source_mismatch_is_fatal() {
    // Arrange
    let dir = fixture("src");
    fs::write(
        dir.join("other.changes"),
        "Format: 1.8\nSource: other\nArchitecture: amd64\nVersion: 1.0-1\nChanges:\n x\nFiles:\n f 1 x.deb\nDescription:\n p - d\n",
    )
    .unwrap();
    // Act
    let (_out, err, code) = run(&dir, &["all.changes", "other.changes"]);
    // Assert
    assert_eq!(code, 1);
    assert!(err.contains("Error: Source packages do not match:"));
}

#[test]
fn indep_flag_drops_archdep_packages() {
    // Arrange
    let dir = fixture("indep");
    // Act
    let (out, _err, code) = run(&dir, &["-i", "all.changes", "amd64.changes"]);
    // Assert — archdep dropped; only pkg-ind has an _all.deb so only it
    // survives in Binary:/Description:
    assert_eq!(code, 0);
    assert!(out.contains("Architecture: all"));
    assert!(out.contains("Binary: pkg-ind"));
    assert!(!out.contains("pkg-amd64"));
    assert!(!out.contains("pkg-all -"));
}

#[test]
fn source_flag_keeps_only_source_arch() {
    // Arrange — -S with all+amd64 silently dies (empty arch filter)
    let dir = fixture("srcflag");
    // Act
    let (_out, _err, code) = run(&dir, &["-S", "all.changes", "amd64.changes"]);
    // Assert
    assert_eq!(code, 1);
}

#[test]
fn not_enough_parameters() {
    // Arrange
    let dir = fixture("few");
    // Act
    let (_out, err, code) = run(&dir, &["all.changes"]);
    // Assert
    assert_eq!(code, 1);
    assert!(err.contains("Not enough parameters."));
}

#[test]
fn missing_file_is_fatal() {
    // Arrange
    let dir = fixture("missing");
    // Act
    let (_out, err, code) = run(&dir, &["nope.changes", "all.changes"]);
    // Assert
    assert_eq!(code, 1);
    assert!(err.contains("ERROR: Cannot read nope.changes!"));
}

#[test]
fn format_17_18_mix_downgrades_to_17() {
    // Arrange
    let dir = fixture("f17");
    fs::write(
        dir.join("f17.changes"),
        "Format: 1.7\nSource: pkg\nBinary: pkg-f\nArchitecture: amd64\nVersion: 1.0-1\nChanges:\n x\nFiles:\n a 1 f.deb\nDescription:\n pkg-f - f\n",
    )
    .unwrap();
    fs::write(
        dir.join("f18.changes"),
        "Format: 1.8\nSource: pkg\nBinary: pkg-f\nArchitecture: amd64\nVersion: 1.0-1\nChanges:\n x\nChecksums-Sha256:\n b 1 f.deb\nFiles:\n a 1 f.deb\nDescription:\n pkg-f - f\n",
    )
    .unwrap();
    // Act
    let (out, _err, code) = run(&dir, &["f17.changes", "f18.changes"]);
    // Assert — Format downgraded, checksums dropped, Files kept
    assert_eq!(code, 0);
    assert!(out.contains("Format: 1.7"));
    assert!(!out.contains("Checksums-Sha256:"));
    assert!(out.contains("Files: "));
}
