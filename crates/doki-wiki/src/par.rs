//! 나눠 하기 — 목록을 몇 갈래 스레드로 나눠 돌리고 답은 들어온 순서로 모은다. 짧은 목록은 그대로 돈다.
//! 문서 수천 개의 stat·파싱·세기에만 쓴다(불러온 자리에서 다 끝난다). ui-hangul-ignore: 개발자 주석

use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;

const MAX_THREADS: usize = 8;
/// 이보다 짧으면 스레드를 띄우는 값이 더 든다
const MIN_ITEMS: usize = 64;
/// 한 번에 집어 가는 묶음 — 느린 코어가 큰 몫을 쥐고 있지 않게 작게
const BLOCK: usize = 32;

pub fn par_map<'a, T: Sync, R: Send>(items: &'a [T], run: impl Fn(&'a T) -> R + Sync) -> Vec<R> {
    let threads = thread::available_parallelism()
        .map_or(1, usize::from)
        .min(MAX_THREADS);
    if items.len() < MIN_ITEMS || threads < 2 {
        return items.iter().map(run).collect();
    }
    let next = AtomicUsize::new(0);
    let mut blocks: Vec<(usize, Vec<R>)> = thread::scope(|scope| {
        let workers: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let start = next.fetch_add(BLOCK, Ordering::Relaxed);
                        if start >= items.len() {
                            return done;
                        }
                        let end = (start + BLOCK).min(items.len());
                        done.push((start, items[start..end].iter().map(&run).collect()));
                    }
                })
            })
            .collect();
        workers
            .into_iter()
            .flat_map(|worker| match worker.join() {
                Ok(done) => done,
                // 나눠 돌린 일이 죽었으면 부른 쪽도 그 사유로 죽는다
                Err(panic) => std::panic::resume_unwind(panic),
            })
            .collect()
    });
    blocks.sort_unstable_by_key(|(start, _)| *start);
    blocks.into_iter().flat_map(|(_, done)| done).collect()
}

#[cfg(test)]
mod tests {
    use super::par_map;

    #[test]
    fn answers_come_back_in_order() {
        for len in [0usize, 1, 63, 64, 65, 1000] {
            let items: Vec<usize> = (0..len).collect();
            let want: Vec<usize> = items.iter().map(|n| n * 2).collect();
            assert_eq!(par_map(&items, |n| n * 2), want, "len {len}");
        }
    }
}
