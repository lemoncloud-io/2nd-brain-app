//! 앱 창 권한은 좁게 — fs·shell 플러그인 전체 허용이나 원격 주소 허용이 끼면 실패한다(플랜 s04 Review Focus).
//! ui-hangul-ignore: 테스트 주석

use std::path::PathBuf;

/// 앱 창에 허용한 권한 전부 — 도메인 슬라이스가 권한을 더할 때 여기에 이유와 함께 적는다
const ALLOWED: &[&str] = &[
    "core:default",
    // macOS 는 제목 줄을 Overlay 로 숨겨 창 맨 위 줄(`data-tauri-drag-region`)을 잡아 창을 끈다 — 끌기 하나만
    "core:window:allow-start-dragging",
];

fn capabilities() -> Vec<(String, serde_json::Value)> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("capabilities");
    let mut out = Vec::new();
    for entry in std::fs::read_dir(&dir).expect("capabilities dir") {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "json") {
            let text = std::fs::read_to_string(&path).unwrap();
            let value: serde_json::Value = serde_json::from_str(&text)
                .unwrap_or_else(|err| panic!("{}: {err}", path.display()));
            out.push((path.display().to_string(), value));
        }
    }
    assert!(!out.is_empty(), "no capability files in {}", dir.display());
    out
}

fn permission_ids(cap: &serde_json::Value) -> Vec<String> {
    cap["permissions"]
        .as_array()
        .expect("permissions array")
        .iter()
        .map(|p| match p {
            serde_json::Value::String(id) => id.clone(),
            other => other["identifier"].as_str().unwrap_or_default().to_string(),
        })
        .collect()
}

#[test]
fn no_capability_opens_fs_or_shell_wholesale() {
    for (path, cap) in capabilities() {
        for id in permission_ids(&cap) {
            let plugin = id.split(':').next().unwrap_or_default();
            assert!(
                !matches!(plugin, "fs" | "shell"),
                "{path}: {id} — expose a typed command instead of the {plugin} plugin"
            );
            assert!(
                !id.ends_with(":allow-all") && id != "core:allow-all",
                "{path}: {id} grants every command"
            );
        }
    }
}

#[test]
fn capabilities_grant_only_the_listed_permissions_to_the_app_webview() {
    for (path, cap) in capabilities() {
        // 창 라벨(`windows`)로 묶으면 같은 창의 자식 webview(웹 탭, s29)에도 걸린다 — 앱 webview 라벨로만 묶는다
        assert!(
            cap.get("windows").is_none(),
            "{path}: bind by webview label, not by window (web tabs are child webviews of that window)"
        );
        assert_eq!(
            cap["webviews"],
            serde_json::json!(["main"]),
            "{path}: capabilities bind to the app webview only"
        );
        for id in permission_ids(&cap) {
            assert!(
                ALLOWED.contains(&id.as_str()),
                "{path}: {id} is not in ALLOWED — add it there on purpose"
            );
        }
    }
}

#[test]
fn no_capability_reaches_remote_pages() {
    for (path, cap) in capabilities() {
        assert!(
            cap.get("remote").is_none(),
            "{path}: remote pages must not reach app IPC (web tabs are child webviews, spike D)"
        );
    }
}
