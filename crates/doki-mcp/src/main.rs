//! `doki-mcp --vault <보관함>` — 표준 입출력 MCP 서버. Claude Code·Claude 데스크톱이 띄운다.
//! 앱 본체(Windows GUI 서브시스템)와 따로 둔다: GUI 실행 파일은 표준 입출력을 쓰지 못한다.
//! ui-hangul-ignore: 개발자 주석

use std::path::PathBuf;
use std::process::ExitCode;

use doki_mcp::VaultServer;
use rmcp::ServiceExt;
use rmcp::transport::stdio;

fn vault_arg() -> Option<PathBuf> {
    let mut args = std::env::args_os().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--vault" {
            return args.next().map(PathBuf::from);
        }
    }
    None
}

fn main() -> ExitCode {
    let Some(vault) = vault_arg() else {
        eprintln!("usage: doki-mcp --vault <folder>");
        return ExitCode::from(2);
    };
    // Windows 에서 `\\?\` 꼴을 피한다 — 도구 답에 그 꼴이 실리지 않게
    let Ok(vault) = dunce::canonicalize(&vault) else {
        eprintln!(
            "doki-mcp: the vault folder does not exist: {}",
            vault.display()
        );
        return ExitCode::from(2);
    };
    let runtime = match tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
    {
        Ok(rt) => rt,
        Err(err) => {
            eprintln!("doki-mcp: {err}");
            return ExitCode::FAILURE;
        }
    };
    let served = runtime.block_on(async {
        let service = VaultServer::new(&vault).serve(stdio()).await?;
        service.waiting().await?;
        Ok::<_, Box<dyn std::error::Error>>(())
    });
    match served {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("doki-mcp: {err}");
            ExitCode::FAILURE
        }
    }
}
