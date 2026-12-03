//! 줄 단위 비교(Electron 판 `shared/line-diff.ts`) — AI 가 고친 문서를 고친 곳(hunk)으로 나눠 하나씩 두거나 되돌린다.
//! 노트 크기(수천 줄)를 전제로 한 LCS 다 — 앞뒤 같은 줄을 먼저 떼고 가운데만 견준다. ui-hangul-ignore: 개발자 주석

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineHunk {
    /// 새 글에서 이 고친 곳이 시작하는 줄(0부터) — 더한 줄이 없으면 지운 자리
    pub start: usize,
    /// 옛 글에서 시작하는 줄(0부터)
    pub old_start: usize,
    pub removed: Vec<String>,
    pub added: Vec<String>,
}

/// 가운데 표가 이보다 크면 한 덩어리로 본다 — 메모리를 지킨다
const MAX_CELLS: usize = 4_000_000;

pub fn split_lines(text: &str) -> Vec<&str> {
    text.split('\n').collect()
}

pub fn line_hunks(before: &str, after: &str) -> Vec<LineHunk> {
    let a = split_lines(before);
    let b = split_lines(after);
    let mut head = 0;
    while head < a.len() && head < b.len() && a[head] == b[head] {
        head += 1;
    }
    let mut tail = 0;
    while tail < a.len() - head
        && tail < b.len() - head
        && a[a.len() - 1 - tail] == b[b.len() - 1 - tail]
    {
        tail += 1;
    }
    let mid_a = &a[head..a.len() - tail];
    let mid_b = &b[head..b.len() - tail];
    if mid_a.is_empty() && mid_b.is_empty() {
        return Vec::new();
    }
    let owned = |lines: &[&str]| lines.iter().map(|l| (*l).to_string()).collect::<Vec<_>>();
    let (n, m) = (mid_a.len(), mid_b.len());
    if n == 0 || m == 0 || (n + 1).saturating_mul(m + 1) > MAX_CELLS {
        return vec![LineHunk {
            start: head,
            old_start: head,
            removed: owned(mid_a),
            added: owned(mid_b),
        }];
    }
    // lcs[i][j] = mid_a[i..] 와 mid_b[j..] 의 가장 긴 공통 줄 수
    let width = m + 1;
    let mut lcs = vec![0u32; (n + 1) * width];
    for i in (0..n).rev() {
        for j in (0..m).rev() {
            lcs[i * width + j] = if mid_a[i] == mid_b[j] {
                lcs[(i + 1) * width + j + 1] + 1
            } else {
                lcs[(i + 1) * width + j].max(lcs[i * width + j + 1])
            };
        }
    }
    let mut hunks: Vec<LineHunk> = Vec::new();
    let mut open = false;
    let (mut i, mut j) = (0, 0);
    while i < n || j < m {
        if i < n && j < m && mid_a[i] == mid_b[j] {
            open = false;
            i += 1;
            j += 1;
            continue;
        }
        if !open {
            hunks.push(LineHunk {
                start: head + j,
                old_start: head + i,
                removed: Vec::new(),
                added: Vec::new(),
            });
            open = true;
        }
        let hunk = hunks.last_mut().expect("hunk just opened");
        if j < m && (i == n || lcs[i * width + j + 1] >= lcs[(i + 1) * width + j]) {
            hunk.added.push(mid_b[j].to_string());
            j += 1;
        } else {
            hunk.removed.push(mid_a[i].to_string());
            i += 1;
        }
    }
    hunks
}

/// 고친 곳 하나를 되돌린 글 — `after` 는 `line_hunks` 를 구한 그 새 글이어야 한다
pub fn revert_hunk(after: &str, hunk: &LineHunk) -> String {
    let mut lines: Vec<String> = split_lines(after).into_iter().map(str::to_string).collect();
    let end = (hunk.start + hunk.added.len()).min(lines.len());
    lines.splice(hunk.start.min(end)..end, hunk.removed.iter().cloned());
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_text_has_no_hunks() {
        assert!(line_hunks("a\nb", "a\nb").is_empty());
    }

    #[test]
    fn two_apart_edits_are_two_hunks_and_a_changed_line_carries_both_sides() {
        let hunks = line_hunks("a\nb\nc\nd\ne", "a\nB\nc\nd\ne\nf");
        assert_eq!(
            hunks,
            vec![
                LineHunk {
                    start: 1,
                    old_start: 1,
                    removed: vec!["b".into()],
                    added: vec!["B".into()]
                },
                LineHunk {
                    start: 5,
                    old_start: 5,
                    removed: vec![],
                    added: vec!["f".into()]
                },
            ]
        );
    }

    #[test]
    fn a_pure_deletion_adds_nothing_and_a_new_file_is_one_hunk() {
        let hunks = line_hunks("a\nb\nc", "a\nc");
        assert_eq!(
            hunks,
            vec![LineHunk {
                start: 1,
                old_start: 1,
                removed: vec!["b".into()],
                added: vec![]
            }]
        );
        let new = line_hunks("", "x\ny");
        assert_eq!(new.len(), 1);
        assert_eq!(new[0].added, vec!["x".to_string(), "y".to_string()]);
    }

    #[test]
    fn reverting_one_hunk_keeps_the_other_and_reverting_all_gives_the_old_text() {
        let before = "a\nb\nc\nd\ne";
        let after = "a\nB\nc\nd\nE\nf";
        let hunks = line_hunks(before, after);
        assert_eq!(hunks.len(), 2);
        assert_eq!(revert_hunk(after, &hunks[0]), "a\nb\nc\nd\nE\nf");
        let mut text = after.to_string();
        // 뒤에서부터 되돌리면 앞 hunk 의 줄 번호가 그대로다
        for hunk in hunks.iter().rev() {
            text = revert_hunk(&text, hunk);
        }
        assert_eq!(text, before);
    }

    #[test]
    fn a_table_past_the_limit_is_one_hunk_that_still_reverts() {
        let before: String = (0..2100).map(|i| format!("a{i}\n")).collect();
        let after: String = (0..2100).map(|i| format!("b{i}\n")).collect();
        let hunks = line_hunks(&before, &after);
        assert_eq!(hunks.len(), 1);
        assert_eq!(revert_hunk(&after, &hunks[0]), before);
    }
}
