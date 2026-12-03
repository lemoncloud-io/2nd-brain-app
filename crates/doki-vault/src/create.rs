//! 새 보관함 만들기·이미 쓰던 폴더를 보관함으로 쓰기·첫 질문 답 옮기기
//! (Electron 판 `vault-service.ts` createVault·newVaultDir, `vault-templates.ts`, `adopt-vault.ts`, `purpose.ts` writePurpose).
//! 보관함으로 쓰기는 있는 파일을 한 글자도 바꾸지 않는다 — 뼈대는 없는 이름만 더하고(`create_new` 로 열어 경합에도 덮지 않는다),
//! `.gitignore` 는 빠진 줄만 끝에 덧붙이고, 남의 git 기록 위에는 앱이 더한 경로만 커밋한다.
//! ui-hangul-ignore: 개발자 주석 · 새 보관함에 쓰는 씨앗 본문(볼트 데이터)

use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};

use doki_git::{APP_EMAIL, APP_NAME, Git};
use serde::Serialize;
use specta::Type;

use crate::{DEFAULT_PURPOSE, PURPOSE_REL, VaultKind, ensure_purpose, open_vault, vault_kind_of};

/// 고른 폴더가 비어 있지 않으면 그 안에 만드는 새 보관함 폴더 이름(겹치면 `-2`…)
pub const NEW_VAULT_NAME: &str = "Doki";

/// 뼈대에서 `.gitkeep` 으로만 유지되는 빈 필수 폴더 — 번들이 `.gitkeep` 을 빼도 다시 만든다
const KEEP_DIRS: &[&str] = &["raw", "Clippings", "outputs/runs", "wiki/topics"];

/// 뼈대 INDEX.md·TOPIC_MAP.md 의 빈 토픽 자리표시 — 템플릿은 이 줄만 링크 목록으로 바꾼다
const NO_TOPICS: &str = "_No topics yet._";

/// 노트로 보지 않는 맨 위 폴더 — 양식·이미 대기 중인 것·원본 보관·앱 산출물
const NOT_NOTES: &[&str] = &["templates", "Clippings", "raw", "outputs", "node_modules"];
/// 맨 위 규칙 파일은 노트가 아니다(다른 도구가 둔 AGENTS.md·CLAUDE.md 포함)
const RULE_FILES: &[&str] = &["VAULT_RULES.md", "AGENTS.md", "CLAUDE.md", "README.md"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TemplateTopic {
    /// `wiki/topics/<slug>.md` — VAULT_RULES: 영어 kebab-case 파일명
    pub slug: &'static str,
    pub title: &'static str,
    /// 토픽 페이지 첫 문단이자 INDEX·TOPIC_MAP 한 줄 설명 — 본문 산문은 한국어
    pub description: &'static str,
}

/// 새 보관함 시작 템플릿 — 이름·설명은 화면 사전(`vaultTemplates`), 여기는 볼트에 쓰는 토픽만.
/// `src/shared/vault-templates.ts` 와 같은 표다(`tests/fixtures/vault-templates.json` 을 양쪽 테스트가 본다)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VaultTemplate {
    pub id: &'static str,
    pub topics: &'static [TemplateTopic],
}

const fn topic(
    slug: &'static str,
    title: &'static str,
    description: &'static str,
) -> TemplateTopic {
    TemplateTopic {
        slug,
        title,
        description,
    }
}

pub const VAULT_TEMPLATES: &[VaultTemplate] = &[
    VaultTemplate {
        id: "research",
        topics: &[
            topic(
                "research-questions",
                "Research Questions",
                "지금 답을 찾고 있는 질문",
            ),
            topic("methods", "Methods", "조사·실험에 쓰는 방법과 도구"),
            topic("findings", "Findings", "자료에서 확인한 결과와 결론"),
        ],
    },
    VaultTemplate {
        id: "reading",
        topics: &[
            topic("books", "Books", "읽었거나 읽는 중인 책"),
            topic("themes", "Themes", "여러 책에 걸쳐 반복되는 주제"),
            topic("quotes", "Quotes", "다시 볼 만한 인용과 메모"),
        ],
    },
    VaultTemplate {
        id: "work",
        topics: &[
            topic("projects", "Projects", "진행 중이거나 끝난 프로젝트"),
            topic("meetings", "Meetings", "회의 기록과 후속 조치"),
            topic("decisions", "Decisions", "내린 결정과 그 이유"),
        ],
    },
];

pub fn find_vault_template(id: &str) -> Option<&'static VaultTemplate> {
    VAULT_TEMPLATES.iter().find(|t| t.id == id)
}

/// 만들기·보관함으로 쓰기가 안 된 이유 — 문구는 화면이 사전으로 만든다
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "kebab-case", tag = "kind")]
pub enum SetupFailure {
    /// 고른 폴더가 없다
    NoFolder,
    /// 새 보관함은 빈 폴더에만
    EmptyOnly,
    /// 앱에 실린 뼈대를 찾지 못했다
    NoSkeleton {
        path: String,
    },
    UnknownTemplate {
        name: String,
    },
    /// 뼈대에 템플릿이 고칠 파일이 없다
    TemplateNoFile {
        path: String,
    },
    /// 뼈대 파일에 토픽 자리표시가 없다
    TemplateNoPlaceholder {
        path: String,
    },
    /// 뼈대 복사·git 이 실패했다 — 폴더는 처음처럼 비웠다
    SeedFailed,
    /// 이미 뼈대 보관함이다
    AlreadyVault,
    /// 보관함으로 쓰다 실패했다 — 더한 것은 지웠다
    AdoptFailed,
}

fn is_empty_dir(dir: &Path) -> bool {
    fs::read_dir(dir).is_ok_and(|mut entries| entries.next().is_none())
}

/// 고른 폴더가 비었으면 그대로, 아니면 그 안에 `Doki`(`-2`…) 폴더를 만든다 — 비개발자는 문서 폴더 같은 곳을 고른다.
/// `inside` = 고른 곳이 아니라 둘 곳이다(첫 실행의 문서 폴더) — 비어 있어도 그 폴더 자체를 보관함으로 삼지 않는다
pub fn new_vault_dir(picked: &Path, inside: bool) -> io::Result<PathBuf> {
    if !inside && is_empty_dir(picked) {
        return Ok(picked.to_path_buf());
    }
    for n in 1u32.. {
        let name = if n == 1 {
            NEW_VAULT_NAME.to_string()
        } else {
            format!("{NEW_VAULT_NAME}-{n}")
        };
        let candidate = picked.join(name);
        match fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
                if is_empty_dir(&candidate) {
                    return Ok(candidate);
                }
            }
            Err(err) => return Err(err),
        }
    }
    Err(io::Error::other("no free vault folder name"))
}

/// 뼈대의 파일 — 뼈대 상대 경로(`/` 구분), 이름 순
fn skeleton_files(skeleton: &Path) -> io::Result<Vec<String>> {
    fn walk(root: &Path, at: &Path, out: &mut Vec<String>) -> io::Result<()> {
        for entry in fs::read_dir(at)? {
            let entry = entry?;
            let path = entry.path();
            if entry.file_type()?.is_dir() {
                walk(root, &path, out)?;
            } else if let Some(rel) = posix_rel(root, &path) {
                out.push(rel);
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(skeleton, skeleton, &mut out)?;
    out.sort();
    Ok(out)
}

fn posix_rel(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    let parts: Vec<String> = rel
        .components()
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    Some(parts.join("/"))
}

fn join_rel(root: &Path, rel: &str) -> PathBuf {
    rel.split('/')
        .fold(root.to_path_buf(), |at, part| at.join(part))
}

fn placeholder_files(dir: &Path) -> [PathBuf; 2] {
    [
        dir.join("wiki").join("INDEX.md"),
        dir.join("wiki").join("TOPIC_MAP.md"),
    ]
}

/// 템플릿을 얹을 수 있는 뼈대인지 — 복사 전에 확인해 폴더가 반쯤 쓰인 채 남지 않게 한다
pub fn template_skeleton_problem(skeleton: &Path) -> Option<SetupFailure> {
    for file in placeholder_files(skeleton) {
        let path = file.to_string_lossy().into_owned();
        let Ok(text) = fs::read_to_string(&file) else {
            return Some(SetupFailure::TemplateNoFile { path });
        };
        if !text.contains(NO_TOPICS) {
            return Some(SetupFailure::TemplateNoPlaceholder { path });
        }
    }
    None
}

// ui-hangul-ignore: 새 보관함에 쓰는 씨앗 본문 — 볼트 데이터
fn topic_page(t: &TemplateTopic) -> String {
    format!(
        "---\ntype: topic\nup:\n---\n\n# {}\n\n{}\n\n## Related Notes\n\n_아직 연결된 글이 없다._\n",
        t.title, t.description
    )
}

/// 토픽 페이지를 쓰고 INDEX·TOPIC_MAP 자리표시를 링크 목록으로 — 빈 토픽이면 자리표시가 정답이다
pub fn apply_vault_template(vault: &Path, template: &VaultTemplate) -> io::Result<()> {
    if template.topics.is_empty() {
        return Ok(());
    }
    // 두 파일을 쓰기 전에 먼저 본다 — 하나라도 없으면 첫 파일만 바뀐 채 남지 않는다
    let targets = placeholder_files(vault);
    let mut texts = Vec::with_capacity(targets.len());
    for file in &targets {
        let text = fs::read_to_string(file)?;
        if !text.contains(NO_TOPICS) {
            return Err(io::Error::other(format!(
                "skeleton has no topic placeholder: {}",
                file.display()
            )));
        }
        texts.push(text);
    }
    let topics = vault.join("wiki").join("topics");
    fs::create_dir_all(&topics)?;
    for t in template.topics {
        fs::write(topics.join(format!("{}.md", t.slug)), topic_page(t))?;
    }
    let list = template
        .topics
        .iter()
        .map(|t| format!("- [[topics/{}]] — {}", t.slug, t.description))
        .collect::<Vec<_>>()
        .join("\n");
    for (file, text) in targets.iter().zip(texts) {
        fs::write(file, text.replacen(NO_TOPICS, &list, 1))?;
    }
    Ok(())
}

fn copy_tree(from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// 개인 노트 자리 `private/` 는 커밋·공유되지 않아야 한다 — 번들이 점 파일(`.gitignore`)을 빼도 새 보관함이 무시하게 한다
fn ensure_private_ignored(dir: &Path) -> io::Result<()> {
    let path = dir.join(".gitignore");
    let have = fs::read_to_string(&path).unwrap_or_default();
    if have.lines().any(|l| l.trim() == "private/") {
        return Ok(());
    }
    let lead = if have.is_empty() || have.ends_with('\n') {
        ""
    } else {
        "\n"
    };
    fs::write(&path, format!("{have}{lead}private/\n"))
}

fn keep_dirs(dir: &Path) -> io::Result<()> {
    for keep in KEEP_DIRS {
        let at = join_rel(dir, keep);
        fs::create_dir_all(&at)?;
        let marker = at.join(".gitkeep");
        if !marker.exists() {
            fs::write(marker, "")?;
        }
    }
    Ok(())
}

type Failure = Box<dyn std::error::Error>;

fn seed_vault(
    git: &Git,
    dir: &Path,
    skeleton: &Path,
    template: Option<&VaultTemplate>,
) -> Result<(), Failure> {
    copy_tree(skeleton, dir)?;
    keep_dirs(dir)?;
    ensure_private_ignored(dir)?;
    // 방향성 문서 — 뼈대에 없어도 첫 커밋에 들어가게
    ensure_purpose(dir)?;
    if let Some(template) = template {
        apply_vault_template(dir, template)?;
    }
    git.run(dir, &["init", "-q", "-b", "main"])?;
    git.run(dir, &["add", "-A"])?;
    let identity = git.identity();
    let mut commit: Vec<&str> = identity.iter().map(String::as_str).collect();
    commit.extend(["commit", "-q", "-m", "chore: create vault"]);
    git.run(dir, &commit)?;
    // 사용자 전역 이름보다 앱 기본값 — 위키화 에이전트의 커밋이 이 이름을 쓴다
    git.run(dir, &["config", "user.name", APP_NAME])?;
    git.run(dir, &["config", "user.email", APP_EMAIL])?;
    Ok(())
}

/// 빈 폴더에 뼈대 복사 → (템플릿 토픽) → `git init -b main` → 첫 커밋.
/// 모르는 템플릿·자리표시 없는 뼈대는 쓰기 전에 거절하고, 중간에 실패하면 폴더를 처음처럼 비운다
pub fn create_vault(
    git: &Git,
    dir: &Path,
    skeleton: &Path,
    template: Option<&str>,
) -> Result<(), SetupFailure> {
    if !dir.is_dir() {
        return Err(SetupFailure::NoFolder);
    }
    if !is_empty_dir(dir) {
        return Err(SetupFailure::EmptyOnly);
    }
    if !skeleton.is_dir() {
        return Err(SetupFailure::NoSkeleton {
            path: skeleton.to_string_lossy().into_owned(),
        });
    }
    let template = match template {
        None => None,
        Some(id) => Some(
            find_vault_template(id).ok_or_else(|| SetupFailure::UnknownTemplate {
                name: id.to_string(),
            })?,
        ),
    };
    if template.is_some()
        && let Some(problem) = template_skeleton_problem(skeleton)
    {
        return Err(problem);
    }
    if let Err(err) = seed_vault(git, dir, skeleton, template) {
        eprintln!(
            "[doki-vault] vault creation failed in {}: {err}",
            dir.display()
        );
        // 반쯤 만든 보관함을 남기면 "빈 폴더만" 규칙에 걸려 같은 폴더로 다시 못 만든다
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                let gone = if entry.file_type().is_ok_and(|t| t.is_dir()) {
                    fs::remove_dir_all(&path)
                } else {
                    fs::remove_file(&path)
                };
                if let Err(err) = gone {
                    eprintln!("[doki-vault] could not clear {}: {err}", path.display());
                }
            }
        }
        return Err(SetupFailure::SeedFailed);
    }
    Ok(())
}

// ui-hangul-ignore: 씨앗 본문의 자리표시 줄을 알아보는 값
const GOAL_PLACEHOLDER: &str = "- (이 보관함으로 무엇을 이루고 싶은지 한 줄로 적어 주세요)";

/// 첫 질문 답을 purpose.md 목표에 적고 그 파일만 커밋한다. 사람이 이미 고친 purpose.md 는 덮지 않는다.
/// 옮길 것이 끝났으면 true, 쓰거나 커밋하지 못했으면 false(파일은 원래대로 — 다음 열기에서 다시 옮긴다)
pub fn write_purpose(git: &Git, vault: &Path, answer: &str) -> bool {
    let goal = answer.split_whitespace().collect::<Vec<_>>().join(" ");
    if goal.is_empty() {
        return true;
    }
    let file = vault.join(PURPOSE_REL);
    let before = fs::read_to_string(&file).ok();
    if before
        .as_deref()
        .is_some_and(|text| text != DEFAULT_PURPOSE)
    {
        return true;
    }
    let written = (|| -> Result<(), Failure> {
        fs::write(
            &file,
            DEFAULT_PURPOSE.replacen(GOAL_PLACEHOLDER, &format!("- {goal}"), 1),
        )?;
        git.run(vault, &["add", "--", PURPOSE_REL])?;
        let identity = git.identity();
        let mut commit: Vec<&str> = identity.iter().map(String::as_str).collect();
        commit.extend([
            "commit",
            "-q",
            "-m",
            "chore: set vault purpose",
            "--",
            PURPOSE_REL,
        ]);
        git.run(vault, &commit)?;
        Ok(())
    })();
    match written {
        Ok(()) => true,
        Err(err) => {
            eprintln!(
                "[doki-vault] could not write the first answer to purpose.md in {}: {err}",
                vault.display()
            );
            // 되돌리기는 최선이다 — git 저장소가 아니면 reset 이 실패하고, 파일은 이미 원래대로다
            let _ = match &before {
                None => fs::remove_file(&file),
                Some(text) => fs::write(&file, text),
            };
            let _ = git.run(vault, &["reset", "-q", "--", PURPOSE_REL]);
            false
        }
    }
}

/// 대기함에 사본으로 넣을 노트 — 보관함 상대 경로(`/`), 숨김 폴더(`.obsidian`·`.git`)·심링크는 뺀다
pub fn adoptable_notes(dir: &Path) -> io::Result<Vec<String>> {
    fn walk(root: &Path, at: &Path, depth: usize, out: &mut Vec<String>) -> io::Result<()> {
        for entry in fs::read_dir(at)? {
            let entry = entry?;
            let name = entry.file_name().to_string_lossy().into_owned();
            if name.starts_with('.') || (depth == 0 && NOT_NOTES.contains(&name.as_str())) {
                continue;
            }
            let kind = entry.file_type()?;
            let path = entry.path();
            if kind.is_dir() {
                walk(root, &path, depth + 1, out)?;
            } else if kind.is_file()
                && name.ends_with(".md")
                && let Some(rel) = posix_rel(root, &path)
            {
                out.push(rel);
            }
        }
        Ok(())
    }
    let mut out = Vec::new();
    walk(dir, dir, 0, &mut out)?;
    out.retain(|rel| !RULE_FILES.contains(&rel.as_str()));
    out.sort();
    Ok(out)
}

/// 보관함으로 쓰기 전 미리보기 — 뼈대 중 더할 이름·그 사람 것이라 둘 이름·대기함에 들어갈 노트 수
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct AdoptPreview {
    pub add: Vec<String>,
    pub kept: Vec<String>,
    pub notes: u32,
}

/// 파일을 하나도 쓰지 않는다. 폴더·뼈대가 없거나 이미 보관함이면 None
pub fn adopt_preview(dir: &Path, skeleton: &Path) -> Option<AdoptPreview> {
    if !dir.is_dir() || !skeleton.is_dir() {
        return None;
    }
    // 순수 판정으로 — open_vault 는 Clippings 를 만들 수 있다
    if vault_kind_of(dir) == Some(VaultKind::Full) {
        return None;
    }
    let read = (|| -> io::Result<AdoptPreview> {
        let (mut add, mut kept) = (Vec::new(), Vec::new());
        for rel in skeleton_files(skeleton)? {
            if join_rel(dir, &rel).exists() {
                kept.push(rel);
            } else {
                add.push(rel);
            }
        }
        let notes = u32::try_from(adoptable_notes(dir)?.len()).unwrap_or(u32::MAX);
        Ok(AdoptPreview { add, kept, notes })
    })();
    read.map_err(|err| {
        eprintln!(
            "[doki-vault] adopt preview failed in {}: {err}",
            dir.display()
        )
    })
    .ok()
}

/// 이름이 겹치면 `note-1.md` 처럼 비켜 가며 빈 파일을 잡는다(`create_new` — 경합에도 남의 파일을 덮지 않는다)
pub fn claim_unique_path(dir: &Path, name: &str) -> io::Result<(PathBuf, File)> {
    let (stem, ext) = match name.strip_suffix(".md") {
        Some(stem) => (stem, ".md"),
        None => (name, ""),
    };
    for n in 0u32.. {
        let candidate = if n == 0 {
            dir.join(name)
        } else {
            dir.join(format!("{stem}-{n}{ext}"))
        };
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&candidate)
        {
            Ok(file) => return Ok((candidate, file)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {}
            Err(err) => return Err(err),
        }
    }
    Err(io::Error::other("no free file name"))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct Adopted {
    /// 대기함에 사본을 넣은 노트 수
    pub queued: u32,
    /// 뼈대와 이름이 같아 그 사람 것을 둔 파일
    pub kept: Vec<String>,
}

/// 이번에 더한 것 — 실패하면 이것만 되돌린다
#[derive(Default)]
struct Added {
    files: Vec<String>,
    dirs: Vec<PathBuf>,
    gitignore: Option<String>,
}

impl Added {
    fn ensure_dir(&mut self, root: &Path, rel: &str) -> io::Result<()> {
        let mut at = root.to_path_buf();
        for part in rel.split('/').filter(|p| !p.is_empty() && *p != ".") {
            at.push(part);
            if at.exists() {
                continue;
            }
            fs::create_dir(&at)?;
            self.dirs.push(at.clone());
        }
        Ok(())
    }

    fn roll_back(self, git: &Git, dir: &Path, had_git: bool) {
        // 남의 기록 위에서 add 뒤 commit 이 실패했으면(병합 중 등) 스테이지에 올린 것도 내린다
        if had_git {
            let mut reset = vec!["--literal-pathspecs", "reset", "-q", "--"];
            reset.extend(self.files.iter().map(String::as_str));
            if self.gitignore.is_some() {
                reset.push(".gitignore");
            }
            if reset.len() > 4
                && let Err(err) = git.run(dir, &reset)
            {
                eprintln!(
                    "[doki-vault] could not unstage adopted files in {}: {err}",
                    dir.display()
                );
            }
        }
        for rel in &self.files {
            let _ = fs::remove_file(join_rel(dir, rel));
        }
        for made in self.dirs.iter().rev() {
            let _ = fs::remove_dir_all(made);
        }
        if let Some(text) = &self.gitignore {
            let _ = fs::write(dir.join(".gitignore"), text);
        }
        if !had_git {
            let _ = fs::remove_dir_all(dir.join(".git"));
        }
    }
}

/// 뼈대 파일 하나를 없는 이름에만 — 그 사이 생긴 파일도 덮지 않는다. 자리를 잡자마자 `added` 에 올린다(쓰다 실패해도 지운다)
fn copy_new(from: &Path, to: &Path, rel: &str, added: &mut Added) -> io::Result<bool> {
    let mut out = match OpenOptions::new().write(true).create_new(true).open(to) {
        Ok(out) => out,
        Err(err) if err.kind() == io::ErrorKind::AlreadyExists => return Ok(false),
        Err(err) => return Err(err),
    };
    added.files.push(rel.to_string());
    out.write_all(&fs::read(from)?)?;
    Ok(true)
}

fn adopt_into(
    git: &Git,
    dir: &Path,
    skeleton: &Path,
    notes: &[String],
    had_git: bool,
    added: &mut Added,
    kept: &mut Vec<String>,
) -> Result<(), Failure> {
    for rel in skeleton_files(skeleton)? {
        let target = join_rel(dir, &rel);
        if rel == ".gitignore" && target.exists() {
            let have = fs::read_to_string(&target)?;
            let lines: std::collections::HashSet<&str> = have.split('\n').map(str::trim).collect();
            let wanted = fs::read_to_string(join_rel(skeleton, &rel))?;
            let add: Vec<&str> = wanted
                .split('\n')
                .filter(|line| !line.trim().is_empty() && !lines.contains(line.trim()))
                .collect();
            if !add.is_empty() {
                added.gitignore = Some(have.clone());
                let lead = if have.is_empty() || have.ends_with('\n') {
                    ""
                } else {
                    "\n"
                };
                let mut file = OpenOptions::new().append(true).open(&target)?;
                writeln!(file, "{lead}{}", add.join("\n"))?;
            }
            continue;
        }
        if let Some((parent, _)) = rel.rsplit_once('/') {
            added.ensure_dir(dir, parent)?;
        }
        if !copy_new(&join_rel(skeleton, &rel), &target, &rel, added)? {
            kept.push(rel);
        }
    }
    for keep in KEEP_DIRS {
        if join_rel(dir, keep).exists() {
            continue;
        }
        added.ensure_dir(dir, keep)?;
        let marker = format!("{keep}/.gitkeep");
        fs::write(join_rel(dir, &marker), "")?;
        added.files.push(marker);
    }
    // 방향성 문서 — 뼈대에 없으므로 따로. 있는 파일은 건드리지 않는다
    if ensure_purpose(dir)? {
        added.files.push(PURPOSE_REL.to_string());
    }
    // 노트 사본을 대기함으로 — 이름이 겹치면 note-1.md 처럼 비켜 간다
    let clippings = dir.join("Clippings");
    for rel in notes {
        let name = rel.rsplit('/').next().unwrap_or(rel);
        let (dest, mut file) = claim_unique_path(&clippings, name)?;
        if let Some(dest_rel) = posix_rel(dir, &dest) {
            added.files.push(dest_rel);
        }
        file.write_all(&fs::read(join_rel(dir, rel))?)?;
    }

    let identity = git.identity();
    if had_git {
        // 그 사람의 git 기록 — 앱이 더한 것만 담는다. 스테이지해 둔 다른 변경은 섞지 않는다
        let mut paths: Vec<&str> = added.files.iter().map(String::as_str).collect();
        if added.gitignore.is_some() {
            paths.push(".gitignore");
        }
        // 더한 것이 없으면 커밋하지 않는다 — 경로 없는 commit 은 그 사람이 스테이지한 것을 통째 담는다
        if paths.is_empty() {
            return Ok(());
        }
        let mut add = vec!["--literal-pathspecs", "add", "--"];
        add.extend(&paths);
        git.run(dir, &add)?;
        let mut commit = vec!["--literal-pathspecs"];
        commit.extend(identity.iter().map(String::as_str));
        commit.extend(["commit", "-q", "-m", "chore: adopt vault", "--"]);
        commit.extend(&paths);
        git.run(dir, &commit)?;
    } else {
        git.run(dir, &["init", "-q", "-b", "main"])?;
        git.run(dir, &["config", "user.name", APP_NAME])?;
        git.run(dir, &["config", "user.email", APP_EMAIL])?;
        git.run(dir, &["add", "-A"])?;
        let mut commit: Vec<&str> = identity.iter().map(String::as_str).collect();
        commit.extend(["commit", "-q", "-m", "chore: adopt vault"]);
        git.run(dir, &commit)?;
    }
    Ok(())
}

/// 폴더를 보관함으로 삼는다 — 있는 파일은 건드리지 않고 뼈대 중 없는 것만 더하고, 노트 사본을 대기함(Clippings)에 넣는다.
/// git 이 없으면 새로 시작하고, 있으면 그 기록 위에 앱이 더한 것만 커밋한다. 실패하면 이번에 더한 것만 지운다
pub fn adopt_vault(git: &Git, dir: &Path, skeleton: &Path) -> Result<Adopted, SetupFailure> {
    if !dir.is_dir() {
        return Err(SetupFailure::NoFolder);
    }
    if open_vault(dir) == Ok(VaultKind::Full) {
        return Err(SetupFailure::AlreadyVault);
    }
    if !skeleton.is_dir() {
        return Err(SetupFailure::NoSkeleton {
            path: skeleton.to_string_lossy().into_owned(),
        });
    }
    let notes = adoptable_notes(dir).map_err(|err| {
        eprintln!(
            "[doki-vault] could not list notes in {}: {err}",
            dir.display()
        );
        SetupFailure::AdoptFailed
    })?;
    let had_git = dir.join(".git").exists();
    let mut added = Added::default();
    let mut kept = Vec::new();
    if let Err(err) = adopt_into(git, dir, skeleton, &notes, had_git, &mut added, &mut kept) {
        eprintln!(
            "[doki-vault] adopting {} as a vault failed: {err}",
            dir.display()
        );
        added.roll_back(git, dir, had_git);
        return Err(SetupFailure::AdoptFailed);
    }
    Ok(Adopted {
        queued: u32::try_from(notes.len()).unwrap_or(u32::MAX),
        kept,
    })
}
