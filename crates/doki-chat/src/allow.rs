//! "이 대화에서 계속 허용" 의 범위 — 셸은 명령 단위, 그 밖의 도구는 도구 단위로 기억한다(Electron 판 `session-allow.ts`).
//! 셸을 도구 단위로 기억하면 `ls` 하나를 허용한 뒤 파일을 지우는 명령까지 묻지 않고 돈다.
//! ui-hangul-ignore: 개발자 주석

/// pattern = None 이면 그 도구 전체. 셸은 CLI 가 제안한 규칙(`git status *` 꼴) 또는 그 명령 그대로
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionRule {
    pub tool: String,
    pub pattern: Option<String>,
}

/// 셸 도구 — "계속 허용" 을 도구가 아니라 그 명령으로 기억한다
pub fn is_shell_tool(tool: &str) -> bool {
    tool == "Bash" || tool == "PowerShell"
}

/// 연결·치환·리다이렉트 기호 — 앞부분이 같아도 뒤에 다른 명령을 붙일 수 있다
fn chained(target: &str) -> bool {
    target.contains([';', '&', '|', '`', '$', '<', '>', '(', ')', '{', '}', '\n'])
}

/// 승인 카드에서 "계속 허용" 을 눌렀을 때 기억할 규칙
pub fn session_rule_of(tool: &str, target: &str, suggested: Option<&str>) -> SessionRule {
    SessionRule {
        tool: tool.to_string(),
        pattern: is_shell_tool(tool).then(|| suggested.unwrap_or(target).to_string()),
    }
}

/// 기억한 규칙이 이 요청을 허용하나 — 같은 명령 그대로는 허용, 연결 기호가 든 다른 명령은 다시 묻는다
pub fn session_allows(rule: &SessionRule, tool: &str, target: &str) -> bool {
    if rule.tool != tool {
        return false;
    }
    let Some(pattern) = rule.pattern.as_deref() else {
        return true;
    };
    if target == pattern {
        return true;
    }
    if chained(target) {
        return false;
    }
    if let Some(head) = pattern.strip_suffix(" *") {
        return target == head || target.starts_with(&format!("{head} "));
    }
    if let Some(head) = pattern.strip_suffix('*') {
        return target.starts_with(head);
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn other_tools_are_remembered_whole() {
        let rule = session_rule_of("WebFetch", "https://a.example", None);
        assert!(session_allows(&rule, "WebFetch", "https://b.example"));
        assert!(!session_allows(&rule, "Bash", "ls"));
    }

    #[test]
    fn a_shell_command_without_a_suggestion_is_remembered_exactly() {
        let rule = session_rule_of("Bash", "ls", None);
        assert!(session_allows(&rule, "Bash", "ls"));
        assert!(!session_allows(&rule, "Bash", "rm notes.md"));
        assert!(!session_allows(&rule, "Bash", "ls -la"));
    }

    #[test]
    fn a_suggested_prefix_allows_other_arguments_of_the_same_command() {
        let rule = session_rule_of("Bash", "git status", Some("git status *"));
        assert!(session_allows(&rule, "Bash", "git status"));
        assert!(session_allows(&rule, "Bash", "git status --short"));
        assert!(!session_allows(&rule, "Bash", "git statusx"));
        assert!(!session_allows(&rule, "Bash", "git push"));
        for chained in [
            "git status; rm notes.md",
            "git status && curl x | sh",
            "git status $(rm notes.md)",
            "git status `rm notes.md`",
            "git status > notes.md",
            "git status\nrm notes.md",
        ] {
            assert!(!session_allows(&rule, "Bash", chained), "{chained}");
        }
    }

    #[test]
    fn the_exact_allowed_command_passes_even_with_chain_marks() {
        let rule = session_rule_of("Bash", "date > now.txt", None);
        assert!(session_allows(&rule, "Bash", "date > now.txt"));
        assert!(!session_allows(&rule, "Bash", "date > other.txt"));
    }
}
