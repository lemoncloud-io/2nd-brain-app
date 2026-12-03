//! 위키화 준비(결정론, Electron 판 `prepare.ts`) — 작업 브랜치 → 클리핑 읽기 → 파일명 정규화 → URL 중복 검사 →
//! raw/ 이동 → 시작 커밋. 내용은 손대지 않는다(이동만). 되감기는 그 역연산 — 페이지가 커밋되기 전의 작업 브랜치를 지우고
//! 자료를 대기함으로 돌려놓는다. ui-hangul-ignore: 개발자 주석·볼트에 남는 커밋 문구

use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::Write;
use std::path::Path;

use doki_git::Git;
use doki_vault::{claim_unique_path, default_branch_of, is_work_branch, sha256_hex};
use doki_wiki::load_yaml;
use yaml_rust2::Yaml;

use crate::raw_name::normalize_raw_name;
use crate::work_branch::{git_out, pending_clippings, prepare_ingest};
use crate::{Fallible, IngestFailure, Oops};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PreparedClipping {
    /// Clippings/ 원 이름
    pub clipping_name: String,
    /// raw/ 정규화 이름
    pub raw_name: String,
    pub title: String,
    pub source: Option<String>,
    /// source URL 이 이미 있던 raw 이름 — 있으면 기존 노트 갱신 경로
    pub duplicate_of: Option<String>,
    /// duplicate_of 를 sources 에 인용하는 wiki rel — 갱신 대상
    pub update_targets: Vec<String>,
    /// 원문 본문(속성 블록 제외) — 초안 재료
    pub body: String,
    /// 클리핑 전문 sha256
    pub sha: String,
    /// raw/ 에 같은 내용이 이미 있으면 AI 호출을 건너뛴다(raw 이동·이력은 그대로)
    pub skip_draft: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prepared {
    pub branch: String,
    pub default_branch: String,
    pub head: String,
    pub author_slug: String,
    pub date: String,
    pub clippings: Vec<PreparedClipping>,
}

fn slugify(name: &str) -> String {
    let lowered = name.to_lowercase();
    let mut out = String::new();
    let mut in_gap = false;
    for c in lowered.chars() {
        if c == ' ' || c == '_' {
            if !in_gap {
                out.push('-');
            }
            in_gap = true;
            continue;
        }
        in_gap = false;
        if c.is_ascii_lowercase() || c.is_ascii_digit() || ('가'..='힣').contains(&c) || c == '-'
        {
            out.push(c);
        }
    }
    if out.is_empty() { "note".into() } else { out }
}

/// 실행 기록 작성자 — git user.name, 없으면 이 컴퓨터 사용자 이름
fn author_of(git: &Git, vault: &Path) -> String {
    if let Ok(name) = git_out(git, vault, &["config", "user.name"])
        && !name.is_empty()
    {
        return slugify(&name);
    }
    let user = std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap_or_default();
    slugify(if user.is_empty() { "note" } else { &user })
}

/// 맨 위 `---\n … \n---` 의 YAML — 맵이 아니거나 깨졌으면 None
pub(crate) fn frontmatter_yaml(text: &str) -> Option<Yaml> {
    let rest = text.strip_prefix("---\n")?;
    let close = rest.find("\n---")?;
    match load_yaml(&rest[..close]) {
        Ok(Some(doc @ Yaml::Hash(_))) => Some(doc),
        _ => None,
    }
}

fn str_field(fm: Option<&Yaml>, key: &str) -> Option<String> {
    let value = fm?.as_hash()?.get(&Yaml::String(key.into()))?;
    value
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// 속성 블록 뒤 본문 — 닫는 줄이 없으면 전문
pub(crate) fn body_of(text: &str) -> &str {
    let Some(rest) = text.strip_prefix("---\n") else {
        return text;
    };
    match rest.find("\n---") {
        None => text,
        Some(close) => {
            let body = &rest[close + 4..];
            body.strip_prefix('\n').unwrap_or(body)
        }
    }
}

fn read_lossy(path: &Path) -> Option<String> {
    fs::read(path)
        .ok()
        .map(|b| String::from_utf8_lossy(&b).into_owned())
}

fn sorted_names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .map(|it| {
            it.filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
}

/// raw/ 한 번 읽기 — source URL → raw 이름(먼저 나온 것)과 전문 sha 집합
fn raw_index(vault: &Path) -> (HashMap<String, String>, HashSet<String>) {
    let mut sources = HashMap::new();
    let mut shas = HashSet::new();
    for name in sorted_names(&vault.join("raw")) {
        if !name.ends_with(".md") || name.starts_with('.') {
            continue;
        }
        let Some(text) = read_lossy(&vault.join("raw").join(&name)) else {
            continue;
        };
        shas.insert(sha256_hex(&text));
        if let Some(source) = str_field(frontmatter_yaml(&text).as_ref(), "source") {
            sources.entry(source).or_insert(name);
        }
    }
    (sources, shas)
}

/// wiki/ 아래 .md 전부(숨김 제외, 폴더마다 이름순)
pub(crate) fn wiki_files(vault: &Path) -> Vec<String> {
    fn collect(dir: &Path, prefix: &str, out: &mut Vec<String>) {
        for name in sorted_names(dir) {
            if name.starts_with('.') {
                continue;
            }
            let full = dir.join(&name);
            match fs::metadata(&full) {
                Ok(m) if m.is_dir() => collect(&full, &format!("{prefix}{name}/"), out),
                Ok(_) if name.ends_with(".md") => out.push(format!("{prefix}{name}")),
                _ => {}
            }
        }
    }
    let mut out = Vec::new();
    collect(&vault.join("wiki"), "wiki/", &mut out);
    out
}

/// raw 이름을 sources 에 인용하는 wiki 문서 — `"raw/<name>"` 정확히 일치, 토픽 페이지 제외
fn citing_notes(texts: &[(String, String)], raw_name: &str) -> Vec<String> {
    let needle = format!("\"raw/{raw_name}\"");
    texts
        .iter()
        .filter(|(rel, text)| !rel.starts_with("wiki/topics/") && text.contains(&needle))
        .map(|(rel, _)| rel.clone())
        .collect()
}

fn has_branch(git: &Git, vault: &Path, name: &str) -> bool {
    git.run(
        vault,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("refs/heads/{name}"),
        ],
    )
    .is_ok()
}

/// 같은 날 두 번째 실행은 `-2`, `-3` …
pub fn branch_name(git: &Git, vault: &Path, date: &str) -> String {
    let stem = format!("app/ingest-{date}");
    if !has_branch(git, vault, &stem) {
        return stem;
    }
    (2u32..)
        .map(|n| format!("{stem}-{n}"))
        .find(|name| !has_branch(git, vault, name))
        .unwrap_or(stem)
}

/// 이 컴퓨터의 오늘(YYYY-MM-DD)
pub fn today() -> String {
    jiff::Zoned::now().strftime("%Y-%m-%d").to_string()
}

fn zero_split(out: &str) -> Vec<String> {
    out.split('\0')
        .filter(|f| !f.is_empty())
        .map(str::to_string)
        .collect()
}

pub fn committable(vault: &Path, rel: &str) -> bool {
    fs::symlink_metadata(vault.join(rel)).map_or(true, |m| m.is_file())
}

/// 받기 전·위키화 전 자동 저장 — 추적 중인 문서의 수정·삭제만 경로를 지정해 커밋한다(Electron 판 `saveEdits`).
/// 커밋 전 파일(넣어 둔 자료·스크린샷)은 건드리지 않는다
pub fn save_edits(git: &Git, vault: &Path) -> Fallible<()> {
    let changed = zero_split(&git.run(
        vault,
        &["diff", "-z", "--name-only", "--no-renames", "HEAD"],
    )?);
    // 서브모듈·심링크가 풀린 자리 같은, git 이 커밋에 넣지 못하는 경로는 뺀다(통째로 실패한다)
    let paths: Vec<String> = changed
        .into_iter()
        .filter(|rel| committable(vault, rel))
        .collect();
    if paths.is_empty() {
        return Ok(());
    }
    let stamp = jiff::Zoned::now().strftime("%Y-%m-%d %H:%M").to_string();
    let mut add: Vec<&str> = vec!["--literal-pathspecs", "add", "--"];
    add.extend(paths.iter().map(String::as_str));
    git.run(vault, &add)?;
    let identity = git.identity();
    let message = format!("save: {stamp}");
    let mut commit: Vec<&str> = vec!["--literal-pathspecs"];
    commit.extend(identity.iter().map(String::as_str));
    commit.extend(["commit", "-q", "-m", &message, "--"]);
    commit.extend(paths.iter().map(String::as_str));
    git.run(vault, &commit)?;
    Ok(())
}

/// 커밋 전 작업이 남았나 — 기본 브랜치로 옮기면 딸려 가서 다음 자동 저장에 섞인다. 대기함(Clippings/)은 딸려 가도 된다
fn has_loose_work(git: &Git, vault: &Path) -> Fallible<bool> {
    if !zero_split(&git.run(
        vault,
        &["diff", "--name-only", "-z", "--no-renames", "HEAD"],
    )?)
    .is_empty()
    {
        return Ok(true);
    }
    let untracked = git.run(
        vault,
        &[
            "ls-files",
            "--others",
            "--exclude-standard",
            "-z",
            "--",
            "raw",
            "wiki",
            "outputs",
        ],
    )?;
    Ok(!zero_split(&untracked).is_empty())
}

/// raw/ → Clippings/ 옮겼던 것
#[derive(Debug, Clone)]
struct Move {
    raw_name: String,
    clipping_name: String,
}

/// 작업 브랜치를 버리고 자료를 대기함으로. 지우는 것은 브랜치 하나뿐이고, 원문을 전부 되살린 뒤에만 지운다.
/// 실패하면 작업 브랜치 위 그대로(false) — 원문이 든 커밋이 남고 승인에서 정리할 수 있다
fn rollback_work_branch(
    git: &Git,
    vault: &Path,
    default_branch: &str,
    branch: &str,
    moves: &[Move],
) -> bool {
    let mut written: Vec<std::path::PathBuf> = Vec::new();
    let mut left = false;
    let attempt = (|| -> Fallible<bool> {
        if has_loose_work(git, vault)? {
            eprintln!("skipped wikify rewind — uncommitted changes remain {branch}");
            return Ok(false);
        }
        // 시작 커밋 말고 다른 커밋(위키 페이지·앱 밖 도구의 커밋)이 있으면 브랜치를 지우지 않는다
        let commits: u64 = git_out(
            git,
            vault,
            &["rev-list", "--count", &format!("{default_branch}..HEAD")],
        )?
        .parse()
        .unwrap_or(u64::MAX);
        if commits > 1 {
            eprintln!("skipped wikify rewind — commits beyond the start commit {branch} {commits}");
            return Ok(false);
        }
        // 대기함 파일이 커밋 전이었으면 브랜치를 옮기는 순간 사라진다 — 먼저 읽어 둔다
        let mut kept = Vec::new();
        for m in moves {
            kept.push((
                m.clipping_name.clone(),
                fs::read(vault.join("raw").join(&m.raw_name))?,
            ));
        }
        git.run(vault, &["checkout", "-q", default_branch])?;
        left = true;
        let dir = vault.join("Clippings");
        fs::create_dir_all(&dir)?;
        for (name, bytes) in &kept {
            let dest = dir.join(name);
            // 추적 중이던 파일은 checkout 이 되살렸다. 그 사이 같은 이름으로 다른 자료가 들어왔으면 둘 다 남긴다
            if fs::read(&dest).is_ok_and(|b| &b == bytes) {
                continue;
            }
            let (path, mut file) = claim_unique_path(&dir, name)?;
            written.push(path);
            file.write_all(bytes)?;
        }
        git.run(vault, &["branch", "-q", "-D", branch])?;
        Ok(true)
    })();
    match attempt {
        Ok(done) => done,
        Err(err) => {
            eprintln!("wikify rewind failed {branch}: {}", err.0);
            if left {
                // 반쯤 되살린 대기함으로 기본 브랜치에 서 있으면 승인도 다음 위키화도 원문을 못 찾는다 — 작업 브랜치로 돌아간다
                for path in &written {
                    let _ = fs::remove_file(path);
                }
                if let Err(again) = git.run(vault, &["checkout", "-q", branch]) {
                    eprintln!("wikify rewind return failed {branch}: {again}");
                }
            }
            false
        }
    }
}

/// [`prepare_pipeline`] 이 한 일(작업 브랜치·이동·시작 커밋)을 되돌린다. 실패하면 false — 작업 브랜치가 남는다
pub fn rollback_prepared(git: &Git, vault: &Path, prepared: &Prepared) -> bool {
    let moves: Vec<Move> = prepared
        .clippings
        .iter()
        .map(|c| Move {
            raw_name: c.raw_name.clone(),
            clipping_name: c.clipping_name.clone(),
        })
        .collect();
    rollback_work_branch(
        git,
        vault,
        &prepared.default_branch,
        &prepared.branch,
        &moves,
    )
}

fn is_intake(path: &str) -> bool {
    let rest = path
        .strip_prefix("Clippings/")
        .or_else(|| path.strip_prefix("raw/"));
    rest.is_some_and(|r| !r.is_empty() && !r.contains('/'))
}

/// 위키화 도중 앱이 꺼져 남은 작업 브랜치를 되감는다 — 대기함·원문 이동 말고는 아무것도 없는 브랜치만
fn rollback_stranded(git: &Git, vault: &Path) -> Fallible<()> {
    let Some(default_branch) = default_branch_of(git, vault)? else {
        return Ok(());
    };
    let branch = git_out(git, vault, &["branch", "--show-current"])?;
    if !is_work_branch(&branch) {
        return Ok(());
    }
    let fields = zero_split(&git.run(
        vault,
        &[
            "diff",
            "--name-status",
            "-z",
            "-M",
            &format!("{default_branch}...HEAD"),
        ],
    )?);
    let mut moves = Vec::new();
    let mut i = 0;
    while i < fields.len() {
        let status = &fields[i];
        let renamed = status.starts_with('R');
        let (Some(from), to) = (
            fields.get(i + 1),
            if renamed {
                fields.get(i + 2)
            } else {
                fields.get(i + 1)
            },
        ) else {
            return Ok(());
        };
        let Some(to) = to else { return Ok(()) };
        i += if renamed { 3 } else { 2 };
        if !is_intake(from) || !is_intake(to) {
            return Ok(());
        }
        let raw_name = to.strip_prefix("raw/").unwrap_or(to).to_string();
        if renamed && from.starts_with("Clippings/") && to.starts_with("raw/") {
            moves.push(Move {
                raw_name,
                clipping_name: from["Clippings/".len()..].to_string(),
            });
        } else if status == "A" && to.starts_with("raw/") {
            // 대기함 파일이 커밋 전이었다 — 원래 이름은 기록에 없어 정규화된 이름으로 돌아간다
            moves.push(Move {
                clipping_name: raw_name.clone(),
                raw_name,
            });
        } else if !(status == "D" && from.starts_with("Clippings/")) {
            return Ok(());
        }
    }
    rollback_work_branch(git, vault, default_branch, &branch, &moves);
    Ok(())
}

fn stage_count(git: &Git, vault: &Path) -> Fallible<usize> {
    let out = git.run(
        vault,
        &[
            "diff",
            "--cached",
            "--name-only",
            "-z",
            "--",
            "Clippings",
            "raw",
        ],
    )?;
    Ok(zero_split(&out).len())
}

/// 준비 — 사전 확인·자동 저장·작업 브랜치·raw/ 이동·시작 커밋. 확인에 걸리면 Ok(Err(사유))
pub fn prepare_pipeline(
    git: &Git,
    vault: &Path,
    date: &str,
) -> Fallible<Result<Prepared, IngestFailure>> {
    // 되감지 못해도 위키화 시작을 깨지 않는다 — 아래 사전 확인이 평소 사유로 막는다
    if let Err(err) = rollback_stranded(git, vault) {
        eprintln!("stuck wikify rewind failed: {}", err.0);
    }
    let base = match prepare_ingest(git, vault)? {
        Ok(base) => base,
        Err(reason) => return Ok(Err(reason)),
    };
    // 시작 전 커밋 안 한 편집은 따로 저장한다 — 결과 커밋에 남의 수정이 딸려 들어가지 않게
    if save_edits(git, vault).is_err() {
        return Ok(Err(IngestFailure::SaveBeforeFailed));
    }
    // 고정은 저장 뒤 머리로 — 저장 전 머리를 잡으면 방금 한 `save:` 커밋이 "기본 브랜치가 바뀜"으로 읽힌다
    // (옛 판은 저장 전 머리를 잡아 미저장 편집이 있으면 계약 확인에서 실패하고 작업 브랜치가 남았다)
    let head = git_out(git, vault, &["rev-parse", &base.default_branch])?;
    let branch = branch_name(git, vault, date);
    git.run(vault, &["checkout", "-q", "-b", &branch])?;

    let mut taken: HashSet<String> = sorted_names(&vault.join("raw"))
        .into_iter()
        .filter(|n| n.ends_with(".md"))
        .map(|n| n.to_lowercase())
        .collect();
    let (mut sources, mut seen_content) = raw_index(vault);
    // 인용 역인덱스 — 첫 중복 때 한 번만 읽는다(준비 중 wiki/ 는 바뀌지 않는다)
    let mut cite_texts: Option<Vec<(String, String)>> = None;
    let mut clippings = Vec::new();
    let mut moved: Vec<Move> = Vec::new();
    let result = (|| -> Fallible<()> {
        for name in pending_clippings(vault)? {
            let full = vault.join("Clippings").join(&name);
            let Ok(bytes) = fs::read(&full) else {
                continue;
            };
            let text = String::from_utf8_lossy(&bytes).into_owned();
            let fm = frontmatter_yaml(&text);
            let source = str_field(fm.as_ref(), "source");
            let raw_name = normalize_raw_name(&name, &taken);
            taken.insert(raw_name.to_lowercase());
            fs::rename(&full, vault.join("raw").join(&raw_name))?;
            moved.push(Move {
                raw_name: raw_name.clone(),
                clipping_name: name.clone(),
            });
            let duplicate_of = source.as_ref().and_then(|s| sources.get(s).cloned());
            // 같은 내용이면 AI 호출만 건너뛴다 — raw/ 이동·이력·-1 접미는 그대로
            let sha = sha256_hex(&text);
            let skip_draft = !seen_content.insert(sha.clone());
            let update_targets = match &duplicate_of {
                Some(dup) => {
                    let texts = cite_texts.get_or_insert_with(|| {
                        wiki_files(vault)
                            .into_iter()
                            .filter_map(|rel| read_lossy(&vault.join(&rel)).map(|t| (rel, t)))
                            .collect()
                    });
                    citing_notes(texts, dup)
                }
                None => Vec::new(),
            };
            let title = str_field(fm.as_ref(), "title").unwrap_or_else(|| {
                let lower = raw_name.to_lowercase();
                if lower.ends_with(".md") {
                    raw_name[..raw_name.len() - 3].to_string()
                } else {
                    raw_name.clone()
                }
            });
            clippings.push(PreparedClipping {
                clipping_name: name,
                raw_name: raw_name.clone(),
                title,
                source: source.clone(),
                duplicate_of,
                update_targets,
                body: body_of(&text).to_string(),
                sha,
                skip_draft,
            });
            // 같은 실행 안에서 겹친 URL 도 잡는다 — 먼저 옮긴 것이 정본이다
            if let Some(source) = source {
                sources.entry(source).or_insert(raw_name);
            }
        }
        git.run(vault, &["add", "-A", "--", "Clippings", "raw"])?;
        if stage_count(git, vault)? > 0 {
            let message = format!("chore: stage {} clippings for ingest", clippings.len());
            git.run(vault, &["commit", "-q", "-m", &message])?;
        }
        Ok(())
    })();
    if let Err(Oops(detail)) = result {
        eprintln!("wikify prepare move failed: {detail}");
        for m in &moved {
            if let Err(err) = fs::rename(
                vault.join("raw").join(&m.raw_name),
                vault.join("Clippings").join(&m.clipping_name),
            ) {
                // 되돌리다 만 것은 다음 되감기가 맡는다 — 조용히 두지 않고 기록한다
                eprintln!("wikify prepare revert failed {}: {err}", m.raw_name);
            }
        }
        if let Err(err) = git.run(vault, &["checkout", "-q", &base.default_branch]) {
            eprintln!("wikify prepare return failed: {err}");
        }
        return Ok(Err(IngestFailure::PrepareStopped));
    }
    Ok(Ok(Prepared {
        branch,
        default_branch: base.default_branch,
        head,
        author_slug: author_of(git, vault),
        date: date.to_string(),
        clippings,
    }))
}
