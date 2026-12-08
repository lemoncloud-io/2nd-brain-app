//! doki-mcp → Doki 요청 통로. 경계는 "같은 사용자의 다른 프로세스만 닿는다" — unix 는 앱 데이터 폴더 안 소켓(폴더 0700·
//! 파일 0600), Windows 는 이름 있는 파이프. HTTP 가 아니라 웹 페이지는 닿지 못한다. 요청은 선언된 도구 id 하나뿐이고
//! 실행 여부는 받는 쪽(Doki)이 확인 화면으로 정한다. 줄 하나 JSON 요청 → 줄 하나 JSON 답.
//! 이름은 보관함마다 다르다 — 새 창 프로세스가 같은 앱 데이터 폴더를 써도 겹치지 않는다.
//! ui-hangul-ignore: 개발자 주석

use std::future::Future;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::sync::oneshot;

/// doki-mcp 가 소켓 자리를 받는 환경 변수 — 없으면 실행 파일 자리(`<앱 데이터>/mcp/doki-mcp`)에서 앱 데이터를 얻는다
pub const SOCKET_ENV: &str = "DOKI_LAUNCH_SOCKET";
const MAX_LINE: usize = 16 * 1024;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub vault: String,
    pub id: String,
    #[serde(default)]
    pub path: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reply {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// 실패 종류 — `declined`·`unknown`·`noRun`·`programMissing`·`exited`·`timeout`·`busy`·`otherVault` …
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub kind: Option<String>,
}

impl Reply {
    pub fn opened(url: String) -> Self {
        Self {
            ok: true,
            url: Some(url),
            kind: None,
        }
    }

    pub fn failed(kind: impl Into<String>) -> Self {
        Self {
            ok: false,
            url: None,
            kind: Some(kind.into()),
        }
    }
}

fn key(path: &Path) -> String {
    let real = dunce::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    Sha256::digest(real.to_string_lossy().as_bytes())
        .iter()
        .take(8)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// 유닉스 소켓 경로 상한 — sun_path 는 macOS 104 바이트(끝 NUL 포함)라 여유를 둔다
#[cfg(unix)]
const MAX_SOCKET_PATH: usize = 100;

/// 이 보관함의 요청 통로 자리 — 데이터 폴더가 깊어(긴 사용자 이름) 상한을 넘으면 `/tmp/doki-<uid>-<데이터 폴더 키>/`.
/// Doki 와 doki-mcp 가 같은 계산으로 같은 자리를 얻는다(환경 변수 TMPDIR 이 달라도)
#[cfg(unix)]
pub fn socket_path(data_dir: &Path, vault: &Path) -> PathBuf {
    let name = format!("{}.sock", key(vault));
    let long = data_dir.join("launch").join(&name);
    if long.as_os_str().len() < MAX_SOCKET_PATH {
        return long;
    }
    PathBuf::from("/tmp")
        .join(format!("doki-{}-{}", nix::unistd::geteuid(), key(data_dir)))
        .join(name)
}

/// 내 것인지 — 링크가 아니고 소유자가 나여야 한다(공용 /tmp 에 남이 먼저 만든 폴더·소켓을 쓰지 않게)
#[cfg(unix)]
fn mine(path: &Path) -> io::Result<std::fs::Metadata> {
    use std::os::unix::fs::MetadataExt;
    let meta = std::fs::symlink_metadata(path)?;
    if meta.file_type().is_symlink() || meta.uid() != nix::unistd::geteuid().as_raw() {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            format!("{} is not owned by this user", path.display()),
        ));
    }
    Ok(meta)
}

#[cfg(windows)]
pub fn socket_path(data_dir: &Path, vault: &Path) -> PathBuf {
    PathBuf::from(format!(
        r"\\.\pipe\doki-launch-{}-{}",
        key(data_dir),
        key(vault)
    ))
}

async fn exchange<S: AsyncRead + AsyncWrite + Unpin>(
    stream: S,
    req: &Request,
) -> io::Result<Reply> {
    let mut stream = BufReader::new(stream);
    let mut line = serde_json::to_vec(req).map_err(io::Error::other)?;
    line.push(b'\n');
    stream.get_mut().write_all(&line).await?;
    stream.get_mut().flush().await?;
    let mut answer = String::new();
    stream.read_line(&mut answer).await?;
    serde_json::from_str(answer.trim()).map_err(io::Error::other)
}

/// 요청 하나를 보내고 답을 기다린다(확인·실행이 끝날 때까지 — 상한은 부르는 쪽)
pub async fn request(socket: &Path, req: &Request) -> io::Result<Reply> {
    #[cfg(unix)]
    {
        if let Some(dir) = socket.parent() {
            mine(dir)?;
        }
        mine(socket)?;
        let stream = tokio::net::UnixStream::connect(socket).await?;
        exchange(stream, req).await
    }
    #[cfg(windows)]
    {
        let stream = tokio::net::windows::named_pipe::ClientOptions::new().open(socket)?;
        exchange(stream, req).await
    }
}

/// 요청을 보낸 쪽이 연결을 닫으면 풀린다 — 확인을 기다리던 요청을 버릴 때 쓴다(AI 쪽이 이미 포기한 요청)
pub type Closed = oneshot::Receiver<()>;

async fn answer<S, H, F>(stream: S, handler: H)
where
    S: AsyncRead + AsyncWrite + Send + 'static,
    H: Fn(Request, Closed) -> F,
    F: Future<Output = Reply>,
{
    let (read, mut write) = tokio::io::split(stream);
    let mut read = BufReader::new(read);
    let mut line = Vec::new();
    // 한 줄 상한 — 끝없이 보내는 연결이 메모리를 채우지 못하게
    let got = (&mut read)
        .take(MAX_LINE as u64)
        .read_until(b'\n', &mut line)
        .await;
    let request = got
        .ok()
        .and_then(|_| serde_json::from_slice::<Request>(&line).ok());
    let reply = match request {
        Some(req) => {
            // 요청 뒤로는 보낼 것이 없다 — 닫힘(0 바이트)·오류가 오면 기다리는 쪽에 알린다
            let (tx, closed) = oneshot::channel();
            let watch = tokio::spawn(async move {
                let mut buf = [0u8; 64];
                while matches!(read.read(&mut buf).await, Ok(n) if n > 0) {}
                let _ = tx.send(());
            });
            let reply = handler(req, closed).await;
            watch.abort();
            reply
        }
        None => Reply::failed("badRequest"),
    };
    let Ok(mut bytes) = serde_json::to_vec(&reply) else {
        return;
    };
    bytes.push(b'\n');
    let _ = write.write_all(&bytes).await;
    let _ = write.flush().await;
}

/// 연 통로 — 버리면(듣던 작업을 abort) unix 소켓 파일도 지운다
pub struct Listener {
    path: PathBuf,
    #[cfg(unix)]
    inner: tokio::net::UnixListener,
    #[cfg(windows)]
    first: tokio::net::windows::named_pipe::NamedPipeServer,
}

#[cfg(unix)]
impl Drop for Listener {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

/// 통로를 연다(tokio 런타임 안에서) — 같은 보관함을 연 다른 Doki 창이 이미 듣고 있으면 `AddrInUse` 로 비켜선다
/// (그 창의 소켓 파일을 지우지 않는다)
pub fn bind(socket: &Path) -> io::Result<Listener> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        if let Some(dir) = socket.parent() {
            std::fs::create_dir_all(dir)?;
            if !mine(dir)?.is_dir() {
                return Err(io::Error::new(io::ErrorKind::InvalidInput, "socket folder"));
            }
            std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700))?;
        }
        if std::os::unix::net::UnixStream::connect(socket).is_ok() {
            return Err(io::Error::new(
                io::ErrorKind::AddrInUse,
                "another Doki window serves this vault",
            ));
        }
        // 앞 실행이 남긴 소켓 파일 — 듣는 쪽이 없으니 지우고 다시 연다
        match std::fs::remove_file(socket) {
            Err(err) if err.kind() != io::ErrorKind::NotFound => return Err(err),
            _ => {}
        }
        let inner = tokio::net::UnixListener::bind(socket)?;
        std::fs::set_permissions(socket, std::fs::Permissions::from_mode(0o600))?;
        Ok(Listener {
            path: socket.to_path_buf(),
            inner,
        })
    }
    #[cfg(windows)]
    {
        let first = tokio::net::windows::named_pipe::ServerOptions::new()
            .first_pipe_instance(true)
            .reject_remote_clients(true)
            .create(socket)?;
        Ok(Listener {
            path: socket.to_path_buf(),
            first,
        })
    }
}

/// 요청마다 handler 를 부른다 — 끝나지 않는다(끄기는 이 future 를 담은 작업을 abort)
pub async fn serve<H, F>(listener: Listener, handler: H) -> io::Result<()>
where
    H: Fn(Request, Closed) -> F + Clone + Send + Sync + 'static,
    F: Future<Output = Reply> + Send + 'static,
{
    #[cfg(unix)]
    {
        loop {
            let (stream, _) = listener.inner.accept().await?;
            let handler = handler.clone();
            tokio::spawn(async move { answer(stream, handler).await });
        }
    }
    #[cfg(windows)]
    {
        use tokio::net::windows::named_pipe::ServerOptions;
        let Listener { path, first } = listener;
        let mut server = first;
        loop {
            server.connect().await?;
            let connected = server;
            server = ServerOptions::new()
                .reject_remote_clients(true)
                .create(&path)?;
            let handler = handler.clone();
            tokio::spawn(async move { answer(connected, handler).await });
        }
    }
}
