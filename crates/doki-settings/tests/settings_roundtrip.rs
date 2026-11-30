//! 설정을 저장하고 다시 읽으면 같은 값 — 앱을 다시 켠 것과 같다(AC-9). ui-hangul-ignore: 테스트 주석

use doki_settings::{Language, SettingsStore, Theme, UiPrefs};

#[test]
fn saved_settings_come_back_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let store = SettingsStore::new(dir.path().join("app-data"));
    store
        .update(|s| {
            s.set_theme(Theme::Dark);
            s.set_language(Language::En);
            s.set_ui_prefs(UiPrefs {
                show_file_extensions: true,
                show_chat_meters: false,
            });
            s.set_onboarding_purpose("  여행 계획 ");
        })
        .unwrap();

    let again = SettingsStore::new(dir.path().join("app-data")).load();
    assert_eq!(again.theme(), Theme::Dark);
    assert_eq!(again.language(), Language::En);
    assert!(again.ui_prefs().show_file_extensions);
    assert_eq!(again.onboarding_purpose().as_deref(), Some("여행 계획"));
}

#[test]
fn keys_this_crate_does_not_know_survive_a_save() {
    let dir = tempfile::tempdir().unwrap();
    let store = SettingsStore::new(dir.path());
    std::fs::write(
        store.file(),
        r#"{"vaultDir":"/v","mcpServers":[{"name":"a"}],"theme":"light"}"#,
    )
    .unwrap();
    store.update(|s| s.set_theme(Theme::Dark)).unwrap();
    let map = store.load();
    assert_eq!(map.as_map()["vaultDir"], "/v");
    assert_eq!(map.as_map()["mcpServers"][0]["name"], "a");
    assert_eq!(map.theme(), Theme::Dark);
}

#[test]
fn a_missing_file_reads_as_defaults() {
    let dir = tempfile::tempdir().unwrap();
    let settings = SettingsStore::new(dir.path().join("none")).load();
    assert_eq!(settings.theme(), Theme::Light);
    assert_eq!(settings.language(), Language::Ko);
    assert_eq!(settings.ui_prefs(), UiPrefs::default());
    assert_eq!(settings.onboarding_purpose(), None);
}

#[test]
fn a_corrupt_file_is_set_aside_and_the_app_starts_with_defaults() {
    for broken in ["{not json", "[1,2]", "\"text\"", "\u{FFFD}"] {
        let dir = tempfile::tempdir().unwrap();
        let store = SettingsStore::new(dir.path());
        std::fs::write(store.file(), broken).unwrap();

        let settings = store.load();
        assert_eq!(settings.theme(), Theme::Light, "{broken}");
        assert!(
            !store.file().exists(),
            "{broken}: corrupt file left in place"
        );
        let aside: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with("settings.json.corrupt-"))
            .collect();
        assert_eq!(aside.len(), 1, "{broken}: {aside:?}");
        assert_eq!(
            std::fs::read_to_string(dir.path().join(&aside[0])).unwrap(),
            broken
        );

        // 다음 저장은 새 파일을 만들고 옮겨 둔 증거는 남는다
        store.update(|s| s.set_language(Language::En)).unwrap();
        assert_eq!(store.load().language(), Language::En);
        assert!(dir.path().join(&aside[0]).exists());
    }
}

#[test]
fn unknown_values_normalize_instead_of_failing() {
    let dir = tempfile::tempdir().unwrap();
    let store = SettingsStore::new(dir.path());
    std::fs::write(
        store.file(),
        r#"{"theme":"purple","language":"fr","uiPrefs":"on","onboardingPurpose":3}"#,
    )
    .unwrap();
    let settings = store.load();
    assert_eq!(settings.theme(), Theme::Light);
    assert_eq!(settings.language(), Language::Ko);
    assert_eq!(settings.ui_prefs(), UiPrefs::default());
    assert_eq!(settings.onboarding_purpose(), None);
}

/// 읽기 오류는 깨진 파일이 아니다 — 옮기지 않고, 그 상태에서 저장하면 실패한다(기본값으로 덮어 다른 키를 잃지 않게)
#[cfg(unix)]
#[test]
fn an_unreadable_file_is_left_alone_and_not_overwritten() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let store = SettingsStore::new(dir.path());
    let original = r#"{"theme":"dark","vaultDir":"/v"}"#;
    std::fs::write(store.file(), original).unwrap();
    std::fs::set_permissions(store.file(), std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::read_to_string(store.file()).is_ok() {
        // root 는 권한을 무시한다 — 이 판정을 할 수 없다
        return;
    }

    assert!(store.try_load().is_err());
    assert_eq!(
        store.load().theme(),
        Theme::Light,
        "read falls back to defaults"
    );
    assert!(store.update(|s| s.set_language(Language::En)).is_err());

    std::fs::set_permissions(store.file(), std::fs::Permissions::from_mode(0o600)).unwrap();
    assert_eq!(std::fs::read_to_string(store.file()).unwrap(), original);
    let names: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(
        names,
        vec!["settings.json".to_string()],
        "nothing set aside"
    );
}

#[test]
fn non_utf8_content_is_set_aside_so_saving_works_again() {
    let dir = tempfile::tempdir().unwrap();
    let store = SettingsStore::new(dir.path());
    std::fs::write(store.file(), [0xff, 0xfe, 0x7b]).unwrap();
    assert_eq!(store.load().theme(), Theme::Light);
    assert!(!store.file().exists(), "non-UTF-8 file left in place");
    store.update(|s| s.set_theme(Theme::Dark)).unwrap();
    assert_eq!(store.load().theme(), Theme::Dark);
}
