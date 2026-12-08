//! `cargo run -p doki-launch --example launchers -- check <보관함>` — 등록부의 도구마다 Doki 가 켤 수 있는지 본다.
//! run 이 있는 항목은 검사(`prepare`)와 프로그램 찾기(node·npm 등)를 거쳐 ok/fail, run 이 없는 항목은 따로 센다.
//! 실행하지는 않는다. 하나라도 fail 이면 끝 코드 1.
//! ui-hangul-ignore: 개발자 주석

use std::path::PathBuf;
use std::process::ExitCode;

use doki_cli::resolve::{Env, resolve_program};
use doki_launch::{Problem, load, prepare};

fn usage() -> ExitCode {
    eprintln!("usage: launchers check <vault>");
    ExitCode::from(2)
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [cmd, vault] = args.as_slice() else {
        return usage();
    };
    if cmd != "check" {
        return usage();
    }
    let vault = PathBuf::from(vault);
    let launchers = match load(&vault) {
        Ok(list) => list,
        Err(err) => {
            eprintln!("launchers: cannot read the registry: {err:?}");
            return ExitCode::from(2);
        }
    };
    let env: Env = std::env::vars().collect();
    let (mut with_run, mut ok, mut no_run) = (0, 0, 0);
    for launcher in &launchers {
        match prepare(&vault, launcher) {
            Err(Problem::NoRun) => {
                no_run += 1;
                println!("skip {} (no run)", launcher.id);
            }
            Err(problem) => {
                with_run += 1;
                println!("fail {} ({problem:?})", launcher.id);
            }
            Ok(prepared) => {
                with_run += 1;
                let found = prepared.program.contains(['/', '\\'])
                    || resolve_program(&prepared.program, &env).await.is_some();
                if found {
                    ok += 1;
                    println!(
                        "ok   {} -> {} (port {})",
                        launcher.id, prepared.url, prepared.port
                    );
                } else {
                    println!(
                        "fail {} (programMissing: {})",
                        launcher.id, prepared.program
                    );
                }
            }
        }
    }
    println!(
        "launchers: {} declared · run {with_run} · ok {ok} · no-run {no_run}",
        launchers.len()
    );
    if ok == with_run {
        ExitCode::SUCCESS
    } else {
        ExitCode::from(1)
    }
}
