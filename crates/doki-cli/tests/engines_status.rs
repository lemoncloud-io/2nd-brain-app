//! pi·opencode 의 찾기·준비 상태 — 가짜 CLI(`test/fixtures/fake-pi`·`fake-opencode`, sh 스크립트)로. unix 에서만 돈다.
//! 준비 = 쓸 수 있는 모델이 하나라도 있다(로그인한 provider 나 API 키가 있다). ui-hangul-ignore: 테스트 주석
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::time::Duration;

use doki_cli::models::{ModelCache, engine_models, models_auth_status};
use doki_cli::resolve::{Env, resolve_cli};
use doki_cli::{CliInfo, EngineKind};

fn fake(engine: &str, scenario: &str, bin: &str) -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../test/fixtures")
        .join(engine)
        .join(scenario)
        .join(bin)
        .to_string_lossy()
        .into_owned()
}

fn cache() -> ModelCache {
    ModelCache::new(Duration::from_secs(600))
}

/// GUI 앱처럼 짧은 PATH — 사용자 셸의 nvm·npm 경로가 없다. ollama 는 닫힌 포트로 — 이 PC 에서 켜 둔 ollama 가
/// 로컬 모델로 잡혀 "모델 없음" 시험이 준비됨으로 바뀌지 않게(로컬 모델 시험은 local_models.rs)
fn env() -> Env {
    [
        ("PATH".to_string(), "/usr/bin:/bin".to_string()),
        (
            doki_cli::local::OLLAMA_URL_ENV.to_string(),
            "http://127.0.0.1:9".to_string(),
        ),
    ]
    .into_iter()
    .collect()
}

#[tokio::test]
async fn pi_lists_provider_models_and_counts_as_ready() {
    let cli = fake("fake-pi", "ready", "pi");
    assert_eq!(
        resolve_cli(EngineKind::Pi, Some(&cli), &env()).await,
        CliInfo::Found {
            path: cli.clone(),
            version: "1.6.1".into()
        }
    );
    assert_eq!(
        engine_models(EngineKind::Pi, &cli, &env()).await.unwrap(),
        ["cursor/claude-4.5-sonnet", "zai/glm-5.3"]
    );
    assert!(
        models_auth_status(&cache(), EngineKind::Pi, &cli, &env())
            .await
            .unwrap()
            .logged_in
    );
}

#[tokio::test]
async fn pi_without_models_is_not_ready() {
    let cli = fake("fake-pi", "empty", "pi");
    // 표 머리 없는 안내 문장을 모델로 읽지 않는다
    assert!(
        engine_models(EngineKind::Pi, &cli, &env())
            .await
            .unwrap()
            .is_empty()
    );
    let auth = models_auth_status(&cache(), EngineKind::Pi, &cli, &env())
        .await
        .unwrap();
    assert!(!auth.logged_in && !auth.unknown);
}

#[tokio::test]
async fn a_pi_that_cannot_list_models_is_unknown_not_logged_out() {
    let cli = fake("fake-pi", "old", "pi");
    assert!(
        models_auth_status(&cache(), EngineKind::Pi, &cli, &env())
            .await
            .is_err()
    );
}

#[tokio::test]
async fn a_node_cli_runs_with_the_runtime_beside_it() {
    // npm 으로 깔린 pi 는 `#!/usr/bin/env node` 다 — GUI 앱 PATH 에는 nvm 폴더가 없어 같은 폴더를 앞에 붙여야 뜬다
    let cli = fake("fake-pi", "node-beside", "pi");
    assert_eq!(
        resolve_cli(EngineKind::Pi, Some(&cli), &env()).await,
        CliInfo::Found {
            path: cli,
            version: "1.6.1".into()
        }
    );
}

#[tokio::test]
async fn opencode_lists_models_past_plugin_noise() {
    let cli = fake("fake-opencode", "ready", "opencode");
    assert_eq!(
        resolve_cli(EngineKind::Opencode, Some(&cli), &env()).await,
        CliInfo::Found {
            path: cli.clone(),
            version: "1.19.0".into()
        }
    );
    assert_eq!(
        engine_models(EngineKind::Opencode, &cli, &env())
            .await
            .unwrap(),
        ["opencode/big-pickle", "opencode-go/glm-5.3"]
    );
    assert!(
        models_auth_status(&cache(), EngineKind::Opencode, &cli, &env())
            .await
            .unwrap()
            .logged_in
    );
}

#[tokio::test]
async fn opencode_without_models_is_not_ready() {
    let cli = fake("fake-opencode", "empty", "opencode");
    assert!(
        !models_auth_status(&cache(), EngineKind::Opencode, &cli, &env())
            .await
            .unwrap()
            .logged_in
    );
}
#[tokio::test]
async fn a_listed_model_set_is_kept_but_an_empty_one_is_asked_again() {
    // 상태는 채팅·위키화마다 묻는다 — 목록을 매번 다시 읽지 않는다. 빈 목록은 들고 있지 않는다(로그인 뒤 바로 보이게)
    let dir = tempfile::tempdir().unwrap();
    let count = dir.path().join("count");
    let models = dir.path().join("models");
    fs::write(&models, "opencode/big-pickle\n").unwrap();
    let cli = dir.path().join("opencode");
    fs::write(
        &cli,
        format!(
            "#!/bin/sh\ncase \"$1\" in\n  models) echo x >> '{}'; cat '{}'; exit 0 ;;\nesac\nexit 2\n",
            count.display(),
            models.display()
        ),
    )
    .unwrap();
    fs::set_permissions(&cli, fs::Permissions::from_mode(0o755)).unwrap();
    let cli = cli.to_string_lossy().into_owned();
    let cache = cache();
    let runs = || {
        fs::read_to_string(&count)
            .unwrap_or_default()
            .lines()
            .count()
    };
    for _ in 0..3 {
        assert!(
            models_auth_status(&cache, EngineKind::Opencode, &cli, &env())
                .await
                .unwrap()
                .logged_in
        );
    }
    assert_eq!(runs(), 1);

    let empty = ModelCache::new(Duration::from_secs(600));
    fs::write(&models, "").unwrap();
    for _ in 0..2 {
        assert!(
            !models_auth_status(&empty, EngineKind::Opencode, &cli, &env())
                .await
                .unwrap()
                .logged_in
        );
    }
    assert_eq!(runs(), 3);
}

#[tokio::test]
async fn nvm_node_folders_are_searched_newest_version_first() {
    // Dock 에서 뜬 앱의 PATH 에는 nvm 폴더가 없다 — ~/.nvm/versions/node/<판>/bin 을 숫자 판 순서로 본다
    let home = tempfile::tempdir().unwrap();
    let ready = fake("fake-pi", "ready", "pi");
    for (version, answer) in [("v9.0.0", "9.0.0"), ("v24.1.0", "24.1.0")] {
        let bin = home
            .path()
            .join(".nvm/versions/node")
            .join(version)
            .join("bin");
        fs::create_dir_all(&bin).unwrap();
        let script = fs::read_to_string(&ready)
            .unwrap()
            .replace("echo \"1.6.1\"", &format!("echo \"{answer}\""));
        fs::write(bin.join("pi"), script).unwrap();
        fs::set_permissions(bin.join("pi"), fs::Permissions::from_mode(0o755)).unwrap();
    }
    let env: doki_cli::resolve::Env = [
        ("PATH".to_string(), "/nonexistent".to_string()),
        (
            "HOME".to_string(),
            home.path().to_string_lossy().into_owned(),
        ),
    ]
    .into_iter()
    .collect();
    match resolve_cli(EngineKind::Pi, None, &env).await {
        CliInfo::Found { version, .. } => assert_eq!(version, "24.1.0"),
        other => panic!("{other:?}"),
    }
}
