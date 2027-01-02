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
fn release_workflow_gates_publish_on_post_install_checks() {
    let root = repo_root();
    let workflow = fs::read_to_string(root.join(".github/workflows/release.yml")).unwrap();
    assert!(workflow.contains("verify-linux-post-install:"));
    assert!(workflow.contains("verify-windows-post-install:"));
    assert!(
        workflow.contains(
            "needs: [preflight, linux, flatpak, windows, macos, verify-linux-post-install, verify-linux-packages, verify-windows-post-install]"
        ),
        "publish must wait for the packages and their post-install checks"
    );
    assert!(
        !workflow.contains("pull_request:")
            && workflow.contains("if: ${{ github.event_name != 'workflow_dispatch' || inputs.tag }}"),
        "the rehearsal is started by hand and publishes nothing"
    );
    assert!(
        workflow.contains("scripts/platform/macos-packages.sh") && !workflow.contains("if: false"),
        "the packages of macOS are installed and started before they are published"
    );
    // One package per architecture is merged, always by what it is: never all there is,
    // which would publish what the checks left behind.
    let publish = &workflow[workflow.find("\n  publish:").unwrap()..];
    let merged = publish.matches("merge-multiple: true").count();
    assert_eq!(merged, 4);
    for kind in ["linux", "flatpak", "windows", "macos"] {
        let download = format!("pattern: {kind}-*\n          merge-multiple: true");
        assert!(publish.contains(&download), "publish takes the {kind} packages");
    }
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

/// The guide and the changelog are inside the program: a package that leaves them out
/// does not build.
#[test]
fn the_flatpak_has_every_file_the_program_embeds() {
    let root = repo_root();
    let manifest = fs::read_to_string(root.join("packaging/flatpak/io.github.jigonzalez930209.ferret.json")).unwrap();
    let manifest: serde_json::Value = serde_json::from_str(&manifest).unwrap();
    let skipped: Vec<&str> = manifest["modules"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|m| m["sources"].as_array().unwrap())
        .filter_map(|s| s["skip"].as_array())
        .flatten()
        .filter_map(|s| s.as_str())
        .collect();
    assert!(!skipped.is_empty());
    for file in fs::read_dir(root.join("crates/ferret-app/src")).unwrap().flatten() {
        let Ok(code) = fs::read_to_string(file.path()) else {
            continue;
        };
        for part in code.split("include_").skip(1) {
            let Some(embedded) = part.split('"').nth(1).and_then(|p| p.strip_prefix("../../../")) else {
                continue;
            };
            let left_out = skipped.iter().find(|s| std::path::Path::new(embedded).starts_with(s));
            assert!(left_out.is_none(), "{embedded} is skipped by {left_out:?}");
        }
    }
}
