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

/// 바뀐 종류 — 이름 바꾸기·이동은 구별하지 않는다. 옛 경로는 removed, 새 경로는 created(이 볼트에 없던 이름)로 알린다.
/// macOS(FSEvents)는 옛 경로를 아예 안 알릴 때가 있다. 폴더를 옮기거나(휴지통으로 버리기 포함) 이름을 바꾸면 폴더 경로만 올 수 있다 —
/// 받는 쪽은 폴더의 removed·created 를 "그 아래 경로 전부"로 읽는다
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

/// 한 디바운스 창 안에서 한 경로에 대해 처음 본 것 — `known` 과 함께 창 시작 때 그 경로가 있었는가를 가늠하는 단서
#[derive(Debug, Clone, Copy)]
struct Win {
    first: Ev,
    /// 같은 창에서 Remove 도 봤나 — Create 로 시작해도 "지우고 다시 만듦"(있던 파일)과 "만들고 지우고 다시 만듦"을 가른다
    saw_remove: bool,
    /// 이벤트가 말해 준 폴더 여부 — 이름 바꾸기·`Any` 종류는 모른다(None)
    dir: Option<bool>,
}

/// 이 감시가 지금 있다고 보는 경로 — 감시 시작 때 훑은 경로(탄생 시각 None) + 이 감시가 settle 한 경로(읽은 탄생 시각).
/// 삭제된 경로의 폴더 여부를 기억하고, 탄생 시각으로 "같은 파일에 뒤늦게 붙는 Create 플래그"와 "같은 이름의 새 파일"을 가른다
#[derive(Debug, Clone, Copy)]
struct Known {
    birth: Option<SystemTime>,
    is_dir: bool,
}

/// 감시 시작 시각에서 이만큼 앞을 "감시 시작 뒤에 태어남"의 경계로 쓴다 — Windows·Linux 는 파일 탄생 시각이 `SystemTime::now()` 보다
/// 거칠어(NTFS 는 시스템 틱 약 15.6ms, Linux 는 coarse 시계) 감시 직후 만든 파일이 시작 시각보다 앞선 값으로 찍힐 수 있다.
/// 그곳의 Create 는 감시 뒤에 생긴 항목에만 온다(ReadDirectoryChangesW·inotify) — 감시 직전 파일을 오판할 일이 없다.
/// macOS 는 0 이다: APFS 탄생 시각은 나노초 단위라 여유가 필요 없고, FSEvents 는 감시 직전에 만든 파일의 뒤이은 수정에도
/// Create 플래그를 붙여 보내므로 여유를 두면 그 파일이 `created` 로 나간다
const BIRTH_SLACK: Duration = if cfg!(target_os = "macos") {
    Duration::ZERO
} else {
    Duration::from_millis(50)
};

/// 보내기 직전에 창 시작 때(`Win` + `known`)와 지금(디스크)을 비교해 종류를 정한다. `born_after` 는 감시 시작 시각 − `BIRTH_SLACK`.
///
/// | 지금 디스크 | 창의 첫 이벤트 | `known` | 종류 |
/// |---|---|---|---|
/// | 없음 | 무엇이든 | 있음 | removed |
/// | 없음 | Create | 없음 | 알리지 않음(만들고 지움 — 구독자는 본 적 없는 파일) |
/// | 없음 | Modify·Remove·Unknown | 없음 | removed |
/// | 있음 | Modify·Remove | 무엇이든 | modified |
/// | 있음 | Unknown(이름 바꾸기 등) | 있음 / 없음 | modified / created |
/// | 있음 | Create | 없음 | created — 탄생 시각과 무관(옮겨 온 파일·`cp -p`·압축 풀기도 이 볼트엔 새 경로) |
/// | 있음 | Create, 같은 창에 Remove 도 | 있음 | modified(지우고 다시 만듦) |
/// | 있음 | Create | 있음, 탄생 시각을 못 읽음 | modified |
/// | 있음 | Create | 훑은 항목, 탄생 < `born_after` | modified(감시 전 파일에 붙은 Create 플래그) |
/// | 있음 | Create | 훑은 항목, 탄생 ≥ `born_after` | created(훑는 동안 생겨 훑기에도 잡힌 파일) |
/// | 있음 | Create | settle 한 항목, 같은 탄생 / 다른 탄생 | modified / created(옛 파일이 신호 없이 떠나고 새 파일이 이름을 씀) |
///
/// 있으면 `known` 에 지금 탄생 시각으로 올리고, 없으면 그 경로와 그 아래 경로를 `known` 에서 뺀다 — 폴더째 옮기거나 버리면
/// 자식 경로의 신호가 안 와서, 남겨 두면 나중에 같은 이름으로 만든 옛 시각의 파일(`cp -p`)이 "훑은 항목"으로 보여 modified 가 된다.
/// 부르는 쪽은 자식을 부모보다 먼저 settle 한다 — 같은 창에 신호가 온 자식(`rm -rf`)이 부모에 먼저 지워지지 않게.
///
/// 알려진 한계(`wiki:changes` 만 — `wiki:changed` 는 영향 없다): (1) 훑는 동안 생겨 훑기에 잡힌 뒤
/// 지워진 파일은 구독자가 못 본 파일인데 `removed` 로 나간다, (2) 훑는 동안 생겨 훑기에 잡힌 파일을 지우고 다시 만들면 `modified` 로 나간다,
/// (3) 폴더째 옮겨 들어온 파일은 신호가 없어 `known` 에 없다 — macOS 에서 그 파일을 지우면 Create 플래그가 먼저 붙어 알리지 않을 수 있다,
/// (4) 삭제된 경로의 폴더 여부는 신호의 힌트에 기대어 틀릴 수 있다, (5) 탄생 시각을 못 읽는 파일 시스템에서는 훑는 동안 생긴 파일이
/// `modified` 로 나간다, (6) 감시 직전에 만든 파일이 훑기가 닿기 전에 지워지면 알리지 않는다, (7) 훑기는 감시 스레드가 첫 신호를 보기 전에
/// 끝까지 돈다 — 그동안 감시를 놓아도 스레드는 훑기를 마치고 끝나고, 볼트 폴더 삭제 알림도 훑기만큼 늦다,
/// (8) 대소문자를 가리지 않는 파일 시스템에서 대소문자만 바꾼 이름(`A.md`→`a.md`)은 옛 경로가 디스크에 있다고 읽혀 `removed` 가 아니라
/// `modified` 로 나가고, `known` 에 옛 이름이 남는다
fn settle(
    root: &Path,
    rel: &str,
    win: Win,
    known: &mut BTreeMap<String, Known>,
    born_after: SystemTime,
) -> Option<VaultChange> {
    let Some(m) = std::fs::symlink_metadata(root.join(rel)).ok() else {
        let remembered = known.remove(rel).map(|k| k.is_dir);
        let below = format!("{rel}/");
        let children: Vec<String> = known
            .range(below.clone()..)
            .map(|(k, _)| k)
            .take_while(|k| k.starts_with(&below))
            .cloned()
            .collect();
        for child in children {
            known.remove(&child);
        }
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
    let existed = match win.first {
        Ev::Modify | Ev::Remove => true,
        Ev::Unknown => known.contains_key(rel),
        Ev::Create => known.get(rel).is_some_and(|k| {
            win.saw_remove
                || match (k.birth, birth) {
                    (_, None) => true,
                    (None, Some(now)) => now < born_after,
                    (Some(seen), Some(now)) => seen == now,
                }
        }),
    };
    let kind = if existed {
        VaultChangeKind::Modified
    } else {
        VaultChangeKind::Created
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
/// "만들고 지움"으로 오인한다. 탄생 시각은 비워 둔다 — `settle` 이 지금 탄생 시각과 `born_after` 를 비교한다.
/// OS 감시를 건 뒤 감시 스레드에서 훑는다 — 훑는 동안 생긴 파일은 이벤트로도 오고 여기에도 잡힐 수 있는데,
/// `settle` 이 탄생 시각(감시 시작 뒤)으로 생성으로 가른다.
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
    // 감시를 걸기 전에 잰다 — 걸고 바로 만든 파일이 "감시 전에 태어난 파일"로 오인되지 않게.
    // 볼트 훑기는 감시를 건 뒤 감시 스레드에서 한다 — 부르는 쪽(보관함 잠금)을 붙잡지 않고, 그동안의 변경은 채널에 쌓인다
    let born_after = SystemTime::now() - BIRTH_SLACK;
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
        let mut known = snapshot(&root);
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
                    // 커밋은 어느 파일이 달라 보이는지 말해 주지 않는다 — 빈 묶음은 "전부 다시 보라".
                    // 커밋 창에서도 종류는 정한다 — 버리더라도 `known` 을 디스크에 맞춰야 그 창에서 생긴 파일의 뒤이은 수정·삭제가 맞다
                    let was_commit = committed;
                    // 자식을 부모보다 먼저(경로 역순) — `settle` 이 사라진 부모의 하위 항목을 잊기 전에 자식의 삭제를 정한다
                    let mut settled: Vec<VaultChange> = std::mem::take(&mut wins)
                        .into_iter()
                        .rev()
                        .filter_map(|(rel, win)| settle(&root, &rel, win, &mut known, born_after))
                        .collect();
                    settled.reverse();
                    let changes = if committed { Vec::new() } else { settled };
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

    use VaultChangeKind::{Created, Modified, Removed};

    /// `known` 의 한 항목 — 훑은 항목(탄생 시각 None)인지, settle 한 항목이면 지금 파일과 같은 탄생 시각인지
    #[derive(Clone, Copy)]
    enum Entry {
        Absent,
        Scanned,
        SameBirth,
        OtherBirth,
    }

    /// `settle` 표의 한 줄을 돌린다 — `exists` 면 파일을 만들고, `born_after` 는 파일 탄생 시각보다 `late` 면 뒤, 아니면 앞
    fn row(
        exists: bool,
        first: Ev,
        saw_remove: bool,
        entry: Entry,
        late: bool,
    ) -> Option<VaultChangeKind> {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("a.md");
        if exists {
            fs::write(&path, "a").unwrap();
        }
        let birth = fs::metadata(&path).ok().and_then(|m| m.created().ok());
        let other = SystemTime::UNIX_EPOCH;
        let mut known = BTreeMap::new();
        let birth_of = match entry {
            Entry::Absent => None,
            Entry::Scanned => Some(None),
            Entry::SameBirth => Some(birth),
            Entry::OtherBirth => Some(Some(other)),
        };
        if let Some(b) = birth_of {
            known.insert(
                "a.md".to_string(),
                Known {
                    birth: b,
                    is_dir: false,
                },
            );
        }
        let now = SystemTime::now();
        let born_after = if late {
            now + Duration::from_secs(60)
        } else {
            other + Duration::from_secs(1)
        };
        let win = Win {
            first,
            saw_remove,
            dir: None,
        };
        settle(tmp.path(), "a.md", win, &mut known, born_after).map(|c| c.kind)
    }

    #[test]
    fn settle_follows_its_table_row_by_row() {
        use Entry::*;
        // 없음
        assert_eq!(row(false, Ev::Create, false, Scanned, false), Some(Removed));
        assert_eq!(
            row(false, Ev::Modify, false, SameBirth, false),
            Some(Removed)
        );
        assert_eq!(row(false, Ev::Create, false, Absent, false), None);
        assert_eq!(row(false, Ev::Modify, false, Absent, false), Some(Removed));
        assert_eq!(row(false, Ev::Remove, false, Absent, false), Some(Removed));
        assert_eq!(row(false, Ev::Unknown, false, Absent, false), Some(Removed));
        // 있음 — Modify·Remove 로 시작
        assert_eq!(row(true, Ev::Modify, false, Absent, false), Some(Modified));
        assert_eq!(row(true, Ev::Remove, false, Absent, false), Some(Modified));
        // Unknown(이름 바꾸기 등)
        assert_eq!(
            row(true, Ev::Unknown, false, Scanned, false),
            Some(Modified)
        );
        assert_eq!(row(true, Ev::Unknown, false, Absent, false), Some(Created));
        // Create — 모르는 경로는 탄생 시각과 무관하게 생성
        assert_eq!(row(true, Ev::Create, false, Absent, false), Some(Created));
        assert_eq!(row(true, Ev::Create, false, Absent, true), Some(Created));
        // 지우고 다시 만듦
        assert_eq!(
            row(true, Ev::Create, true, OtherBirth, false),
            Some(Modified)
        );
        assert_eq!(row(true, Ev::Create, true, Scanned, false), Some(Modified));
        // 훑은 항목: 감시 전 태어남 = 수정, 감시 뒤 태어남 = 생성
        assert_eq!(row(true, Ev::Create, false, Scanned, true), Some(Modified));
        assert_eq!(row(true, Ev::Create, false, Scanned, false), Some(Created));
        // settle 한 항목: 같은 탄생 = 수정, 다른 탄생 = 생성
        assert_eq!(
            row(true, Ev::Create, false, SameBirth, false),
            Some(Modified)
        );
        assert_eq!(
            row(true, Ev::Create, false, OtherBirth, false),
            Some(Created)
        );
        // 탄생 시각을 못 읽는 줄은 이 시험 기계에서 만들 수 없다(APFS·NTFS 는 늘 읽힌다)
    }

    #[test]
    fn settle_keeps_known_in_step_with_the_disk() {
        let tmp = tempfile::tempdir().unwrap();
        let epoch = SystemTime::UNIX_EPOCH;
        let win = |first| Win {
            first,
            saw_remove: false,
            dir: None,
        };
        let mut known = BTreeMap::new();
        fs::write(tmp.path().join("a.md"), "a").unwrap();
        fs::create_dir(tmp.path().join("e")).unwrap();
        // 있으면 오르고(폴더 여부와 함께), 같은 파일에 다시 붙은 Create 플래그는 수정이다
        let c = settle(tmp.path(), "a.md", win(Ev::Create), &mut known, epoch).unwrap();
        assert_eq!((c.kind, c.is_dir), (Created, Some(false)));
        let c = settle(tmp.path(), "a.md", win(Ev::Create), &mut known, epoch).unwrap();
        assert_eq!(c.kind, Modified);
        let c = settle(tmp.path(), "e", win(Ev::Create), &mut known, epoch).unwrap();
        assert_eq!(c.is_dir, Some(true));
        // 없으면 빠지고, 삭제의 폴더 여부는 기억한 값이다
        fs::remove_dir(tmp.path().join("e")).unwrap();
        let c = settle(tmp.path(), "e", win(Ev::Unknown), &mut known, epoch).unwrap();
        assert_eq!((c.kind, c.is_dir), (Removed, Some(true)));
        assert!(!known.contains_key("e"));
        // 사라진 폴더 아래 경로는 함께 잊는다 — 이름이 비슷한 옆 경로는 남긴다
        let scanned = Known {
            birth: None,
            is_dir: false,
        };
        let mut known: BTreeMap<String, Known> = ["d", "d/x.md", "d/e/y.md", "d.md", "dz"]
            .into_iter()
            .map(|k| (k.to_string(), scanned))
            .collect();
        let gone = settle(tmp.path(), "d", win(Ev::Unknown), &mut known, epoch).unwrap();
        assert_eq!(gone.kind, Removed);
        assert_eq!(
            known.keys().map(String::as_str).collect::<Vec<_>>(),
            ["d.md", "dz"]
        );
    }
}
