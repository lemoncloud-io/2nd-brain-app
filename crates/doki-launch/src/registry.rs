//! 등록부 `projects/knowledge-viewer/viewers.yml` — 스킬 frontmatter `viewer:` 블록에서 만든 생성물이고, 그 정본이 실행 방법도
//! 갖는다: 항목의 `run: {cwd, command[], url?, port?}`. Doki 는 `open.kind: server` 항목만 도구로 본다. 도구 이름으로
//! 갈라지는 코드는 없다 — 모든 항목이 같은 검사(`prepare`)와 같은 지문(`fingerprint`)을 거친다.
//! ui-hangul-ignore: 개발자 주석

use std::collections::BTreeSet;
use std::io::{self, Read};
use std::path::{Component, Path, PathBuf};

use serde::Serialize;
use sha2::{Digest, Sha256};
use specta::Type;
use yaml_rust2::parser::{Event, EventReceiver, Parser};
use yaml_rust2::{Yaml, YamlLoader};

/// 등록부 자리 — 뷰어 쪽 `viewers-build` 의 `REGISTRY_PATH` 와 같다
pub const REGISTRY_PATH: &str = "projects/knowledge-viewer/viewers.yml";
/// 등록부를 읽는 상한 — 생성물이라 작다
const MAX_REGISTRY_BYTES: u64 = 512 * 1024;
/// 지문에 넣는 파일 하나의 상한 — 보관함은 팀원이 밀어 넣는 git 체크아웃이라 큰 파일로 앱 메모리를 채우지 못하게
pub const MAX_FILE_BYTES: u64 = 8 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Run {
    /// 보관함 기준 상대 폴더
    pub cwd: String,
    /// 첫 칸은 프로그램 이름(`node`·`npm`) 또는 cwd 기준 상대 경로, 나머지는 인자
    pub command: Vec<String>,
    pub url: Option<String>,
    pub port: Option<u16>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Launcher {
    pub id: String,
    pub title: String,
    pub description: String,
    /// 이 도구를 여는 말 — 채팅 입력이 이것과 맞으면 열기 단추를 보인다
    pub ask: Option<String>,
    pub url: Option<String>,
    pub port: Option<u16>,
    pub run: Option<Run>,
    /// 이 도구 안의 앱(`apps: [{id, title}]`) — 도구를 띄운 뒤 `/apps/<id>` 로 연다. 볼트 뷰어만 싣는다
    pub apps: Vec<ToolApp>,
}

/// 도구 안의 앱 한 줄
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ToolApp {
    pub id: String,
    pub title: String,
}

/// 도구 하나에 싣는 앱 수 상한 — 등록부가 커도 목록이 멈추지 않게
const MAX_APPS: usize = 100;

impl Launcher {
    /// 열 주소 — `run.url` 이 있으면 그것, 없으면 `open.url`
    pub fn target_url(&self) -> Option<&str> {
        self.run
            .as_ref()
            .and_then(|r| r.url.as_deref())
            .or(self.url.as_deref())
    }

    /// 기다릴 포트 — 주소에 적힌 포트 → `run.port` → `open.port` (주소와 선언이 다르면 `prepare` 가 거절한다)
    pub fn target_port(&self) -> Option<u16> {
        self.target_url()
            .and_then(loopback)
            .flatten()
            .or_else(|| self.declared_port())
    }

    fn declared_port(&self) -> Option<u16> {
        self.run.as_ref().and_then(|r| r.port).or(self.port)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RegistryError {
    Read(String),
    Parse(String),
}

fn text(y: &Yaml, key: &str) -> Option<String> {
    y[key]
        .as_str()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
}

fn port(y: &Yaml) -> Option<u16> {
    y.as_i64()
        .and_then(|n| u16::try_from(n).ok())
        .filter(|p| *p > 0)
}

fn valid_id(id: &str) -> bool {
    id.len() <= 64
        && id
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-' || c == '_')
}

fn parse_run(y: &Yaml) -> Option<Run> {
    if y.is_badvalue() || y.is_null() {
        return None;
    }
    // 칸 하나라도 글이 아니면 빈 명령으로 둔다 — 검사가 noCommand 로 거절한다
    let command = match y["command"].as_vec() {
        Some(items) if items.iter().all(|i| i.as_str().is_some()) => items
            .iter()
            .filter_map(Yaml::as_str)
            .map(str::to_string)
            .collect(),
        _ => Vec::new(),
    };
    Some(Run {
        cwd: y["cwd"].as_str().unwrap_or_default().trim().to_string(),
        command,
        url: text(y, "url"),
        port: port(&y["port"]),
    })
}

/// 앱 목록 — id 가 이상하거나 겹친 줄은 건너뛴다(주소 `/apps/<id>` 조각이 되므로 id 문법이 곧 경로 검사다)
fn parse_apps(y: &Yaml) -> Vec<ToolApp> {
    let mut seen = BTreeSet::new();
    y.as_vec()
        .into_iter()
        .flatten()
        .filter_map(|item| {
            let id = text(item, "id").filter(|id| valid_id(id))?;
            seen.insert(id.clone()).then(|| ToolApp {
                title: text(item, "title").unwrap_or_else(|| id.clone()),
                id,
            })
        })
        .take(MAX_APPS)
        .collect()
}

/// 별칭(`*x`)을 센다 — 생성물에는 없고, 있으면 펼친 크기가 글 크기를 넘을 수 있어(billion laughs) 읽지 않는다
#[derive(Default)]
struct Aliases(usize);

impl EventReceiver for Aliases {
    fn on_event(&mut self, ev: Event) {
        if matches!(ev, Event::Alias(_)) {
            self.0 += 1;
        }
    }
}

/// 등록부 글을 도구 목록으로 — server 가 아닌 항목·id 가 이상한 항목·겹친 id 는 건너뛴다
pub fn parse(source: &str) -> Result<Vec<Launcher>, RegistryError> {
    let mut aliases = Aliases::default();
    Parser::new_from_str(source)
        .load(&mut aliases, true)
        .map_err(|e| RegistryError::Parse(e.to_string()))?;
    if aliases.0 > 0 {
        return Err(RegistryError::Parse("aliases are not allowed".into()));
    }
    let docs =
        YamlLoader::load_from_str(source).map_err(|e| RegistryError::Parse(e.to_string()))?;
    let Some(doc) = docs.first() else {
        return Ok(Vec::new());
    };
    let mut seen = BTreeSet::new();
    let mut out = Vec::new();
    for item in doc["viewers"].as_vec().into_iter().flatten() {
        let open = &item["open"];
        if open["kind"].as_str() != Some("server") {
            continue;
        }
        let Some(id) = text(item, "id").filter(|id| valid_id(id)) else {
            continue;
        };
        if !seen.insert(id.clone()) {
            continue;
        }
        out.push(Launcher {
            title: text(item, "title").unwrap_or_else(|| id.clone()),
            description: text(item, "description").unwrap_or_default(),
            ask: text(open, "ask"),
            url: text(open, "url"),
            port: port(&open["port"]),
            run: parse_run(&item["run"]),
            apps: parse_apps(&item["apps"]),
            id,
        });
    }
    Ok(out)
}

/// 보관함의 도구 목록 — 등록부가 없으면 빈 목록(선언 없는 보관함)
pub fn load(vault: &Path) -> Result<Vec<Launcher>, RegistryError> {
    let file = vault.join(REGISTRY_PATH);
    let meta = match std::fs::metadata(&file) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(RegistryError::Read(err.to_string())),
    };
    // 보통 파일만 — 장치·FIFO 로 가리킨 링크(/dev/zero 등)가 크기 0 으로 검사를 지나 끝없이 읽히지 않게, 읽기도 상한에서 자른다
    if !meta.is_file() {
        return Err(RegistryError::Read(format!(
            "{REGISTRY_PATH} is not a file"
        )));
    }
    let mut bytes = Vec::new();
    std::fs::File::open(&file)
        .and_then(|f| f.take(MAX_REGISTRY_BYTES + 1).read_to_end(&mut bytes))
        .map_err(|e| RegistryError::Read(e.to_string()))?;
    if bytes.len() as u64 > MAX_REGISTRY_BYTES {
        return Err(RegistryError::Read(format!("{REGISTRY_PATH} is too large")));
    }
    let source = String::from_utf8(bytes).map_err(|e| RegistryError::Read(e.to_string()))?;
    parse(&source)
}

/// 실행 전 검사에서 걸린 이유 — 문장은 렌더러 사전이 만든다
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum Problem {
    /// `run` 이 없다 — Doki 가 켤 수 없고 AI 에 넘긴다
    NoRun,
    /// `run.cwd` 가 보관함 안 폴더가 아니다
    BadCwd,
    /// 명령이 보관함 밖 파일을 가리킨다(`..`·절대 경로·심링크)
    OutsideVault,
    NoCommand,
    /// 열 주소가 이 기기(127.0.0.1·localhost) http 가 아니다
    BadUrl,
    NoPort,
    /// 선언한 포트와 주소의 포트가 다르다
    PortMismatch,
    /// 지문에 넣을 파일이 상한보다 크다
    TooLarge,
}

/// 검사를 통과한 실행 — 프로그램은 아직 이름이다(찾기는 부르는 쪽, `doki_cli::resolve::resolve_program`)
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Prepared {
    /// 이름(`node`) 또는 보관함 안 실행 파일의 전체 경로
    pub program: String,
    pub args: Vec<String>,
    pub cwd: PathBuf,
    /// 지문에 넣는 보관함 안 파일 — 보관함 기준 상대 경로, 정렬
    pub files: Vec<String>,
    pub url: String,
    pub port: u16,
}

/// 이 기기(127.0.0.1·localhost·[::1]) http 주소인가 — 탭으로 여는 주소는 모두 이 검사를 지난다
pub fn is_local_url(url: &str) -> bool {
    loopback(url).is_some()
}

/// 이 기기 http 주소면 `Some(포트?)` — 아니면 None
fn loopback(url: &str) -> Option<Option<u16>> {
    let rest = url.strip_prefix("http://")?;
    let host_port = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let (host, port) = match host_port.rsplit_once(':') {
        Some((h, p)) if !h.is_empty() && !p.contains(']') => (h, Some(p)),
        _ => (host_port, None),
    };
    if !matches!(host, "127.0.0.1" | "localhost" | "[::1]") {
        return None;
    }
    match port {
        None => Some(None),
        Some(p) => p.parse::<u16>().ok().filter(|p| *p > 0).map(Some),
    }
}

fn inside(vault: &Path, full: &Path) -> bool {
    dunce::canonicalize(full).is_ok_and(|real| real.starts_with(vault))
}

fn plain_relative(rel: &Path) -> bool {
    !rel.is_absolute()
        && rel
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
}

fn rel_of(vault: &Path, full: &Path) -> String {
    let real = dunce::canonicalize(full).unwrap_or_else(|_| full.to_path_buf());
    real.strip_prefix(vault)
        .unwrap_or(&real)
        .to_string_lossy()
        .replace('\\', "/")
}

/// 디렉터리 인자(`node app`)가 실제로 여는 파일 — 있는 것만 지문에 넣는다
const DIR_ENTRIES: [&str; 5] = [
    "package.json",
    "index.js",
    "index.mjs",
    "index.cjs",
    "index.ts",
];

fn add_file(vault: &Path, full: &Path, files: &mut BTreeSet<String>) -> Result<(), Problem> {
    if !inside(vault, full) {
        return Err(Problem::OutsideVault);
    }
    let meta = std::fs::metadata(full).map_err(|_| Problem::NoCommand)?;
    if meta.len() > MAX_FILE_BYTES {
        return Err(Problem::TooLarge);
    }
    files.insert(rel_of(vault, full));
    Ok(())
}

/// 인자 하나(또는 `--opt=값` 의 값)가 가리키는 보관함 안 파일·폴더를 모은다 — 밖이면 거절
fn add_arg(
    vault: &Path,
    cwd: &Path,
    raw: &str,
    files: &mut BTreeSet<String>,
) -> Result<(), Problem> {
    let path = Path::new(raw);
    let full = if path.is_absolute() {
        path.to_path_buf()
    } else {
        cwd.join(path)
    };
    if !full.exists() {
        // 파일이 아닌 인자(스크립트 이름·값) — 위로 나가는 꼴만 막는다
        if !path.is_absolute() && !plain_relative(path) && raw.contains(['/', '\\']) {
            return Err(Problem::OutsideVault);
        }
        return Ok(());
    }
    if !inside(vault, &full) {
        return Err(Problem::OutsideVault);
    }
    if full.is_dir() {
        for name in DIR_ENTRIES {
            let entry = full.join(name);
            if entry.is_file() {
                add_file(vault, &entry, files)?;
            }
        }
        return Ok(());
    }
    add_file(vault, &full, files)
}

/// 실행 전 검사 — 보관함 밖으로 나가는 폴더·파일을 거절하고, 지문에 넣을 파일을 모은다
pub fn prepare(vault: &Path, launcher: &Launcher) -> Result<Prepared, Problem> {
    let run = launcher.run.as_ref().ok_or(Problem::NoRun)?;
    let vault = dunce::canonicalize(vault).map_err(|_| Problem::BadCwd)?;
    let cwd_rel = Path::new(run.cwd.trim());
    if !plain_relative(cwd_rel) {
        return Err(Problem::OutsideVault);
    }
    let cwd = dunce::canonicalize(vault.join(cwd_rel)).map_err(|_| Problem::BadCwd)?;
    if !cwd.starts_with(&vault) {
        return Err(Problem::OutsideVault);
    }
    if !cwd.is_dir() {
        return Err(Problem::BadCwd);
    }
    let (first, args) = run.command.split_first().ok_or(Problem::NoCommand)?;
    if first.trim().is_empty() || args.iter().any(|a| a.is_empty()) {
        return Err(Problem::NoCommand);
    }
    let mut files = BTreeSet::new();
    let program = if first.contains(['/', '\\']) {
        let rel = Path::new(first);
        let full = cwd.join(rel);
        if !plain_relative(rel) || !inside(&vault, &full) {
            return Err(Problem::OutsideVault);
        }
        if !full.is_file() {
            return Err(Problem::NoCommand);
        }
        add_file(&vault, &full, &mut files)?;
        dunce::canonicalize(&full)
            .map_err(|_| Problem::NoCommand)?
            .to_string_lossy()
            .into_owned()
    } else {
        first.clone()
    };
    for arg in args {
        // `--require=./x.js` 의 값도 실행되는 파일이다 — 맨 옵션(`--port`)은 건너뛴다
        let value = match arg.strip_prefix('-') {
            Some(_) => match arg.split_once('=') {
                Some((_, value)) if !value.is_empty() => value,
                _ => continue,
            },
            None => arg.as_str(),
        };
        add_arg(&vault, &cwd, value, &mut files)?;
    }
    let manifest = cwd.join("package.json");
    if manifest.exists() {
        add_file(&vault, &manifest, &mut files)?;
    }
    let url = launcher.target_url().ok_or(Problem::BadUrl)?.to_string();
    let url_port = loopback(&url).ok_or(Problem::BadUrl)?;
    if let (Some(at_url), Some(declared)) = (url_port, launcher.declared_port())
        && at_url != declared
    {
        return Err(Problem::PortMismatch);
    }
    let port = launcher.target_port().ok_or(Problem::NoPort)?;
    Ok(Prepared {
        program,
        args: args.to_vec(),
        cwd,
        files: files.into_iter().collect(),
        url,
        port,
    })
}

/// 확인을 묶는 지문 — 선언한 폴더·명령과 실행 파일들의 내용. 하나라도 바뀌면 다른 값이라 다시 묻는다
pub fn fingerprint(vault: &Path, run: &Run, prepared: &Prepared) -> io::Result<String> {
    let vault = dunce::canonicalize(vault)?;
    let mut hash = Sha256::new();
    let part = |hash: &mut Sha256, bytes: &[u8]| {
        hash.update((bytes.len() as u64).to_le_bytes());
        hash.update(bytes);
    };
    part(&mut hash, b"doki-launch-v1");
    part(&mut hash, run.cwd.trim().as_bytes());
    for arg in &run.command {
        part(&mut hash, arg.as_bytes());
    }
    for rel in &prepared.files {
        part(&mut hash, rel.as_bytes());
        let file = std::fs::File::open(vault.join(rel))?;
        let len = file.metadata()?.len();
        if len > MAX_FILE_BYTES {
            return Err(io::Error::other(format!("{rel} is larger than the cap")));
        }
        hash.update(len.to_le_bytes());
        // 상한까지만 읽는다 — 검사 뒤 파일이 커졌어도 메모리에 다 올리지 않는다
        io::copy(&mut io::Read::take(file, MAX_FILE_BYTES), &mut hash)?;
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}
