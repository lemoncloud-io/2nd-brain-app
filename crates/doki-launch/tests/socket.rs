//! 요청 통로 — 같은 보관함을 연 두 번째 창이 소켓을 가로채지 않고, 듣던 쪽을 끄면 파일이 지워지며,
//! 보낸 쪽이 닫으면 기다리던 handler 가 안다. ui-hangul-ignore: 테스트 주석
#![cfg(unix)]

use std::time::Duration;

use doki_launch::socket::{Closed, Reply, Request, bind, request, serve, socket_path};

fn req() -> Request {
    Request {
        vault: "/v".into(),
        id: "t".into(),
        path: None,
    }
}

/// 긴 사용자 이름으로 데이터 폴더가 깊어도 소켓 경로는 sun_path(104 바이트) 안 — 같은 입력이면 같은 자리
#[tokio::test(flavor = "multi_thread")]
async fn a_deep_data_folder_gets_a_short_socket_that_still_answers() {
    let tmp = tempfile::tempdir().unwrap();
    let deep = tmp.path().join(
        "Users/firstname.lastname-long-account/Library/Application Support/io.lemoncloud.doki",
    );
    let socket = socket_path(&deep, tmp.path());
    assert!(socket.as_os_str().len() < 100, "{}", socket.display());
    assert_eq!(
        socket,
        socket_path(&deep, tmp.path()),
        "doki-mcp finds the same place"
    );
    let listener = bind(&socket).unwrap();
    let task = tokio::spawn(serve(listener, |_req: Request, _closed: Closed| async {
        Reply::opened("http://127.0.0.1:1/".into())
    }));
    assert!(request(&socket, &req()).await.unwrap().ok);
    task.abort();
    let _ = task.await;
    assert!(!socket.exists(), "the socket file goes with the listener");
    // 짧은 데이터 폴더는 그 안 자리 그대로
    assert!(socket_path(tmp.path(), tmp.path()).starts_with(tmp.path()));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_window_does_not_steal_a_live_socket() {
    let tmp = tempfile::tempdir().unwrap();
    let socket = tmp.path().join("launch/v.sock");
    let first = bind(&socket).unwrap();
    let task = tokio::spawn(serve(first, |_req: Request, _closed: Closed| async {
        Reply::opened("http://127.0.0.1:1/".into())
    }));
    let second = bind(&socket).err().expect("the live socket is kept");
    assert_eq!(second.kind(), std::io::ErrorKind::AddrInUse);
    assert!(
        request(&socket, &req()).await.unwrap().ok,
        "the first window still answers"
    );
    task.abort();
    let _ = task.await;
    assert!(
        !socket.exists(),
        "stopping the listener removes its socket file"
    );
    // 남은 파일(앱이 죽음)이면 다시 연다
    std::fs::write(&socket, "stale").unwrap();
    assert!(bind(&socket).is_ok());
}

#[tokio::test(flavor = "multi_thread")]
async fn the_handler_learns_when_the_caller_gives_up() {
    let tmp = tempfile::tempdir().unwrap();
    let socket = tmp.path().join("launch/v.sock");
    let (seen_tx, seen_rx) = tokio::sync::oneshot::channel::<&'static str>();
    let seen = std::sync::Arc::new(std::sync::Mutex::new(Some(seen_tx)));
    let listener = bind(&socket).unwrap();
    let task = tokio::spawn(serve(listener, move |_req: Request, closed: Closed| {
        let seen = seen.clone();
        async move {
            let what = tokio::select! {
                _ = closed => "closed",
                () = tokio::time::sleep(Duration::from_secs(10)) => "waited",
            };
            if let Some(tx) = seen.lock().unwrap().take() {
                let _ = tx.send(what);
            }
            Reply::failed("abandoned")
        }
    }));
    let call = tokio::spawn({
        let socket = socket.clone();
        async move { request(&socket, &req()).await }
    });
    tokio::time::sleep(Duration::from_millis(200)).await;
    call.abort();
    let what = tokio::time::timeout(Duration::from_secs(5), seen_rx)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(what, "closed");
    task.abort();
}
