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

/// 바뀐 경로 하나 — 볼트 상대경로, 종류, 폴더인지. 폴더인지 모르면 꾸며내지 않고 None(null)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct VaultChange {
    pub path: String,
    pub kind: VaultChangeKind,
    pub is_dir: Option<bool>,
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
    Path(PathBuf, Ev, Option<bool>),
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

/// 한 디바운스 창 안에서 한 경로에 대해 처음 본 것 — 창 시작 때 그 경로가 있었는가를 가늠하는 유일한 단서.
/// Create 로 시작 = 창 시작 때 없었다, 그 밖(Modify·Remove·Unknown) = 있었다 — 다만 `known`(감시 시작 때 있던 경로 +
/// 이 감시가 본 경로)에 있으면 Create 로 시작해도 있었다. FSEvents 는 지난 Create 플래그를 지울 때도 붙여 보내기 때문이다.
/// 한계: 감시 시작 뒤 만든 파일이 `known` 에 오르기 전에 지워지면 "만들고 지움"이고, 감시 시작 때의 훑기와 그 사이에
/// 생긴 파일은 구별되지 않는다(있던 것으로 보아 삭제로 알린다 — `wiki:changed` 는 영향 없음)
#[derive(Debug, Clone, Copy)]
struct Win {
    first: Ev,
    /// 같은 창에서 Remove 도 봤나 — Create 로 시작해도 "지우고 다시 만듦"(있던 파일)과 "만들고 지우고 다시 만듦"을 가른다
    saw_remove: bool,
    /// 이벤트가 말해 준 폴더 여부 — 이름 바꾸기·`Any` 종류는 모른다(None)
    dir: Option<bool>,
}

/// 이 감시가 지금 있다고 본 경로 — 삭제된 경로의 폴더 여부를 기억하고,
/// 탄생 시각으로 "같은 파일의 뒤이은 수정에 붙는 Create 플래그"와 "지우고 새로 만든 같은 이름"을 가른다
#[derive(Debug, Clone, Copy)]
struct Known {
    birth: Option<SystemTime>,
    is_dir: bool,
}

/// 알려진 한계(`wiki:changes` 만 — `wiki:changed` 는 영향 없다): (1) 감시 중 만들고 곧 지운 임시 파일이 `removed` 로 나갈 수 있다,
/// (2) 만들고 지운 뒤 다시 만든 파일이 `modified` 로 나갈 수 있다, (3) 이름 바꾸기의 옛 경로 신호가 안 오면 나중의 같은 이름 생성이
/// `modified` 로 나갈 수 있다, (4) 삭제된 경로의 폴더 여부는 신호의 힌트에 기대어 틀릴 수 있다
/// 보내기 직전에 창 시작 때(`Win::first`)와 지금(디스크)을 비교해 종류를 정한다 —
/// 시작 때 없고 지금 있음 = 생성, 있고 있음 = 수정, 있고 없음 = 삭제, 없고 없음 = 알리지 않는다(구독자는 본 적 없는 파일).
/// 생성은 `born_after` 이후에 태어났고 이미 알린 같은 파일이 아닐 때만 인정한다(탄생 시각을 못 읽으면 이벤트를 믿는다).
/// 지워진 경로는 `known` 에서 뺀다 — 이동의 옛 경로 이벤트가 안 와 남은 항목은 같은 이름이 다시 만들어질 때 탄생 시각이 달라 걸러진다
fn settle(
    root: &Path,
    rel: &str,
    win: Win,
    known: &mut BTreeMap<String, Known>,
    born_after: SystemTime,
) -> Option<VaultChange> {
    let Some(m) = std::fs::symlink_metadata(root.join(rel)).ok() else {
        let remembered = known.remove(rel).map(|k| k.is_dir);
        if win.first == Ev::Create && remembered.is_none() {
            return None;
        }
        return Some(VaultChange {
            path: rel.to_string(),
            kind: VaultChangeKind::Removed,
            is_dir: win.dir.or(remembered),
        });
    };
    let birth = m.created().ok();
    let born = birth.map(|t| t >= born_after).unwrap_or(true);
    // 창 시작 때 있었나: Create 로 시작해도 이미 알던 파일(감시 시작 때 있었거나 같은 탄생 시각이거나 이 창에서 지운 것)이면 있었다.
    // 알던 이름이라도 탄생 시각이 다르고 Remove 를 못 봤으면(이동의 옛 경로 이벤트가 안 온 경우) 새 파일이다
    let existed = win.first != Ev::Create
        || known
            .get(rel)
            .is_some_and(|k| win.saw_remove || k.birth.is_none() || k.birth == birth);
    let kind = if !existed && born {
        VaultChangeKind::Created
    } else {
        VaultChangeKind::Modified
    };
    known.insert(
        rel.to_string(),
        Known {
            birth,
            is_dir: m.is_dir(),
        },
    );
    Some(VaultChange {
        path: rel.to_string(),
        kind,
        is_dir: Some(m.is_dir()),
    })
}

/// 감시를 시작할 때 이미 있는 경로 — 이것이 없으면 FSEvents 가 감시 직전에 만든 파일의 삭제(Create 플래그가 붙어 온다)를
/// "만들고 지움"으로 오인한다. 탄생 시각은 비워 둔다(뒤이은 Create 플래그는 `born_after` 로 수정이 된다).
/// ponytail: 볼트 전체를 한 번 훑는다 — 파일 수만 개에서 느리면 최근 것만 훑는 쪽으로 줄인다
fn snapshot(root: &Path) -> BTreeMap<String, Known> {
    fn walk(dir: &Path, prefix: &str, out: &mut BTreeMap<String, Known>) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            if name == ".git" || name == ".locks" {
                continue;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let rel = if prefix.is_empty() {
                name
            } else {
                format!("{prefix}/{name}")
            };
            if kind.is_dir() {
                walk(&entry.path(), &rel, out);
            }
            out.insert(
                rel,
                Known {
                    birth: None,
                    is_dir: kind.is_dir(),
                },
            );
        }
    }
    let mut out = BTreeMap::new();
    walk(root, "", &mut out);
    out
}

/// notify 이벤트 → (종류, 폴더인가). 이름 바꾸기는 From=삭제, To=생성, Both=[옛, 새], 그 밖은 Unknown
fn ev_of(kind: &EventKind, index: usize) -> (Ev, Option<bool>) {
    match kind {
        EventKind::Create(k) => (
            Ev::Create,
            dir_of(*k == CreateKind::Folder, *k == CreateKind::File),
        ),
        EventKind::Remove(k) => (
            Ev::Remove,
            dir_of(*k == RemoveKind::Folder, *k == RemoveKind::File),
        ),
        EventKind::Modify(ModifyKind::Name(RenameMode::From)) => (Ev::Remove, None),
        EventKind::Modify(ModifyKind::Name(RenameMode::To)) => (Ev::Create, None),
        EventKind::Modify(ModifyKind::Name(RenameMode::Both)) => {
            (if index == 0 { Ev::Remove } else { Ev::Create }, None)
        }
        EventKind::Modify(ModifyKind::Name(_)) => (Ev::Unknown, None),
        EventKind::Modify(_) => (Ev::Modify, None),
        _ => (Ev::Unknown, None),
    }
}

/// 이벤트 종류가 폴더·파일을 말하면 그 값, `Any`·`Other` 면 모른다
fn dir_of(folder: bool, file: bool) -> Option<bool> {
    if folder {
        Some(true)
    } else if file {
        Some(false)
    } else {
        None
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
    // 감시를 걸기 전에 잰다 — 걸고 바로 만든 파일이 "감시 전에 태어난 파일"로 오인되지 않게
    // 감시 스레드가 아니라 여기서 훑는다 — 스레드가 늦게 뜨면 그 사이에 만든 파일이 "있던 것"으로 잡혀 수정으로 나간다
    let known = snapshot(dir);
    let started = SystemTime::now();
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
        // `wiki:changed` 용 — 바뀐 경로 묶음. 종류 판정과 무관하게 main 과 똑같이 모은다
        let mut pending: BTreeSet<String> = BTreeSet::new();
        // `wiki:changes` 용 — 창 안에서 경로마다 처음 본 이벤트
        let mut wins: BTreeMap<String, Win> = BTreeMap::new();
        let mut known = known;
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
                            let win = wins.entry(rel.clone()).or_insert(Win {
                                first: ev,
                                saw_remove: false,
                                dir,
                            });
                            win.dir = win.dir.or(dir);
                            win.saw_remove |= ev == Ev::Remove;
                            pending.insert(rel);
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
                        std::mem::take(&mut wins)
                            .into_iter()
                            .filter_map(|(rel, win)| settle(&root, &rel, win, &mut known, started))
                            .collect()
                    };
                    let rels = if committed {
                        Vec::new()
                    } else {
                        std::mem::take(&mut pending).into_iter().collect()
                    };
                    pending.clear();
                    wins.clear();
                    committed = false;
                    armed = false;
                    // 종류가 하나도 안 남아도 `wiki:changed` 는 나간다 — 종류는 덧붙이는 알림일 뿐
                    if !changes.is_empty() || was_commit {
                        on_changes(changes);
                    }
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

    fn win(first: Ev) -> Win {
        Win {
            first,
            saw_remove: false,
            dir: None,
        }
    }

    #[test]
    fn settle_compares_window_start_with_disk() {
        let tmp = tempfile::tempdir().unwrap();
        fs::write(tmp.path().join("a.md"), "a").unwrap();
        fs::create_dir(tmp.path().join("d")).unwrap();
        let mut known = BTreeMap::new();
        let epoch = SystemTime::UNIX_EPOCH;
        let mut kind = |rel, first| {
            settle(tmp.path(), rel, win(first), &mut known, epoch).map(|c| (c.kind, c.is_dir))
        };
        // 창 시작 때 없고 지금 있음 = 생성, 있고 있음 = 수정
        assert_eq!(
            kind("a.md", Ev::Create),
            Some((VaultChangeKind::Created, Some(false)))
        );
        assert_eq!(
            kind("a.md", Ev::Remove),
            Some((VaultChangeKind::Modified, Some(false)))
        );
        assert_eq!(
            kind("d", Ev::Unknown),
            Some((VaultChangeKind::Modified, Some(true)))
        );
        // 있었고 없음 = 삭제(폴더 여부는 기억한 값), 만들고 지움 = 알리지 않음
        assert_eq!(
            kind("d", Ev::Modify).map(|c| c.0),
            Some(VaultChangeKind::Modified)
        );
        fs::remove_dir(tmp.path().join("d")).unwrap();
        assert_eq!(
            kind("d", Ev::Unknown),
            Some((VaultChangeKind::Removed, Some(true)))
        );
        assert_eq!(
            kind("gone.md", Ev::Modify),
            Some((VaultChangeKind::Removed, None))
        );
        assert_eq!(kind("gone.md", Ev::Create), None);
        // 감시를 시작하기 전에 태어난 파일의 Create 는 수정이다
        let late = SystemTime::now() + Duration::from_secs(60);
        let c = settle(
            tmp.path(),
            "a.md",
            win(Ev::Create),
            &mut BTreeMap::new(),
            late,
        )
        .unwrap();
        assert_eq!(c.kind, VaultChangeKind::Modified);
    }

    #[test]
    fn settle_tells_a_new_file_from_the_same_file_and_forgets_removed_paths() {
        let tmp = tempfile::tempdir().unwrap();
        let mut known = BTreeMap::new();
        let epoch = SystemTime::UNIX_EPOCH;
        fs::write(tmp.path().join("a.md"), "a").unwrap();
        let first = settle(tmp.path(), "a.md", win(Ev::Create), &mut known, epoch).unwrap();
        assert_eq!(first.kind, VaultChangeKind::Created);
        // 같은 파일의 뒤이은 수정에 붙은 Create 플래그 = 수정
        let again = settle(tmp.path(), "a.md", win(Ev::Create), &mut known, epoch).unwrap();
        assert_eq!(again.kind, VaultChangeKind::Modified);
        // 지우면 집합에서 빠진다
        fs::remove_file(tmp.path().join("a.md")).unwrap();
        let gone = settle(tmp.path(), "a.md", win(Ev::Remove), &mut known, epoch).unwrap();
        assert_eq!(gone.kind, VaultChangeKind::Removed);
        assert!(known.is_empty());
        // 이동의 옛 경로 이벤트가 안 와 집합에 남은 항목: 같은 이름의 새 파일은 생성이다
        known.insert(
            "a.md".into(),
            Known {
                birth: Some(epoch),
                is_dir: false,
            },
        );
        fs::write(tmp.path().join("a.md"), "new").unwrap();
        let fresh = settle(tmp.path(), "a.md", win(Ev::Create), &mut known, epoch).unwrap();
        assert_eq!(fresh.kind, VaultChangeKind::Created);
    }

    type Seen = Arc<Mutex<Vec<Vec<VaultChange>>>>;

    type Paths = Arc<Mutex<Vec<Vec<String>>>>;

    fn watched(dir: &Path) -> (VaultWatcher, Seen) {
        let (w, seen, _) = watched_both(dir);
        (w, seen)
    }

    /// `wiki:changed`(경로 묶음)와 `wiki:changes`(종류 묶음)를 함께 모은다
    fn watched_both(dir: &Path) -> (VaultWatcher, Seen, Paths) {
        let seen: Seen = Arc::default();
        let sink = seen.clone();
        let paths: Paths = Arc::default();
        let path_sink = paths.clone();
        let w = watch_vault(
            dir,
            WatchOpts {
                debounce: Duration::from_millis(300),
                on_change: Box::new(move |p| path_sink.lock().unwrap().push(p)),
                on_changes: Box::new(move |c| sink.lock().unwrap().push(c)),
                on_error: Box::new(|| {}),
                is_held: Box::new(|| false),
            },
        );
        // FSEvents 가 자리를 잡을 때까지
        thread::sleep(Duration::from_millis(300));
        (w, seen, paths)
    }

    /// `act` 를 하고 `path` 에 대한 마지막 알림을 (종류, 폴더인가)로 돌려준다 — 한 묶음이 나올 때까지 기다린다
    fn observe(
        seen: &Seen,
        act: impl FnOnce(),
        path: &str,
    ) -> Option<(VaultChangeKind, Option<bool>)> {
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
        assert_eq!(got, Some((VaultChangeKind::Created, Some(false))));
        let got = observe(&seen, || fs::write(&b, "b2").unwrap(), "b.md");
        assert_eq!(got, Some((VaultChangeKind::Modified, Some(false))));
        let got = observe(&seen, || fs::remove_file(&c).unwrap(), "c.md");
        assert_eq!(got, Some((VaultChangeKind::Removed, Some(false))));
        let got = observe(&seen, || fs::create_dir(&d).unwrap(), "d");
        assert_eq!(got, Some((VaultChangeKind::Created, Some(true))));
        let got = observe(&seen, || fs::remove_dir(&e).unwrap(), "e");
        assert_eq!(got, Some((VaultChangeKind::Removed, Some(true))));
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
        assert_eq!(got, Some((VaultChangeKind::Created, Some(false))));
        // 생성 뒤 삭제 → 알리지 않는다(구독자는 본 적 없는 파일)
        let t = dir.join("t.md");
        let got = observe(
            &seen,
            || {
                fs::write(&t, "1").unwrap();
                fs::remove_file(&t).unwrap();
            },
            "t.md",
        );
        assert_eq!(got, None);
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
        assert_eq!(got, Some((VaultChangeKind::Removed, Some(false))));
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
        assert_eq!(got, Some((VaultChangeKind::Modified, Some(false))));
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

    /// 같은 조작에 대한 `wiki:changed` 경로 묶음을 모아 돌려준다(묶음 순서·중복은 합친다)
    fn changed_paths(paths: &Paths, act: impl FnOnce()) -> BTreeSet<String> {
        paths.lock().unwrap().clear();
        act();
        thread::sleep(Duration::from_millis(1500));
        paths.lock().unwrap().iter().flatten().cloned().collect()
    }

    fn set(items: &[&str]) -> BTreeSet<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn changed_still_reports_a_path_created_then_removed_in_one_window() {
        // main 은 이 경로를 알렸다 — `wiki:changed` 는 종류 판정과 무관하게 그대로 알려야 한다
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().canonicalize().unwrap();
        let (_w, seen, paths) = watched_both(&dir);
        let t = dir.join("t.md");
        let got = changed_paths(&paths, || {
            fs::write(&t, "1").unwrap();
            fs::remove_file(&t).unwrap();
        });
        assert_eq!(got, set(&["t.md"]));
        // 구독자가 본 적 없는 파일이라 종류 알림에서는 빠진다
        assert!(
            seen.lock()
                .unwrap()
                .iter()
                .flatten()
                .all(|c| c.path != "t.md")
        );
    }

    #[test]
    fn changed_reports_the_same_paths_for_create_modify_delete() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().canonicalize().unwrap();
        fs::write(dir.join("b.md"), "b").unwrap();
        fs::write(dir.join("c.md"), "c").unwrap();
        let (_w, _seen, paths) = watched_both(&dir);
        thread::sleep(Duration::from_millis(1200));
        assert_eq!(
            changed_paths(&paths, || fs::write(dir.join("a.md"), "a").unwrap()),
            set(&["a.md"])
        );
        assert_eq!(
            changed_paths(&paths, || fs::write(dir.join("b.md"), "b2").unwrap()),
            set(&["b.md"])
        );
        assert_eq!(
            changed_paths(&paths, || fs::remove_file(dir.join("c.md")).unwrap()),
            set(&["c.md"])
        );
    }

    #[test]
    fn changed_is_sent_even_when_no_kind_survives() {
        // 만들고 지운 파일 하나뿐인 묶음 — 종류는 하나도 안 남지만 `wiki:changed` 는 나간다
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().canonicalize().unwrap();
        let (_w, seen, paths) = watched_both(&dir);
        paths.lock().unwrap().clear();
        let x = dir.join("x.md");
        fs::write(&x, "1").unwrap();
        fs::remove_file(&x).unwrap();
        thread::sleep(Duration::from_millis(1500));
        assert!(paths.lock().unwrap().iter().flatten().any(|p| p == "x.md"));
        assert!(
            seen.lock()
                .unwrap()
                .iter()
                .flatten()
                .all(|c| c.path != "x.md")
        );
    }

    #[test]
    fn create_remove_create_is_reported_as_created() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().canonicalize().unwrap();
        let (_w, seen) = watched(&dir);
        let n = dir.join("n.md");
        let got = observe(
            &seen,
            || {
                fs::write(&n, "1").unwrap();
                fs::remove_file(&n).unwrap();
                fs::write(&n, "2").unwrap();
            },
            "n.md",
        );
        assert_eq!(got, Some((VaultChangeKind::Created, Some(false))));
    }

    /// 측정용 — 감시 시작(훑기 포함)에 걸리는 시간을 찍는다. 평소엔 돌지 않는다(`--ignored`)
    #[test]
    #[ignore = "측정용"]
    fn measure_watch_start_scan_time() {
        for n in [1_000_usize, 10_000, 50_000] {
            let tmp = tempfile::tempdir().unwrap();
            let body = "x".repeat(1024);
            for i in 0..n {
                let d = tmp
                    .path()
                    .join(format!("a{}", i % 10))
                    .join(format!("b{}", (i / 10) % 10))
                    .join(format!("c{}", (i / 100) % 10));
                fs::create_dir_all(&d).unwrap();
                fs::write(d.join(format!("n{i}.md")), &body).unwrap();
            }
            let t = Instant::now();
            let known = snapshot(tmp.path());
            let scan = t.elapsed();
            let t = Instant::now();
            let w = watch_vault(
                tmp.path(),
                WatchOpts {
                    debounce: Duration::from_millis(300),
                    on_change: Box::new(|_| {}),
                    on_changes: Box::new(|_| {}),
                    on_error: Box::new(|| {}),
                    is_held: Box::new(|| false),
                },
            );
            let start = t.elapsed();
            drop(w);
            eprintln!(
                "MEASURE files={n} entries={} snapshot_ms={:.1} watch_vault_ms={:.1}",
                known.len(),
                scan.as_secs_f64() * 1e3,
                start.as_secs_f64() * 1e3
            );
        }
    }
}
