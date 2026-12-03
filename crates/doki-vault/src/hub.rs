//! 폴더 허브 링크 — doki 템플릿은 `wiki/INDEX.md` 에서 링크로 닿지 않는 문서를 고아로 본다
//! (`vault_orphans.py`, `vault_verify.py` 의 도달성 검사). 앱이 `outputs/` 에 새 문서를 쓰면 그 폴더 허브
//! (`outputs/README.md`)의 `## Document Map` 에 링크 한 줄을 달아 닿게 한다. ui-hangul-ignore: 개발자 주석

use std::fs;
use std::io;
use std::path::Path;

/// doki 템플릿의 outputs 허브 — 실행 기록·남긴 답을 건다
pub const OUTPUTS_HUB: &str = "outputs/README.md";

const SECTION: &str = "## Document Map";

fn is_heading2(line: &str) -> bool {
    line.trim_start().starts_with("## ")
}

/// 허브 `hub_rel` 의 `## Document Map` 에 `- [title](target)` 을 단다. `target` 은 허브 폴더 기준 상대경로다.
/// 허브가 없으면 만들지 않고 `false`(템플릿이 아닌 보관함), 같은 대상이 이미 있으면 그대로 두고 `false`.
/// 절이 없으면 파일 끝에 절을 만든다
pub fn link_from_hub(vault: &Path, hub_rel: &str, title: &str, target: &str) -> io::Result<bool> {
    let hub = vault.join(hub_rel);
    if !hub.is_file() {
        return Ok(false);
    }
    let text = fs::read_to_string(&hub)?;
    if text.contains(&format!("]({target})")) {
        return Ok(false);
    }
    let label = title.replace('[', "\\[").replace(']', "\\]");
    let entry = format!("- [{label}]({target})");
    let lines: Vec<&str> = text.split('\n').collect();
    let next = match lines.iter().position(|l| l.trim() == SECTION) {
        None => format!("{}\n\n{SECTION}\n\n{entry}\n", text.trim_end_matches('\n')),
        Some(head) => {
            let end = (head + 1..lines.len())
                .find(|&i| is_heading2(lines[i]))
                .unwrap_or(lines.len());
            // 절 안 마지막 글줄 바로 뒤에 넣는다 — 절 끝의 빈 줄은 다음 절과의 사이로 남긴다
            let at = (head + 1..end)
                .rev()
                .find(|&i| !lines[i].trim().is_empty())
                .map_or(head + 1, |i| i + 1);
            let mut out = lines;
            out.insert(at, &entry);
            if at == head + 1 {
                out.insert(at, "");
            }
            format!("{}\n", out.join("\n").trim_end_matches('\n'))
        }
    };
    fs::write(&hub, next)?;
    Ok(true)
}
