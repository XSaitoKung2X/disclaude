#![cfg(unix)]

use std::path::Path;
use std::process::Command;

fn sh(dir: &Path, script: &str) {
    let status = Command::new("sh")
        .arg("-c")
        .arg(script)
        .current_dir(dir)
        .status()
        .unwrap();
    assert!(status.success(), "{script}");
}

fn target() -> String {
    let arch = match std::env::consts::ARCH {
        "x86_64" => "x86_64",
        "aarch64" => "aarch64",
        other => panic!("unsupported {other}"),
    };
    let os = if cfg!(target_os = "macos") {
        "apple-darwin"
    } else {
        "unknown-linux-musl"
    };
    format!("disclaude-{arch}-{os}.tar.gz")
}

fn install(release: &Path, dir: &Path) -> std::process::Output {
    Command::new("sh")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("packaging/install.sh"))
        .env("DISCLAUDE_RELEASE_URL", format!("file://{}", release.display()))
        .env("DISCLAUDE_VERSION", "v0.0.0")
        .env("DISCLAUDE_INSTALL_DIR", dir)
        .output()
        .unwrap()
}

#[test]
fn install_script_verifies_the_checksum_before_installing() {
    let root = tempfile::tempdir().unwrap();
    let release = root.path().join("release");
    let assets = release.join("download/v0.0.0");
    std::fs::create_dir_all(&assets).unwrap();
    let payload = root.path().join("payload");
    std::fs::create_dir_all(&payload).unwrap();
    std::fs::write(payload.join("disclaude"), "#!/bin/sh\necho fake\n").unwrap();
    let asset = target();
    sh(
        &payload,
        &format!("tar -czf '{}' disclaude", assets.join(&asset).display()),
    );

    std::fs::write(
        assets.join("SHA256SUMS"),
        format!("{}  {asset}\n", "0".repeat(64)),
    )
    .unwrap();
    let bad = root.path().join("bad");
    let output = install(&release, &bad);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("checksum mismatch"));
    assert!(!bad.exists());

    sh(
        &assets,
        &format!("(sha256sum '{asset}' 2>/dev/null || shasum -a 256 '{asset}') > SHA256SUMS"),
    );
    let good = root.path().join("good");
    let output = install(&release, &good);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let installed = good.join("disclaude");
    assert_eq!(
        std::fs::read_to_string(&installed).unwrap(),
        "#!/bin/sh\necho fake\n"
    );
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        std::fs::metadata(&installed).unwrap().permissions().mode() & 0o777,
        0o755
    );
}
