//! 미니앱 형식·서빙(AC-27) — 예제 앱(test/fixtures/mini-app-hello)을 뼈대 보관함에 두고 목록·서빙을 본다.
//! dist 밖(.. · 인코딩한 .. · 심링크 · 다른 앱 · 문서)은 거절, manifest 가 틀린 앱은 그 앱만 고장으로 남는다.
//! ui-hangul-ignore: 테스트 — 기대하는 글

use std::fs;
use std::path::{Path, PathBuf};

#[cfg(unix)]
use doki_miniapp::find;
use doki_miniapp::{APPS_DIR, CSP, ManifestProblem, MiniAppEntry, content_type_of, list, serve};
use serde_json::json;

fn fixture() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../test/fixtures/mini-app-hello")
}

fn copy_dir(from: &Path, to: &Path) {
    fs::create_dir_all(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_dir(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), &target).unwrap();
        }
    }
}

/// 문서 하나와 예제 앱(hello)을 둔 보관함
fn vault() -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let vault = fs::canonicalize(tmp.path()).unwrap().join("vault");
    fs::create_dir_all(vault.join("wiki")).unwrap();
    fs::write(
        vault.join("wiki/secret.md"),
        "# secret plan\nSECRET-DOC-BODY\n",
    )
    .unwrap();
    copy_dir(&fixture(), &vault.join(APPS_DIR).join("hello"));
    (tmp, vault)
}

fn app(vault: &Path, id: &str, manifest: serde_json::Value) -> PathBuf {
    let dir = vault.join(APPS_DIR).join(id);
    fs::create_dir_all(dir.join("dist")).unwrap();
    fs::write(dir.join("dist/index.html"), format!("<p>{id}-PAGE</p>")).unwrap();
    fs::write(dir.join("manifest.json"), manifest.to_string()).unwrap();
    dir
}

fn text(body: &[u8]) -> String {
    String::from_utf8_lossy(body).into_owned()
}

#[test]
fn the_example_app_is_listed_and_served_from_its_dist() {
    let (_tmp, vault) = vault();
    assert_eq!(
        list(&vault),
        vec![MiniAppEntry::Ready {
            id: "hello".into(),
            title: "Hello mini app".into(),
            entry: "index.html".into(),
        }]
    );
    for path in ["/", "/index.html"] {
        let page = serve(&vault, "hello", path);
        assert_eq!(page.status, 200, "{path}");
        assert!(text(&page.body).contains("<h1>Hello mini app</h1>"));
        assert_eq!(
            page.header("Content-Type"),
            Some("text/html; charset=utf-8")
        );
        assert_eq!(page.header("Content-Security-Policy"), Some(CSP));
        assert_eq!(page.header("X-Content-Type-Options"), Some("nosniff"));
    }
    let js = serve(&vault, "hello", "/assets/app.js");
    assert_eq!(js.status, 200);
    assert_eq!(
        js.header("Content-Type"),
        Some("text/javascript; charset=utf-8")
    );
    assert!(text(&js.body).contains("isolated from the app"));
    let css = serve(&vault, "hello", "/assets/style%2Ecss");
    assert_eq!(css.status, 200, "percent-encoded names decode");
    assert_eq!(content_type_of("a/b.WASM"), "application/wasm");
    assert_eq!(serve(&vault, "hello", "/assets/none.js").status, 404);
    assert_eq!(
        serve(&vault, "hello", "/assets").status,
        404,
        "a folder is not a file"
    );
    // 미니앱 폴더가 없는 보관함은 빈 목록
    let empty = tempfile::tempdir().unwrap();
    assert!(list(empty.path()).is_empty());
}

#[test]
fn paths_outside_the_dist_are_refused() {
    let (tmp, vault) = vault();
    let other = app(
        &vault,
        "other",
        json!({"manifestVersion": 1, "id": "other", "title": "Other"}),
    );
    fs::write(other.join("dist/private.json"), "OTHER-APP-DATA").unwrap();
    fs::write(tmp.path().join("outside.txt"), "OUTSIDE-VAULT").unwrap();
    for path in [
        "/../manifest.json",
        "/%2e%2e/manifest.json",
        "/..%2fmanifest.json",
        "/assets/../../manifest.json",
        "/../../other/dist/private.json",
        "/%2E%2E/%2E%2E/other/dist/private.json",
        "/../../../wiki/secret.md",
        "/../../../../outside.txt",
        "//etc/passwd",
        "/assets/..%5c..%5cmanifest.json",
        "/C:/Windows/win.ini",
        "/./index.html",
        "/assets//app.js",
        "/%00",
        "/%ff",
    ] {
        let got = serve(&vault, "hello", path);
        assert_eq!(got.status, 403, "{path} -> {}", text(&got.body));
        for secret in [
            "OTHER-APP-DATA",
            "SECRET-DOC-BODY",
            "OUTSIDE-VAULT",
            "manifestVersion",
        ] {
            assert!(!text(&got.body).contains(secret), "{path} leaked {secret}");
        }
    }
    // 그 앱 자신의 주소로는 그 앱 파일만
    assert_eq!(
        text(&serve(&vault, "other", "/private.json").body),
        "OTHER-APP-DATA"
    );
}

#[cfg(unix)]
#[test]
fn symlinks_out_of_the_dist_or_the_vault_are_refused() {
    use std::os::unix::fs::symlink;
    let (tmp, vault) = vault();
    let dist = vault.join(APPS_DIR).join("hello/dist");
    symlink(vault.join("wiki/secret.md"), dist.join("doc.md")).unwrap();
    symlink(vault.join("wiki"), dist.join("wiki")).unwrap();
    for path in ["/doc.md", "/wiki/secret.md"] {
        let got = serve(&vault, "hello", path);
        assert_eq!(got.status, 403, "{path}");
        assert!(!text(&got.body).contains("SECRET-DOC-BODY"));
    }
    // 앱 폴더째·dist 째 밖을 가리키면 그 앱은 고장(보관함 밖)
    let outside = tmp.path().join("evil");
    fs::create_dir_all(outside.join("dist")).unwrap();
    fs::write(outside.join("dist/index.html"), "EVIL").unwrap();
    fs::write(
        outside.join("manifest.json"),
        json!({"manifestVersion": 1, "id": "evil", "title": "Evil"}).to_string(),
    )
    .unwrap();
    symlink(&outside, vault.join(APPS_DIR).join("evil")).unwrap();
    let linked = app(
        &vault,
        "linked",
        json!({"manifestVersion": 1, "id": "linked", "title": "L"}),
    );
    fs::remove_dir_all(linked.join("dist")).unwrap();
    symlink(outside.join("dist"), linked.join("dist")).unwrap();
    for id in ["evil", "linked"] {
        assert_eq!(
            find(&vault, id).unwrap_err(),
            ManifestProblem::NotInside,
            "{id}"
        );
        let got = serve(&vault, id, "/index.html");
        assert_eq!(got.status, 404, "{id}");
        assert!(!text(&got.body).contains("EVIL"));
    }
}

#[test]
fn a_broken_manifest_breaks_only_its_own_app() {
    let (_tmp, vault) = vault();
    let v1 = |id: &str| json!({"manifestVersion": 1, "id": id, "title": "T"});
    app(
        &vault,
        "a-version",
        json!({"manifestVersion": 2, "id": "a-version", "title": "T"}),
    );
    app(&vault, "b-mismatch", v1("someone-else"));
    let mut entry = v1("c-entry");
    entry["entry"] = json!("../manifest.json");
    app(&vault, "c-entry", entry);
    let mut gone = v1("d-gone");
    gone["entry"] = json!("missing.html");
    app(&vault, "d-gone", gone);
    let mut perm = v1("e-perm");
    perm["permissions"] = json!(["vault:write"]);
    app(&vault, "e-perm", perm);
    let mut title = v1("f-title");
    title["title"] = json!("   ");
    app(&vault, "f-title", title);
    let bad_json = app(&vault, "g-json", json!({}));
    fs::write(bad_json.join("manifest.json"), "{ not json").unwrap();
    let big = app(&vault, "h-big", json!({}));
    fs::write(big.join("manifest.json"), " ".repeat(70 * 1024)).unwrap();
    fs::create_dir_all(vault.join(APPS_DIR).join("i-empty")).unwrap();
    app(&vault, "Upper Case", v1("Upper Case"));
    let no_dist = app(&vault, "j-nodist", v1("j-nodist"));
    fs::remove_dir_all(no_dist.join("dist")).unwrap();

    let got = list(&vault);
    let problem = |folder: &str| {
        got.iter()
            .find_map(|e| match e {
                MiniAppEntry::Broken { folder: f, problem } if f == folder => Some(problem.clone()),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{folder} not broken in {got:?}"))
    };
    assert_eq!(problem("a-version"), ManifestProblem::Version);
    assert_eq!(
        problem("b-mismatch"),
        ManifestProblem::IdMismatch {
            id: "someone-else".into()
        }
    );
    assert_eq!(problem("c-entry"), ManifestProblem::BadEntry);
    assert_eq!(problem("d-gone"), ManifestProblem::EntryMissing);
    assert_eq!(
        problem("e-perm"),
        ManifestProblem::UnsupportedPermission {
            name: "vault:write".into()
        }
    );
    assert_eq!(problem("f-title"), ManifestProblem::BadTitle);
    assert!(matches!(problem("g-json"), ManifestProblem::NotJson { .. }));
    assert_eq!(problem("h-big"), ManifestProblem::TooLarge);
    assert_eq!(problem("i-empty"), ManifestProblem::Missing);
    assert_eq!(problem("Upper Case"), ManifestProblem::BadId);
    assert_eq!(problem("j-nodist"), ManifestProblem::NoDist);
    // 고장 난 앱이 여럿이어도 예제 앱은 그대로 열린다
    assert!(got.contains(&MiniAppEntry::Ready {
        id: "hello".into(),
        title: "Hello mini app".into(),
        entry: "index.html".into(),
    }));
    assert_eq!(serve(&vault, "hello", "/").status, 200);
    assert_eq!(
        serve(&vault, "c-entry", "/index.html").status,
        404,
        "a broken app serves nothing"
    );
    // 이상한 id 는 폴더를 찾기 전에 거절
    for id in [
        "",
        "../hello",
        "hello/..",
        "-x",
        "x-",
        "a.b",
        &"a".repeat(41),
    ] {
        assert_eq!(serve(&vault, id, "/").status, 404, "{id}");
    }
}
