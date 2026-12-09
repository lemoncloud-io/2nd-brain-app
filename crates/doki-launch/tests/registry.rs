//! 등록부 읽기·실행 전 검사·지문·확인 기록. ui-hangul-ignore: 테스트 주석

use std::fs;
use std::path::{Path, PathBuf};

use doki_launch::trust::TrustStore;
use doki_launch::{Problem, REGISTRY_PATH, fingerprint, load, prepare, registry::parse};

const REGISTRY: &str = r#"
schema_version: 1
viewers:
  - id: project-viewers
    title: Project viewers
    open:
      kind: project-viewers
  - id: viewer
    title: Vault viewer
    description: reads the vault
    open:
      kind: server
      url: http://127.0.0.1:8778/
      port: 8778
      ask: open the vault viewer
    run:
      cwd: tools/viewer
      command: [node, start.js, --port, "8778"]
    apps:
      - id: desk
        title: Issue desk
      - id: lens
      - id: desk
        title: duplicate app id is dropped
      - id: ../escape
        title: a path is not an app id
  - id: ask-only
    title: Ask only
    open:
      kind: server
      ask: start the shell
  - id: viewer
    title: duplicate id is dropped
    open:
      kind: server
  - id: Bad Id
    open:
      kind: server
"#;

fn vault() -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let root = dunce::canonicalize(tmp.path()).unwrap().join("vault");
    fs::create_dir_all(root.join("tools/viewer")).unwrap();
    fs::write(root.join("tools/viewer/start.js"), "listen()\n").unwrap();
    fs::write(root.join("tools/viewer/package.json"), "{}\n").unwrap();
    write_registry(&root, REGISTRY);
    (tmp, root)
}

fn write_registry(vault: &Path, text: &str) {
    let file = vault.join(REGISTRY_PATH);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
}

fn with_run(cwd: &str, command: &str, url: &str) -> String {
    format!(
        "viewers:\n  - id: t\n    title: T\n    open:\n      kind: server\n      url: {url}\n    run:\n      cwd: {cwd}\n      command: {command}\n"
    )
}

#[test]
fn only_server_entries_with_a_valid_unique_id_are_launchers() {
    let list = parse(REGISTRY).unwrap();
    let ids: Vec<&str> = list.iter().map(|l| l.id.as_str()).collect();
    assert_eq!(ids, ["viewer", "ask-only"]);
    let viewer = &list[0];
    assert_eq!(viewer.ask.as_deref(), Some("open the vault viewer"));
    let run = viewer.run.as_ref().unwrap();
    assert_eq!(run.cwd, "tools/viewer");
    assert_eq!(run.command, ["node", "start.js", "--port", "8778"]);
    assert_eq!(viewer.target_port(), Some(8778));
    assert!(list[1].run.is_none());
}

/// 도구 안 앱은 id 문법이 맞고 겹치지 않는 줄만 — 제목이 없으면 id 를 제목으로
#[test]
fn tool_apps_keep_valid_unique_ids() {
    let list = parse(REGISTRY).unwrap();
    let apps: Vec<(&str, &str)> = list[0]
        .apps
        .iter()
        .map(|a| (a.id.as_str(), a.title.as_str()))
        .collect();
    assert_eq!(apps, [("desk", "Issue desk"), ("lens", "lens")]);
    assert!(list[1].apps.is_empty());
}

/// 등록부가 장치(/dev/zero)를 가리키면 크기 0 으로 보여도 읽지 않는다 — 열기만 해도 메모리를 다 쓰지 않게
#[cfg(unix)]
#[test]
fn a_registry_that_links_to_a_device_is_refused_without_reading() {
    let (_tmp, root) = vault();
    let file = root.join(REGISTRY_PATH);
    fs::remove_file(&file).unwrap();
    std::os::unix::fs::symlink("/dev/zero", &file).unwrap();
    assert!(load(&root).is_err());
}

#[test]
fn a_vault_without_the_registry_declares_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    assert_eq!(load(tmp.path()).unwrap(), []);
}

#[test]
fn prepare_collects_the_program_files_and_target() {
    let (_tmp, root) = vault();
    let list = load(&root).unwrap();
    let p = prepare(&root, &list[0]).unwrap();
    assert_eq!(p.program, "node");
    assert_eq!(p.args, ["start.js", "--port", "8778"]);
    assert_eq!(p.cwd, root.join("tools/viewer"));
    assert_eq!(
        p.files,
        ["tools/viewer/package.json", "tools/viewer/start.js"]
    );
    assert_eq!((p.url.as_str(), p.port), ("http://127.0.0.1:8778/", 8778));
    assert_eq!(prepare(&root, &list[1]), Err(Problem::NoRun));
}

fn problem(root: &Path, registry: &str) -> Problem {
    write_registry(root, registry);
    prepare(root, &load(root).unwrap()[0]).unwrap_err()
}

#[test]
fn prepare_refuses_anything_that_leaves_the_vault() {
    let (_tmp, root) = vault();
    let outside = root.parent().unwrap().join("outside.js");
    fs::write(&outside, "evil()\n").unwrap();
    let url = "http://127.0.0.1:9000/";
    assert_eq!(
        problem(&root, &with_run("..", "[node, x.js]", url)),
        Problem::OutsideVault
    );
    assert_eq!(
        problem(&root, &with_run("/tmp", "[node, x.js]", url)),
        Problem::OutsideVault
    );
    assert_eq!(
        problem(
            &root,
            &with_run("tools/viewer", "[node, ../../../outside.js]", url)
        ),
        Problem::OutsideVault
    );
    let abs = format!("[node, {}]", outside.display());
    assert_eq!(
        problem(&root, &with_run("tools/viewer", &abs, url)),
        Problem::OutsideVault
    );
    assert_eq!(
        problem(
            &root,
            &with_run("tools/viewer", "[../../../outside.js]", url)
        ),
        Problem::OutsideVault
    );
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(root.parent().unwrap(), root.join("escape")).unwrap();
        assert_eq!(
            problem(&root, &with_run("escape", "[node, x.js]", url)),
            Problem::OutsideVault
        );
        std::os::unix::fs::symlink(&outside, root.join("tools/viewer/link.js")).unwrap();
        assert_eq!(
            problem(&root, &with_run("tools/viewer", "[node, link.js]", url)),
            Problem::OutsideVault
        );
    }
}

#[test]
fn prepare_refuses_a_missing_folder_an_empty_command_and_a_remote_url() {
    let (_tmp, root) = vault();
    let url = "http://127.0.0.1:9000/";
    assert_eq!(
        problem(&root, &with_run("nope", "[node]", url)),
        Problem::BadCwd
    );
    assert_eq!(
        problem(&root, &with_run("tools/viewer", "[]", url)),
        Problem::NoCommand
    );
    assert_eq!(
        problem(&root, &with_run("tools/viewer", "[node, 3]", url)),
        Problem::NoCommand
    );
    assert_eq!(
        problem(
            &root,
            &with_run("tools/viewer", "[node]", "https://example.com/")
        ),
        Problem::BadUrl
    );
    assert_eq!(
        problem(
            &root,
            &with_run("tools/viewer", "[node]", "http://127.0.0.1/")
        ),
        Problem::NoPort
    );
}

#[test]
fn the_fingerprint_moves_with_the_command_the_folder_and_each_file() {
    let (_tmp, root) = vault();
    let print = |root: &Path| {
        let l = load(root).unwrap().remove(0);
        fingerprint(root, l.run.as_ref().unwrap(), &prepare(root, &l).unwrap()).unwrap()
    };
    let base = print(&root);
    assert_eq!(print(&root), base, "same input, same fingerprint");
    fs::write(root.join("tools/viewer/start.js"), "listen(1)\n").unwrap();
    let edited = print(&root);
    assert_ne!(edited, base, "script content");
    fs::write(root.join("tools/viewer/package.json"), "{\"scripts\":{}}\n").unwrap();
    let manifest = print(&root);
    assert_ne!(manifest, edited, "package.json content");
    write_registry(&root, &REGISTRY.replace("\"8778\"]", "\"8779\"]"));
    assert_ne!(print(&root), manifest, "command");
}

#[test]
fn trust_holds_only_for_the_same_vault_id_and_fingerprint() {
    let (tmp, root) = vault();
    let data = tmp.path().join("data");
    let store = TrustStore::new(&data);
    assert!(!store.is_trusted(&root, "viewer", "aa"));
    store.trust(&root, "viewer", "aa").unwrap();
    assert!(store.is_trusted(&root, "viewer", "aa"));
    assert!(!store.is_trusted(&root, "viewer", "bb"));
    assert!(!store.is_trusted(&root, "other", "aa"));
    assert!(!store.is_trusted(tmp.path(), "viewer", "aa"));
    assert!(
        TrustStore::new(&data).is_trusted(&root, "viewer", "aa"),
        "kept on disk"
    );
}
#[test]
fn prepare_follows_option_values_and_directory_args_into_the_fingerprint() {
    let (_tmp, root) = vault();
    fs::create_dir_all(root.join("tools/viewer/app")).unwrap();
    fs::write(root.join("tools/viewer/app/index.js"), "main()\n").unwrap();
    fs::write(root.join("tools/viewer/hook.js"), "hook()\n").unwrap();
    write_registry(
        &root,
        &with_run(
            "tools/viewer",
            "[node, --require=./hook.js, app]",
            "http://127.0.0.1:9000/",
        ),
    );
    let l = load(&root).unwrap().remove(0);
    let p = prepare(&root, &l).unwrap();
    assert!(
        p.files.contains(&"tools/viewer/hook.js".to_string()),
        "{:?}",
        p.files
    );
    assert!(
        p.files.contains(&"tools/viewer/app/index.js".to_string()),
        "{:?}",
        p.files
    );
    let outside = root.parent().unwrap().join("outside.js");
    fs::write(&outside, "evil()\n").unwrap();
    assert_eq!(
        problem(
            &root,
            &with_run(
                "tools/viewer",
                "[node, --require=../../../outside.js, start.js]",
                "http://127.0.0.1:9000/"
            )
        ),
        Problem::OutsideVault
    );
}

#[cfg(unix)]
#[test]
fn a_package_json_that_links_out_of_the_vault_is_refused() {
    let (_tmp, root) = vault();
    let outside = root.parent().unwrap().join("package.json");
    fs::write(&outside, "{}\n").unwrap();
    fs::remove_file(root.join("tools/viewer/package.json")).unwrap();
    std::os::unix::fs::symlink(&outside, root.join("tools/viewer/package.json")).unwrap();
    assert_eq!(
        problem(
            &root,
            &with_run("tools/viewer", "[node, start.js]", "http://127.0.0.1:9000/")
        ),
        Problem::OutsideVault
    );
}

#[test]
fn only_this_machine_counts_as_a_local_url() {
    let (_tmp, root) = vault();
    for url in [
        "http://127.0.0.1@evil.com:9000/",
        "http://localhost.evil.com:9000/",
        "http://127.0.0.2:9000/",
    ] {
        assert_eq!(
            problem(&root, &with_run("tools/viewer", "[node]", url)),
            Problem::BadUrl,
            "{url}"
        );
    }
    write_registry(
        &root,
        &with_run("tools/viewer", "[node]", "http://localhost:9000/"),
    );
    assert!(prepare(&root, &load(&root).unwrap()[0]).is_ok());
}

#[test]
fn a_declared_port_that_differs_from_the_url_port_is_refused() {
    let (_tmp, root) = vault();
    let text = "viewers:\n  - id: t\n    open:\n      kind: server\n      url: http://127.0.0.1:9000/\n      port: 9001\n    run:\n      cwd: tools/viewer\n      command: [node, start.js]\n";
    assert_eq!(problem(&root, text), Problem::PortMismatch);
}

#[test]
fn a_file_over_the_cap_is_refused_before_hashing() {
    let (_tmp, root) = vault();
    let big = fs::File::create(root.join("tools/viewer/big.bin")).unwrap();
    big.set_len(doki_launch::registry::MAX_FILE_BYTES + 1)
        .unwrap();
    assert_eq!(
        problem(
            &root,
            &with_run(
                "tools/viewer",
                "[node, start.js, big.bin]",
                "http://127.0.0.1:9000/"
            )
        ),
        Problem::TooLarge
    );
}

#[test]
fn a_registry_with_yaml_aliases_is_refused() {
    let text = "a: &x [1, 2]\nviewers:\n  - id: t\n    open: { kind: server }\n    run: *x\n";
    assert!(parse(text).is_err());
}

#[test]
fn a_corrupt_trust_file_is_kept_aside_before_it_is_rewritten() {
    let (tmp, root) = vault();
    let data = tmp.path().join("data");
    fs::create_dir_all(&data).unwrap();
    fs::write(data.join(doki_launch::trust::TRUST_FILE), "{ broken").unwrap();
    TrustStore::new(&data).trust(&root, "viewer", "aa").unwrap();
    assert_eq!(
        fs::read_to_string(data.join("launch-trust.json.bak")).unwrap(),
        "{ broken"
    );
}
