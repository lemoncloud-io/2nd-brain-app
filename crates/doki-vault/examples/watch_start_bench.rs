//! 감시 시작 측정 — 합성 보관함(파일 0·1,000·10,000·50,000)을 임시 폴더에 만들고 잰다.
//! `return_ms` 는 `watch_vault` 가 돌아오기까지(부르는 쪽이 붙잡히는 시간), `first_event_ms` 는 시작부터 표식 파일의
//! 첫 알림까지 — 볼트 훑기가 끝나야 알림이 나가므로 훑기 시간 + 이벤트 지연이다(파일 0 줄이 이벤트 지연의 바닥).
//! 사용: `cargo run --release -p doki-vault --example watch_start_bench`. ui-hangul-ignore: 개발자 도구

use std::fs;
use std::path::Path;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use doki_vault::{WatchOpts, watch_vault};

const RUNS: usize = 5;

fn make_vault(dir: &Path, count: usize) {
    fs::create_dir_all(dir).expect("create the vault");
    let body = "x".repeat(1024);
    for i in 0..count {
        let folder = dir.join(format!(
            "a{}/b{}/c{}",
            i % 10,
            (i / 10) % 10,
            (i / 100) % 10
        ));
        fs::create_dir_all(&folder).expect("create the folder");
        fs::write(folder.join(format!("n{i}.md")), &body).expect("write a document");
    }
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    values[values.len() / 2]
}

/// (돌아오기까지, 첫 알림까지) ms
fn start_once(vault: &Path) -> (f64, f64) {
    let (tx, rx) = mpsc::channel::<Vec<String>>();
    let started = Instant::now();
    let watcher = watch_vault(
        vault,
        WatchOpts {
            debounce: Duration::from_millis(1),
            on_change: Box::new(move |rels| {
                let _ = tx.send(rels);
            }),
            on_changes: Box::new(|_| {}),
            on_error: Box::new(|| {}),
            is_held: Box::new(|| false),
        },
    );
    let returned = started.elapsed().as_secs_f64() * 1000.0;
    fs::write(vault.join("ready.md"), "").expect("write the marker");
    loop {
        let rels = rx
            .recv_timeout(Duration::from_secs(30))
            .expect("the marker is reported");
        if rels.iter().any(|r| r == "ready.md") {
            break;
        }
    }
    let first = started.elapsed().as_secs_f64() * 1000.0;
    drop(watcher);
    (returned, first)
}

fn main() {
    let tmp = std::env::temp_dir().join(format!("doki-watch-bench-{}", std::process::id()));
    for count in [0, 1_000, 10_000, 50_000] {
        let vault = tmp.join(count.to_string());
        make_vault(&vault, count);
        let (returned, first): (Vec<f64>, Vec<f64>) = (0..RUNS).map(|_| start_once(&vault)).unzip();
        println!(
            "watch_start n={count} return_ms={:.1} first_event_ms={:.1}",
            median(returned),
            median(first)
        );
    }
    fs::remove_dir_all(&tmp).expect("remove the bench vault");
}
