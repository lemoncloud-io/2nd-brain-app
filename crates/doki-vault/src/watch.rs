//! 볼트 재귀 감시 — 디바운스로 변경 경로를 묶어 알린다(Electron 판 `vault-watcher.ts`).
//! `.git`·`.locks` 변경은 무시하되 `.git/logs/HEAD`(커밋·병합·체크아웃의 유일한 흔적)는 빈 묶음 = "전부 다시 보라".
//! hold 중에는 적립만 하고 `release` 에 한 번 보낸다 — 위키화가 파일을 수십 번 쓰는 동안 트리가 깜빡이지 않게.
//! ui-hangul-ignore: 개발자 주석

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, SystemTime};

use notify::event::{CreateKind, ModifyKind, RemoveKind, RenameMode};
use notify::{EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use serde::Serialize;
use specta::Type;

/// 묶을 변경이 없어도 이만큼마다 깨어 볼트 폴더가 남았는지 본다 — Windows 는 감시하던 폴더 자체가 지워져도 알리지 않는다
const ROOT_POLL: Duration = Duration::from_secs(1);

/// 바뀐 종류 — 이름 바꾸기·이동은 구별하지 않는다. 옛 경로는 removed, 새 경로는 created(없던 이름)로 알린다.
/// macOS(FSEvents)는 새 경로를 modified 로, 옛 경로는 아예 안 알릴 때가 있다 — 플랫폼마다 다르다
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case")]
pub enum VaultChangeKind {
    Created,
    Modified,
    Removed,
}

/// 바뀐 경로 하나 — 볼트 상대경로, 종류, 폴더인지
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct VaultChange {
    pub path: String,
    pub kind: VaultChangeKind,
    pub is_dir: bool,
}

pub struct WatchOpts {
    pub debounce: Duration,
    /// 바뀐 볼트 상대경로 묶음 — 빈 묶음은 "전부 다시 보라"
    pub on_change: Box<dyn Fn(Vec<String>) + Send>,
    /// `on_change` 직전에 같은 묶음을 종류와 함께 — 빈 묶음은 "전부 다시 보라"
    pub on_changes: Box<dyn Fn(Vec<VaultChange>) + Send>,
    /// 볼트 폴더가 사라졌거나 감시가 죽었다 — 한 번만
    pub on_error: Box<dyn Fn() + Send>,
    pub is_held: Box<dyn Fn() -> bool + Send>,
}

/// 이벤트 하나가 말하는 것 — Unknown 은 라이브러리가 종류를 못 가린 것(지금 있는가로 정한다)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ev {
    Create,
    Modify,
    Remove,
    Unknown,
}

enum Msg {
    Path(PathBuf, Ev, bool),
    Error,
    /// 감시를 걸지도 못했다 — 폴더가 있어도 끝낸다
    Fatal,
    Release,
    Stop,
}

pub struct VaultWatcher {
    tx: Sender<Msg>,
    /// 감시 스레드가 살아 있나 — 폴더가 사라져 멈췄으면 같은 폴더를 다시 열 때 새로 건다
    alive: Arc<AtomicBool>,
    // 놓으면 OS 감시가 멈춘다
    _watcher: Option<RecommendedWatcher>,
}

impl VaultWatcher {
    /// hold 가 풀렸을 때 적립한 변경을 바로 보낸다
    pub fn release(&self) {
        let _ = self.tx.send(Msg::Release);
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }
}

impl Drop for VaultWatcher {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Stop);
    }
}

/// 한 디바운스 창 안에서 한 경로의 이벤트를 접는다 — 만든 뒤 고침 = 생성, 만든 뒤 지움 = 삭제,
/// 고친 뒤 지움 = 삭제, 지운 뒤 만듦 = 수정(저장 도구가 지우고 다시 쓴다)
fn fold(prev: Option<Ev>, ev: Ev) -> Ev {
    match (prev, ev) {
        (None, ev) => ev,
        (Some(Ev::Create), Ev::Remove) => Ev::Remove,
        (Some(Ev::Create), _) => Ev::Create,
        (Some(Ev::Modify), Ev::Remove) => Ev::Remove,
        (Some(Ev::Modify), _) => Ev::Modify,
        (Some(Ev::Remove), Ev::Create) => Ev::Modify,
        (Some(Ev::Remove), _) => Ev::Remove,
        (Some(Ev::Unknown), ev) => ev,
    }
}

/// 보내기 직전에 "지금 있는가"로 바로잡는다 — FSEvents 는 플래그를 뭉쳐 보내(만든 직후의 수정에도 Create 가 붙고,
/// 감시 직전에 만든 파일의 Create 도 다시 온다) 이벤트 순서만으로는 틀린다.
/// 있는데 삭제 = 수정, 없는데 생성·수정·미상 = 삭제. 만들자마자 지워진 파일도 삭제로 알린다 —
/// 감시 직전에 만든 파일의 Create 가 되살아와 있던 파일의 삭제와 구별되지 않으니, 삭제를 놓치는 쪽보다 낫다.
/// 생성은 `born_after` 이후에 태어난 파일만 인정한다(탄생 시각을 못 읽으면 이벤트를 믿는다)
fn settle(
    root: &Path,
    rel: &str,
    ev: Ev,
    hint_dir: bool,
    born_after: SystemTime,
) -> Option<VaultChange> {
    let meta = std::fs::symlink_metadata(root.join(rel)).ok();
    let (kind, is_dir) = match (meta, ev) {
        (None, Ev::Create) => return None,
        (Some(m), Ev::Create) => {
            let born = m.created().map(|t| t >= born_after).unwrap_or(true);
            (
                if born {
                    VaultChangeKind::Created
                } else {
                    VaultChangeKind::Modified
                },
                m.is_dir(),
            )
        }
        (Some(m), _) => (VaultChangeKind::Modified, m.is_dir()),
        (None, _) => (VaultChangeKind::Removed, hint_dir),
    };
    Some(VaultChange {
        path: rel.to_string(),
        kind,
        is_dir,
    })
}

/// notify 이벤트 → (종류, 폴더인가). 이름 바꾸기는 From=삭제, To=생성, Both=[옛, 새], 그 밖은 Unknown
fn ev_of(kind: &EventKind, index: usize) -> (Ev, bool) {
    match kind {
        EventKind::Create(k) => (Ev::Create, *k == CreateKind::Folder),
        EventKind::Remove(k) => (Ev::Remove, *k == RemoveKind::Folder),
        EventKind::Modify(ModifyKind::Name(RenameMode::From)) => (Ev::Remove, false),
        EventKind::Modify(ModifyKind::Name(RenameMode::To)) => (Ev::Create, false),
        EventKind::Modify(ModifyKind::Name(RenameMode::Both)) => {
            (if index == 0 { Ev::Remove } else { Ev::Create }, false)
        }
        EventKind::Modify(ModifyKind::Name(_)) => (Ev::Unknown, false),
        EventKind::Modify(_) => (Ev::Modify, false),
        _ => (Ev::Unknown, false),
    }
}

enum Class {
    Ignored,
    Commit,
    File(String),
}

fn classify(root: &Path, abs: &Path) -> Option<Class> {
    let rel = abs.strip_prefix(root).ok()?;
    let parts: Vec<String> = rel
        .components()
        .filter_map(|c| match c {
            Component::Normal(s) => Some(s.to_string_lossy().into_owned()),
            _ => None,
        })
        .collect();
    if parts.is_empty() {
        return None;
    }
    if parts.iter().any(|p| p == ".git" || p == ".locks") {
        let commit =
            parts.len() == 3 && parts[0] == ".git" && parts[1] == "logs" && parts[2] == "HEAD";
        return Some(if commit {
            Class::Commit
        } else {
            Class::Ignored
        });
    }
    Some(Class::File(parts.join("/")))
}

/// 감시를 시작한다. 이미 없는 폴더면 `on_error` 를 부르고 아무것도 보지 않는 감시를 돌려준다
pub fn watch_vault(dir: &Path, opts: WatchOpts) -> VaultWatcher {
    let (tx, rx) = mpsc::channel::<Msg>();
    // FSEvents 는 실제 경로(/private/var/…)로 알린다 — 두 표기 모두 벗길 수 있게
    let roots: Vec<PathBuf> = {
        let mut roots = vec![dir.to_path_buf()];
        if let Ok(real) = dir.canonicalize()
            && real != dir
        {
            roots.push(real);
        }
        roots
    };
    let root = dir.to_path_buf();
    let events = tx.clone();
    let watcher =
        notify::recommended_watcher(move |res: notify::Result<notify::Event>| match res {
            Ok(event) => {
                if matches!(event.kind, EventKind::Access(_)) {
                    return;
                }
                for (i, path) in event.paths.into_iter().enumerate() {
                    let (ev, dir) = ev_of(&event.kind, i);
                    let _ = events.send(Msg::Path(path, ev, dir));
                }
            }
            Err(_) => {
                let _ = events.send(Msg::Error);
            }
        })
        .and_then(|mut w| w.watch(dir, RecursiveMode::Recursive).map(|()| w));
    let watcher = match watcher {
        Ok(w) => Some(w),
        Err(err) => {
            eprintln!("[doki-vault] could not watch {}: {err}", dir.display());
            let _ = tx.send(Msg::Fatal);
            None
        }
    };

    let alive = Arc::new(AtomicBool::new(true));
    let alive_in_thread = alive.clone();
    let root_for_errors = dir.to_path_buf();
    thread::spawn(move || {
        // 어느 길로 끝나든 죽었다고 남긴다
        struct Dead(Arc<AtomicBool>);
        impl Drop for Dead {
            fn drop(&mut self) {
                self.0.store(false, Ordering::SeqCst);
            }
        }
        let mark_dead = alive_in_thread.clone();
        let _dead = Dead(alive_in_thread);
        let WatchOpts {
            debounce,
            on_change,
            on_changes,
            on_error,
            is_held,
        } = opts;
        let mut pending: BTreeMap<String, (Option<Ev>, bool)> = BTreeMap::new();
        // 이 감시가 이미 생성이라고 알린 경로 — 같은 파일의 뒤이은 수정에 붙는 Create 플래그를 수정으로 돌린다
        let mut created: BTreeSet<String> = BTreeSet::new();
        let started = SystemTime::now();
        let mut committed = false;
        let mut armed = false;
        // 알리기 전에 죽었다고 남긴다 — 알림을 받고 곧장 다시 열면 새 감시를 건다
        let fail = |on_error: &dyn Fn()| {
            mark_dead.store(false, Ordering::SeqCst);
            on_error();
        };
        loop {
            let msg = rx.recv_timeout(if armed { debounce } else { ROOT_POLL });
            match msg {
                Ok(Msg::Path(path, ev, dir)) => {
                    // 루트 자체가 사라졌다 — 이동·삭제
                    if !root.exists() {
                        fail(&*on_error);
                        return;
                    }
                    let class = roots.iter().find_map(|r| classify(r, &path));
                    match class {
                        Some(Class::File(rel)) => {
                            let slot = pending.entry(rel).or_insert((None, false));
                            *slot = (Some(fold(slot.0, ev)), slot.1 || dir);
                            armed = true;
                        }
                        Some(Class::Commit) => {
                            committed = true;
                            armed = true;
                        }
                        Some(Class::Ignored) | None => {}
                    }
                }
                // 감시 오류 — 폴더가 사라졌을 때만 끝낸다. 하위 폴더 권한 같은 일시 오류로 감시를 영영 잃지 않게
                Ok(Msg::Error) => {
                    if root_for_errors.exists() {
                        eprintln!(
                            "[doki-vault] watch error under {}, still watching",
                            root_for_errors.display()
                        );
                        continue;
                    }
                    fail(&*on_error);
                    return;
                }
                Ok(Msg::Fatal) => {
                    fail(&*on_error);
                    return;
                }
                Ok(Msg::Release) | Err(RecvTimeoutError::Timeout) => {
                    // 하위 파일이 지워지는 알림만 오고 루트가 사라진 알림은 없을 수 있다(Windows) — 보내기 전에 루트를 본다
                    if !root.exists() {
                        fail(&*on_error);
                        return;
                    }
                    if pending.is_empty() && !committed {
                        armed = false;
                        continue;
                    }
                    // hold 중 — 적립해 둔 채 주기적으로 다시 본다(활동이 끝나면 보낸다)
                    if is_held() {
                        armed = true;
                        continue;
                    }
                    // 커밋은 어느 파일이 달라 보이는지 말해 주지 않는다 — 빈 묶음은 "전부 다시 보라"
                    let was_commit = committed;
                    let changes: Vec<VaultChange> = if committed {
                        Vec::new()
                    } else {
                        std::mem::take(&mut pending)
                            .into_iter()
                            .filter_map(|(rel, (ev, dir))| settle(&root, &rel, ev?, dir, started))
                            .map(|c| match c.kind {
                                VaultChangeKind::Created if !created.insert(c.path.clone()) => {
                                    VaultChange {
                                        kind: VaultChangeKind::Modified,
                                        ..c
                                    }
                                }
                                VaultChangeKind::Removed => {
                                    created.remove(&c.path);
                                    c
                                }
                                _ => c,
                            })
                            .collect()
                    };
                    pending.clear();
                    committed = false;
                    armed = false;
                    // 접고 나니 보낼 것이 없다(생성 알림만 있던 파일이 그 사이 사라진 경우)
                    if changes.is_empty() && !was_commit {
                        continue;
                    }
                    let rels = changes.iter().map(|c| c.path.clone()).collect();
                    on_changes(changes);
                    on_change(rels);
                }
                Ok(Msg::Stop) | Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    });

    VaultWatcher {
        tx,
        alive,
        _watcher: watcher,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::sync::Mutex;
    use std::time::Instant;

    #[test]
    fn fold_rules() {
        assert_eq!(fold(Some(Ev::Create), Ev::Modify), Ev::Create);
        assert_eq!(fold(Some(Ev::Create), Ev::Remove), Ev::Remove);
        assert_eq!(fold(Some(Ev::Modify), Ev::Remove), Ev::Remove);
        assert_eq!(fold(Some(Ev::Remove), Ev::Create), Ev::Modify);
        assert_eq!(fold(Some(Ev::Modify), Ev::Modify), Ev::Modify);
    }

    #[test]
    fn settle_checks_existence() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("a.md"), "a").unwrap();
        fs::create_dir(tmp.path().join("d")).unwrap();
        let kind = |rel, ev| {
            settle(tmp.path(), rel, ev, false, SystemTime::UNIX_EPOCH).map(|c| (c.kind, c.is_dir))
        };
        assert_eq!(
            kind("a.md", Ev::Create),
            Some((VaultChangeKind::Created, false))
        );
        assert_eq!(
            kind("a.md", Ev::Remove),
            Some((VaultChangeKind::Modified, false))
        );
        assert_eq!(
            kind("d", Ev::Unknown),
            Some((VaultChangeKind::Modified, true))
        );
        assert_eq!(
            kind("gone.md", Ev::Modify),
            Some((VaultChangeKind::Removed, false))
        );
        assert_eq!(kind("gone.md", Ev::Create), None);
        // 감시를 시작하기 전에 태어난 파일의 Create 는 수정이다
        let late = SystemTime::now() + Duration::from_secs(60);
        let c = settle(tmp.path(), "a.md", Ev::Create, false, late).unwrap();
        assert_eq!(c.kind, VaultChangeKind::Modified);
    }

    type Seen = Arc<Mutex<Vec<Vec<VaultChange>>>>;

    fn watched(dir: &Path) -> (VaultWatcher, Seen) {
        let seen: Seen = Arc::default();
        let sink = seen.clone();
        let w = watch_vault(
            dir,
            WatchOpts {
                debounce: Duration::from_millis(300),
                on_change: Box::new(|_| {}),
                on_changes: Box::new(move |c| sink.lock().unwrap().push(c)),
                on_error: Box::new(|| {}),
                is_held: Box::new(|| false),
            },
        );
        // FSEvents 가 자리를 잡을 때까지
        thread::sleep(Duration::from_millis(300));
        (w, seen)
    }

    /// `act` 를 하고 `path` 에 대한 마지막 알림을 (종류, 폴더인가)로 돌려준다 — 한 묶음이 나올 때까지 기다린다
    fn observe(seen: &Seen, act: impl FnOnce(), path: &str) -> Option<(VaultChangeKind, bool)> {
        seen.lock().unwrap().clear();
        act();
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until {
            thread::sleep(Duration::from_millis(100));
            let got = seen.lock().unwrap();
            if got.iter().flatten().any(|c| c.path == path) {
                break;
            }
        }
        // 늦게 오는 묶음까지
        thread::sleep(Duration::from_millis(600));
        let got = seen.lock().unwrap();
        eprintln!("{path}: {got:?}");
        got.iter()
            .flatten()
            .filter(|c| c.path == path)
            .map(|c| (c.kind, c.is_dir))
            .next_back()
    }

    #[test]
    fn reports_create_modify_delete_for_files_and_dirs() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().canonicalize().unwrap();
        fs::write(dir.join("b.md"), "b").unwrap();
        fs::write(dir.join("c.md"), "c").unwrap();
        fs::create_dir(dir.join("e")).unwrap();
        let (_w, seen) = watched(&dir);
        let (a, b, c, d, e) = (
            dir.join("a.md"),
            dir.join("b.md"),
            dir.join("c.md"),
            dir.join("d"),
            dir.join("e"),
        );
        let got = observe(&seen, || fs::write(&a, "a").unwrap(), "a.md");
        assert_eq!(got, Some((VaultChangeKind::Created, false)));
        let got = observe(&seen, || fs::write(&b, "b2").unwrap(), "b.md");
        assert_eq!(got, Some((VaultChangeKind::Modified, false)));
        let got = observe(&seen, || fs::remove_file(&c).unwrap(), "c.md");
        assert_eq!(got, Some((VaultChangeKind::Removed, false)));
        let got = observe(&seen, || fs::create_dir(&d).unwrap(), "d");
        assert_eq!(got, Some((VaultChangeKind::Created, true)));
        let got = observe(&seen, || fs::remove_dir(&e).unwrap(), "e");
        assert_eq!(got, Some((VaultChangeKind::Removed, true)));
    }

    #[test]
    fn overlapping_events_collapse_per_path() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().canonicalize().unwrap();
        fs::write(dir.join("m.md"), "m").unwrap();
        fs::write(dir.join("r.md"), "r").unwrap();
        let (_w, seen) = watched(&dir);
        // 생성 뒤 수정 → 생성
        let n = dir.join("n.md");
        let got = observe(
            &seen,
            || {
                fs::write(&n, "1").unwrap();
                fs::write(&n, "2").unwrap();
            },
            "n.md",
        );
        assert_eq!(got, Some((VaultChangeKind::Created, false)));
        // 생성 뒤 삭제 → 삭제(위 settle 주석)
        let t = dir.join("t.md");
        let got = observe(
            &seen,
            || {
                fs::write(&t, "1").unwrap();
                fs::remove_file(&t).unwrap();
            },
            "t.md",
        );
        assert_eq!(got, Some((VaultChangeKind::Removed, false)));
        // 수정 뒤 삭제 → 삭제
        let m = dir.join("m.md");
        let got = observe(
            &seen,
            || {
                fs::write(&m, "2").unwrap();
                fs::remove_file(&m).unwrap();
            },
            "m.md",
        );
        assert_eq!(got, Some((VaultChangeKind::Removed, false)));
        // 삭제 뒤 같은 이름으로 다시 생성(저장 도구의 덮어쓰기) → 수정
        let r = dir.join("r.md");
        let got = observe(
            &seen,
            || {
                fs::remove_file(&r).unwrap();
                fs::write(&r, "2").unwrap();
            },
            "r.md",
        );
        assert_eq!(got, Some((VaultChangeKind::Modified, false)));
    }

    #[test]
    fn rename_reports_old_removed_and_new_present() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().canonicalize().unwrap();
        fs::write(dir.join("old.md"), "x").unwrap();
        let (_w, seen) = watched(&dir);
        let (old, new) = (dir.join("old.md"), dir.join("new.md"));
        // 감시 직전에 만든 old.md 의 되살아난 이벤트가 먼저 지나가게
        thread::sleep(Duration::from_millis(1500));
        seen.lock().unwrap().clear();
        fs::rename(&old, &new).unwrap();
        let kind_of = |p: &str| {
            let got = seen.lock().unwrap();
            got.iter().flatten().find(|c| c.path == p).map(|c| c.kind)
        };
        // 새 경로는 반드시 온다. 옛 경로는 macOS(FSEvents)가 새 경로만 알리는 때가 있어 오면 삭제여야 한다고만 본다
        let until = Instant::now() + Duration::from_secs(5);
        while Instant::now() < until && kind_of("new.md").is_none() {
            thread::sleep(Duration::from_millis(100));
        }
        thread::sleep(Duration::from_millis(600));
        assert!(matches!(
            kind_of("old.md"),
            None | Some(VaultChangeKind::Removed)
        ));
        // 이동은 플랫폼마다 새 경로를 생성으로(Linux·Windows) 또는 수정으로(macOS, 탄생 시각이 옛 것을 이어 감시 전)
        assert!(matches!(
            kind_of("new.md"),
            Some(VaultChangeKind::Created | VaultChangeKind::Modified)
        ));
    }
}
