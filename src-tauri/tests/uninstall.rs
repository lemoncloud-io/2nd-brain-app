//! 언인스톨러 검사 — 삭제 경로 정본(build/uninstall-targets.json)과 두 언인스톨러(mac 스크립트·Windows NSIS 훅)가
//! 같은 목록을 보는지, 설치본이 언인스톨러를 싣는지, mac 스크립트가 앱과 앱이 깐 CLI 만 지우는지.

use std::fs;
use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn read(rel: &str) -> String {
    fs::read_to_string(repo().join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

fn json(rel: &str) -> serde_json::Value {
    serde_json::from_str(&read(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
}

/// 번들 id 와 제품 이름(tauri.conf.json)
fn ident() -> (String, String) {
    let conf = json("src-tauri/tauri.conf.json");
    let get = |key: &str| {
        conf[key]
            .as_str()
            .unwrap_or_else(|| panic!("{key}"))
            .to_string()
    };
    (get("identifier"), get("productName"))
}

/// 정본의 한 OS 목록을 (키, 경로들) 로
fn lists(os: &str) -> Vec<(String, Vec<String>)> {
    json("build/uninstall-targets.json")[os]
        .as_object()
        .unwrap_or_else(|| panic!("{os} is a map"))
        .iter()
        .map(|(key, paths)| {
            let paths = paths
                .as_array()
                .unwrap_or_else(|| panic!("{os}.{key} is a list"))
                .iter()
                .map(|p| p.as_str().expect("path").to_string())
                .collect();
            (key.clone(), paths)
        })
        .collect()
}

#[test]
fn the_installers_carry_their_uninstallers() {
    let conf = json("src-tauri/tauri.conf.json");
    let hooks = conf["bundle"]["windows"]["nsis"]["installerHooks"]
        .as_str()
        .expect("bundle.windows.nsis.installerHooks");
    // tauri-cli 는 src-tauri 에서 돈다 — 경로는 거기서부터다
    assert!(
        repo().join("src-tauri").join(hooks).is_file(),
        "installer hooks {hooks} must exist"
    );
    let mac = json("src-tauri/tauri.macos.conf.json");
    assert_eq!(
        mac["bundle"]["resources"]["../build/uninstall-mac.command"],
        serde_json::json!("Uninstall Doki.command")
    );
}

#[test]
fn the_mac_uninstaller_deletes_exactly_the_listed_paths_in_order() {
    let (id, product) = ident();
    let (id, product) = (id.as_str(), product.as_str());
    let script = read("build/uninstall-mac.command");
    assert!(
        script.contains(&format!("APP_ID='{id}'")),
        "APP_ID is the bundle id"
    );
    assert!(
        script.contains(&format!("APP_NAME='{product}'")),
        "APP_NAME is the product name"
    );
    // 스크립트의 변수를 정본의 꼴로 편다
    let expand = |p: &str| -> String {
        p.replace("$USER_DATA", &format!("~/Library/Application Support/{id}"))
            .replace("$APP_ID", id)
            .replace("$HOME", "~")
            .replace("$APP", &format!("/Applications/{product}.app"))
    };
    for (key, paths) in lists("mac") {
        let array = key.replace('.', "_");
        let open = format!("\n{array}=(\n");
        let start = script
            .find(&open)
            .unwrap_or_else(|| panic!("the script has no {array} array"));
        let body = &script[start + open.len()..];
        let body = &body[..body.find("\n)").expect("array end")];
        let listed: Vec<String> = body
            .lines()
            .map(|l| expand(l.trim().trim_matches('"')))
            .collect();
        assert_eq!(listed, paths, "mac.{key}");
        if key != "always" {
            assert!(
                script.contains(&format!("has_marker {key}; then")),
                "the script deletes mac.{key} only behind its marker"
            );
        }
    }
}

#[test]
fn the_windows_hooks_delete_the_listed_cli_paths_in_order_and_the_template_owns_the_rest() {
    let (id, product) = ident();
    let (id, product) = (id.as_str(), product.as_str());
    let hooks = read("build/installer.nsh");
    for (key, paths) in lists("win") {
        if key == "always" {
            // 설치 폴더(installMode currentUser 의 기본 자리)와 앱 데이터 둘은 Tauri 템플릿이 지운다 — 훅은 건드리지 않는다
            assert_eq!(
                paths,
                vec![
                    format!("%LOCALAPPDATA%\\{product}"),
                    format!("%APPDATA%\\{id}"),
                    format!("%LOCALAPPDATA%\\{id}"),
                ],
                "win.always"
            );
            continue;
        }
        assert!(
            hooks.contains(&format!("dokiReadMarker \"{key}\"")),
            "the hooks read the {key} marker"
        );
        let mut from = 0;
        for path in paths {
            let nsis = path
                .replace("%USERPROFILE%", "$PROFILE")
                .replace("%LOCALAPPDATA%", "$LOCALAPPDATA");
            let at = hooks[from..]
                .find(&format!("\"{nsis}\""))
                .unwrap_or_else(|| panic!("win.{key}: {nsis} missing or out of order"));
            from += at;
        }
    }
    // 마커 자리는 Tauri 의 app_data_dir(%APPDATA%\<번들 id>) 아래다
    assert!(hooks.contains(r"$APPDATA\${BUNDLEID}\installed-cli"));
}

/// mac 스크립트를 가짜 HOME·가짜 Applications 위에서 끝까지 돌린다 — 앱과 마커가 있는 CLI 만 지우고 나머지는 남긴다
#[cfg(target_os = "macos")]
#[test]
fn the_mac_uninstaller_removes_the_app_and_only_the_cli_it_installed() {
    use std::process::Command;

    let tmp = tempfile::tempdir().expect("tempdir");
    let home = tmp.path().join("home");
    let apps = tmp.path().join("Applications");
    let scratch = tmp.path().join("tmp");
    fs::create_dir_all(&scratch).expect("tmp");
    let app = apps.join("Doki.app/Contents");
    fs::create_dir_all(&app).expect("app");
    fs::write(
        app.join("Info.plist"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict><key>CFBundleIdentifier</key><string>io.lemoncloud.doki</string></dict></plist>"#,
    )
    .expect("plist");
    let make = |rel: &str| {
        let path = home.join(rel);
        fs::create_dir_all(path.parent().expect("parent")).expect("parent");
        fs::write(&path, "x").expect("file");
    };
    let data = "Library/Application Support/io.lemoncloud.doki";
    make(&format!("{data}/settings.json"));
    make(&format!("{data}/installed-cli/claude"));
    make("Library/Caches/io.lemoncloud.doki/c");
    make("Library/WebKit/io.lemoncloud.doki/w");
    make(".local/bin/claude");
    make(".local/share/claude/v");
    // 마커가 없는 codex 는 사람이 깐 것이다
    make(".local/bin/codex");
    make(".codex/packages/standalone/codex");

    let run = |arg: &str| {
        Command::new("bash")
            .arg(repo().join("build/uninstall-mac.command"))
            .arg(arg)
            .env("HOME", &home)
            .env("DOKI_APPLICATIONS_DIR", &apps)
            .env("TMPDIR", &scratch)
            .output()
            .expect("bash")
    };
    let out = run("--yes");
    assert!(
        out.status.success(),
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(!apps.join("Doki.app").exists(), "the app is gone");
    for gone in [
        data,
        "Library/Caches/io.lemoncloud.doki",
        "Library/WebKit/io.lemoncloud.doki",
        ".local/bin/claude",
        ".local/share/claude",
    ] {
        assert!(!home.join(gone).exists(), "{gone} should be gone");
    }
    for kept in [".local/bin/codex", ".codex/packages/standalone/codex"] {
        assert!(home.join(kept).exists(), "{kept} is not the app's");
    }
    // 재배치 사본은 끝나면 스스로 지운다
    assert_eq!(fs::read_dir(&scratch).expect("tmp").count(), 0);
    // --check 는 목록 전체를 본다 — 남은 codex 둘과 ~/.codex 가 잔여물로 보인다
    let check = run("--check");
    assert_eq!(
        check.status.code(),
        Some(3),
        "{}",
        String::from_utf8_lossy(&check.stdout)
    );
}
