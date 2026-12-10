//! 릴리스 설정 검사(플랜 s25) — 설치본이 싣는 것과 릴리스 워크플로가 지키는 순서를 파일에서 읽어 본다.
//! 실제 서명·공증은 GitHub 의 release 워크플로에서만 돈다(비밀값) — 여기서는 그 전제가 설정에서 빠지지 않았는지만 본다.

use std::fs;
use std::path::{Path, PathBuf};

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..")
}

fn conf() -> serde_json::Value {
    let text =
        fs::read_to_string(repo().join("src-tauri/tauri.conf.json")).expect("tauri.conf.json");
    serde_json::from_str(&text).expect("tauri.conf.json is JSON")
}

fn release_yml() -> String {
    fs::read_to_string(repo().join(".github/workflows/release.yml")).expect("release.yml")
}

#[test]
fn the_installer_carries_git_the_vault_skeleton_and_the_license_notices() {
    let conf = conf();
    let resources = conf["bundle"]["resources"]
        .as_object()
        .expect("bundle.resources is a map");
    // 앱이 찾는 자리(lib.rs bundled_git·bundled_skeleton)와 같은 목적지여야 한다
    let targets: Vec<&str> = resources.values().filter_map(|v| v.as_str()).collect();
    assert!(targets.contains(&"resources/git/"), "{targets:?}");
    assert!(
        targets.contains(&"resources/vault-kit/projects/doki-app/vault-skeleton/"),
        "{targets:?}"
    );
    assert!(targets.contains(&"licenses/"), "{targets:?}");
    let licenses = repo().join("src-tauri/licenses");
    let gpl = fs::read_to_string(licenses.join("git-COPYING.txt")).expect("git license text");
    assert!(gpl.contains("GNU GENERAL PUBLIC LICENSE") && gpl.contains("Version 2, June 1991"));
    let notices = fs::read_to_string(licenses.join("THIRD-PARTY-NOTICES.md")).expect("notices");
    // 고지는 번들 git 과 같은 판을 가리켜야 한다 — fetch-git.mjs 의 RELEASE 를 올리면 여기도 고친다
    let fetch = fs::read_to_string(repo().join("scripts/fetch-git.mjs")).expect("fetch-git.mjs");
    let release = fetch
        .lines()
        .find_map(|l| l.strip_prefix("const RELEASE = '"))
        .and_then(|rest| rest.strip_suffix('\''))
        .expect("RELEASE in fetch-git.mjs");
    // 고지 안의 dugite-native 태그는 모두 받는 판과 같아야 한다(한 곳만 고쳐 둘이 갈리는 것도 막는다)
    let tags: Vec<&str> = notices
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '-'))
        .filter(|t| {
            t.starts_with('v')
                && t.contains('-')
                && t[1..].starts_with(|c: char| c.is_ascii_digit())
        })
        .collect();
    assert!(
        !tags.is_empty() && tags.iter().all(|t| *t == release),
        "{tags:?} vs {release}"
    );
    // 받는 아카이브 이름도 고지에 그대로 있어야 한다
    for name in fetch
        .lines()
        .filter_map(|l| l.trim().strip_prefix("name: '"))
        .filter_map(|rest| rest.strip_suffix("',"))
    {
        assert!(notices.contains(name), "notices do not name {name}");
    }
    assert!(notices.contains("git-COPYING.txt"));
    // dugite-native 번들에 같이 든 git-lfs(MIT)도 전문을 싣는다
    let lfs =
        fs::read_to_string(licenses.join("git-lfs-LICENSE.md")).expect("git-lfs license text");
    assert!(lfs.contains("MIT License") && lfs.contains("Git LFS contributors"));
    assert!(notices.contains("git-lfs-LICENSE.md"));
}

#[test]
fn update_bundles_are_signed_and_the_feed_has_a_public_key() {
    let conf = conf();
    assert_eq!(
        conf["bundle"]["createUpdaterArtifacts"],
        serde_json::json!(true)
    );
    let updater = &conf["plugins"]["updater"];
    let pubkey = updater["pubkey"].as_str().unwrap_or_default();
    // minisign 공개 키(base64) — 빈 값·자리 표시는 서명 확인을 못 한다
    assert!(
        pubkey.len() > 100 && !pubkey.contains(' '),
        "pubkey: {pubkey:?}"
    );
    let endpoints: Vec<&str> = updater["endpoints"]
        .as_array()
        .expect("endpoints")
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert!(
        endpoints
            .iter()
            .all(|e| e.starts_with("https://") && e.ends_with("/latest.json")),
        "{endpoints:?}"
    );
}

#[test]
fn release_builds_ship_the_vault_mcp_server_next_to_the_app() {
    // 개발 설정에는 넣지 않는다 — externalBin 파일이 없으면 tauri-build 가 cargo build·test 를 멈춘다
    assert!(conf()["bundle"]["externalBin"].is_null());
    let text = fs::read_to_string(repo().join("src-tauri/tauri.release.conf.json"))
        .expect("tauri.release.conf.json");
    let release: serde_json::Value = serde_json::from_str(&text).expect("json");
    let bins: Vec<&str> = release["bundle"]["externalBin"]
        .as_array()
        .expect("externalBin")
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    // 앱은 실행 파일 옆 SERVER_FILE 을 찾는다(lib.rs bundled_mcp_server) — externalBin 은 그 자리에 이 이름으로 놓는다
    let server = doki_mcp::register::SERVER_FILE.trim_end_matches(".exe");
    assert_eq!(bins, [format!("binaries/{server}")]);
    let yml = release_yml();
    for (job, next) in [
        ("\n  macos:", "\n  windows:"),
        ("\n  windows:", "\n  manifest:"),
    ] {
        let start = yml.find(job).expect("job");
        let body = &yml[start..yml.find(next).expect("next job")];
        let stage = body
            .find("node scripts/stage-mcp.mjs")
            .unwrap_or_else(|| panic!("{job:?} stages doki-mcp"));
        let build = body.find("tauri build").expect("tauri build");
        assert!(stage < build, "{job:?} stages doki-mcp before building");
        let line = body[build..].lines().next().unwrap_or("");
        assert!(
            line.contains("--config src-tauri/tauri.release.conf.json"),
            "{job:?} builds with the release config: {line}"
        );
    }
}

#[test]
fn windows_installs_without_webview2_and_per_user() {
    let windows = &conf()["bundle"]["windows"];
    assert_eq!(
        windows["webviewInstallMode"]["type"],
        serde_json::json!("embedBootstrapper")
    );
    assert_eq!(
        windows["nsis"]["installMode"],
        serde_json::json!("currentUser")
    );
}

#[test]
fn release_signs_bundled_git_before_building_and_refuses_to_ship_unsigned_updates() {
    let yml = release_yml();
    let sign_git = yml
        .find("Sign the bundled git")
        .expect("a step signs the bundled git binaries");
    let build = yml.find("tauri build").expect("release builds with tauri");
    // Tauri 는 resources 안 실행 파일을 서명하지 않는다(tauri-bundler macos/app.rs 는 본 바이너리·externalBin 만) —
    // 공증이 받으려면 빌드 전에 서명해 둬야 한다
    assert!(
        sign_git < build,
        "bundled git must be signed before tauri build"
    );
    assert!(
        yml.contains("--options runtime"),
        "hardened runtime for the git binaries"
    );
    // 업데이트 서명 키가 없으면 조용히 넘어가지 않고 멈춘다 — 두 OS 잡 모두, 빌드보다 먼저
    for (job, next) in [
        ("\n  macos:", "\n  windows:"),
        ("\n  windows:", "\n  manifest:"),
    ] {
        let start = yml.find(job).unwrap_or_else(|| panic!("job {job:?}"));
        let body = &yml[start..yml.find(next).unwrap_or_else(|| panic!("job {next:?}"))];
        // 서명 키는 필수 리뷰어가 승인하는 environment 비밀값이다
        assert!(
            body.contains("\n    environment: release\n"),
            "{job:?} must run in the release environment"
        );
        let guard = body
            .find("::error::TAURI_SIGNING_PRIVATE_KEY")
            .unwrap_or_else(|| panic!("{job:?} has no updater key guard"));
        // ::error:: 가 든 echo 줄 바로 윗줄이 키가 빌 때의 조건이어야 한다
        let line_start = body[..guard].rfind('\n').unwrap_or(0);
        let before = body[..line_start].rsplit('\n').next().unwrap_or("");
        assert!(
            before.trim() == r#"if [ -z "$TAURI_SIGNING_PRIVATE_KEY" ]; then"#,
            "{job:?} guard must fire when the key is empty: {before:?}"
        );
        let after = body[guard..]
            .split_once('\n')
            .map(|(_, rest)| rest.trim_start())
            .unwrap_or("");
        assert!(
            after.starts_with("exit 1"),
            "{job:?} guard must stop the job"
        );
        assert!(
            guard < body.find("tauri build").expect("tauri build"),
            "{job:?} guard before build"
        );
    }
    assert!(
        yml.contains("APPLE_API_KEY_PATH"),
        "Tauri notarizes with the API key path"
    );
    // 빌드 뒤 앱 서명(번들 git 포함)과 스테이플을 확인한다
    let verify = yml
        .find("codesign --verify --deep --strict")
        .expect("release verifies the built app signature");
    assert!(build < verify, "verification runs after tauri build");
    assert!(yml.contains("xcrun stapler validate"));
    assert!(yml.contains("latest.json"));
}

#[test]
fn the_mac_installer_window_has_a_background_and_icon_spots() {
    // 설치 창(DMG) — 배경 그림 위 Doki → Applications 끌기 자리.
    // 그림은 scripts/dmg-background.mjs 가 다시 그린다. 경로가 틀리면 tauri build 가 dmg 단계에서 멈춘다
    let conf = conf();
    let dmg = &conf["bundle"]["macOS"]["dmg"];
    let background = dmg["background"]
        .as_str()
        .expect("bundle.macOS.dmg.background");
    // 레티나에서 번지지 않게 1x·2x 두 장을 묶은 TIFF 를 싣는다 — 두 장의 크기가 창 크기와 그 두 배여야 한다
    assert!(
        background.ends_with(".tiff"),
        "{background} must be a 1x+2x TIFF"
    );
    let tiff = fs::read(repo().join("src-tauri").join(background)).expect("dmg background file");
    let sizes = tiff_sizes(&tiff);
    let width = dmg["windowSize"]["width"]
        .as_u64()
        .expect("windowSize.width");
    let height = dmg["windowSize"]["height"]
        .as_u64()
        .expect("windowSize.height");
    assert_eq!(sizes, vec![(width, height), (width * 2, height * 2)]);
    let app_x = dmg["appPosition"]["x"].as_u64().expect("appPosition.x");
    let apps_x = dmg["applicationFolderPosition"]["x"]
        .as_u64()
        .expect("applicationFolderPosition.x");
    assert!(
        app_x < apps_x && apps_x < u64::from(width),
        "{app_x} → {apps_x} in {width}"
    );
    assert_eq!(
        dmg["appPosition"]["y"],
        dmg["applicationFolderPosition"]["y"]
    );
}

/// TIFF 의 그림(IFD)마다 폭·높이(태그 256·257)를 차례로 읽는다
fn tiff_sizes(tiff: &[u8]) -> Vec<(u64, u64)> {
    let big = match &tiff[..4] {
        b"MM\0*" => true,
        b"II*\0" => false,
        _ => panic!("background is not a TIFF"),
    };
    let u16_at = |i: usize| {
        let b = [tiff[i], tiff[i + 1]];
        u64::from(if big {
            u16::from_be_bytes(b)
        } else {
            u16::from_le_bytes(b)
        })
    };
    let u32_at = |i: usize| {
        let b = [tiff[i], tiff[i + 1], tiff[i + 2], tiff[i + 3]];
        u64::from(if big {
            u32::from_be_bytes(b)
        } else {
            u32::from_le_bytes(b)
        })
    };
    let mut sizes = Vec::new();
    let mut ifd = u32_at(4) as usize;
    while ifd != 0 {
        let (mut w, mut h) = (0, 0);
        for n in 0..u16_at(ifd) as usize {
            let entry = ifd + 2 + n * 12;
            // 형식 3 = SHORT, 4 = LONG — 값은 항목 안 8번째 바이트에 있다
            let value = if u16_at(entry + 2) == 3 {
                u16_at(entry + 8)
            } else {
                u32_at(entry + 8)
            };
            match u16_at(entry) {
                256 => w = value,
                257 => h = value,
                _ => {}
            }
        }
        sizes.push((w, h));
        ifd = u32_at(ifd + 2 + u16_at(ifd) as usize * 12) as usize;
    }
    sizes
}
