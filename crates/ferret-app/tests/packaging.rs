//! Validates `packager.toml` and Windows packaging/probe scripts against the workspace.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use std::fs;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

#[test]
fn packager_toml_matches_workspace_and_assets_exist() {
    let root = repo_root();
    let packager_path = root.join("packager.toml");
    assert!(packager_path.is_file(), "packager.toml must exist at repo root");

    let text = fs::read_to_string(&packager_path).unwrap();
    let doc: toml::Value = toml::from_str(&text).unwrap();

    assert_eq!(
        doc.get("version").and_then(toml::Value::as_str),
        Some(env!("CARGO_PKG_VERSION")),
        "packager.toml version must match workspace version"
    );
    assert_eq!(doc.get("productName").and_then(toml::Value::as_str), Some("Ferret"));

    let binaries = doc
        .get("binaries")
        .and_then(toml::Value::as_array)
        .expect("packager.toml must declare [[binaries]]");
    assert!(
        binaries.iter().any(|b| {
            b.get("path").and_then(toml::Value::as_str) == Some("ferret-rs")
                && b.get("main").and_then(toml::Value::as_bool) == Some(true)
        }),
        "packager.toml must declare ferret-rs as main binary"
    );

    let icons = doc
        .get("icons")
        .and_then(toml::Value::as_array)
        .expect("packager.toml must list icons");
    assert!(!icons.is_empty());
    for icon in icons {
        let rel = icon.as_str().unwrap();
        assert!(root.join(rel).exists(), "missing icon in packager.toml: {rel}");
    }

    let resources = doc
        .get("resources")
        .and_then(toml::Value::as_array)
        .expect("packager.toml must list resources");
    for res in resources {
        let rel = res.as_str().unwrap();
        assert!(root.join(rel).exists(), "missing resource in packager.toml: {rel}");
    }
}

#[test]
fn windows_probe_and_installer_scripts_exist() {
    let root = repo_root();
    let required = [
        "docs/windows-frame.md",
        "scripts/platform/windows-installers.ps1",
        "scripts/platform/linux-installers.sh",
        "scripts/windows/ferret-frame-probe.ps1",
        "scripts/windows/ferret-frame-debug.bat",
        "scripts/windows/ferret-frame-debug-sin-repintado.bat",
        "scripts/windows/ferret-frame-debug-sin-parches.bat",
        "scripts/windows/ferret-install-check.ps1",
        "scripts/windows/ferret-install-check.bat",
        "scripts/windows/LEEME-frame-debug.txt",
        ".github/workflows/windows-frame.yml",
        ".github/workflows/windows-installers.yml",
    ];
    for rel in required {
        assert!(root.join(rel).is_file(), "missing Windows verification file: {rel}");
    }
}

#[test]
fn release_workflow_gates_publish_on_post_install_and_pauses_macos() {
    let root = repo_root();
    let workflow = fs::read_to_string(root.join(".github/workflows/release.yml")).unwrap();
    assert!(workflow.contains("verify-linux-post-install:"));
    assert!(workflow.contains("verify-windows-post-install:"));
    assert!(
        workflow.contains(
            "needs: [preflight, linux, flatpak, windows, verify-linux-post-install, verify-linux-packages, verify-windows-post-install]"
        ),
        "publish must wait for post-install checks and exclude paused macos"
    );
    assert!(
        workflow.contains("macos:\n") && workflow.contains("if: false"),
        "macos job must be paused with if: false"
    );
    assert!(
        !workflow.contains("merge-multiple: true"),
        "publish must not blindly merge post-install artifacts into release-assets"
    );
}

#[test]
fn linux_appstream_metadata_matches_appimage_convention() {
    let root = repo_root();
    let appdata_path = root.join("packaging/linux/ferret-rs.appdata.xml");
    assert!(appdata_path.is_file(), "ferret-rs.appdata.xml must exist");
    let appdata = fs::read_to_string(&appdata_path).unwrap();
    assert!(
        appdata.contains("<launchable type=\"desktop-id\">ferret-rs.desktop</launchable>"),
        "appdata.xml must reference ferret-rs.desktop"
    );

    // appstreamcli (run by appimagetool) fails on a metainfo file not named after its
    // component id, so every package installs it under that name.
    assert!(appdata.contains("<id>io.github.jigonzalez930209.ferret</id>"));
    let pkg_sh = fs::read_to_string(root.join("scripts/package.sh")).unwrap();
    assert!(pkg_sh.contains("share/metainfo/io.github.jigonzalez930209.ferret.appdata.xml"));
    assert!(
        !pkg_sh.contains("metainfo/ferret-rs.appdata.xml"),
        "the AppImage must not rename it after the desktop file"
    );
}
