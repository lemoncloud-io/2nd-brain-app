//! 요청 통로 — 같은 보관함을 연 두 번째 창이 소켓을 가로채지 않고, 듣던 쪽을 끄면 파일이 지워지며,
//! 보낸 쪽이 닫으면 기다리던 handler 가 안다. ui-hangul-ignore: 테스트 주석
#![cfg(unix)]

use std::time::Duration;

use doki_launch::socket::{Closed, Reply, Request, bind, request, serve};

fn req() -> Request {
    Request {
        vault: "/v".into(),
        id: "t".into(),
        path: None,
    }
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
