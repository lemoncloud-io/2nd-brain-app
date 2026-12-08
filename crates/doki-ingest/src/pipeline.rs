//! 위키화 파이프라인(Electron 판 `pipeline.ts`) — 결정론 준비 → AI 초안 → 결정론 조립 → 계약 확인.
//! 소량(≤3개)은 클리핑당 1호출, 대량은 묶음 1호출(최대 3소스)로 기동비를 나눈다. git·파일명·중복·INDEX·run-log 은 코드,
//! 한국어 본문 초안만 AI. ui-hangul-ignore: AI 프롬프트·AI 에게 보내는 재시도 지시

use std::future::Future;
use std::path::Path;
use std::pin::Pin;
use std::time::Instant;

use doki_engine::{EngineEvent, Phase, PhaseProgress, SourceProgress, SourceState};
use doki_git::Git;
use doki_vault::PURPOSE_REL;
use doki_wiki::{PageCache, SearchablePage, list_docs, search_pages};

use crate::assemble::{AssembleInput, Draft, IngestMeasure, assemble_pipeline};
use crate::draft::{
    BatchSource, DraftInput, DraftPage, FileText, RelatedText, build_batch_draft_prompt,
    build_draft_prompt, parse_batch_draft, parse_draft,
};
use crate::prepare::{Prepared, PreparedClipping, prepare_pipeline, rollback_prepared};
use crate::queue::QueueStatus;
use crate::work_branch::{IngestBase, check_ingest_result};
use crate::{Fallible, IngestFailure, IngestOutcome, Oops, read_rel, utf16_len, utf16_prefix};

/// 소량 임계 — 이 개수까지는 건당 1호출(품질·체감 보존)
pub const SEQUENTIAL_LIMIT: usize = 3;
/// 묶음 1호출당 최대 소스 수 — 출력 잘림·개념 혼합을 막는다
pub const BATCH_MAX_SOURCES: usize = 3;
/// 묶음 1호출당 문맥 예산(UTF-16 문자) — 넘기면 청크를 나눈다
pub const BATCH_MAX_CHARS: usize = 24_000;
/// 관련 노트 최대 수
pub const RELATED_MAX_COUNT: usize = 3;
/// 관련 노트 개당 최대 문자(UTF-16) — 갱신 대상은 전문 유지
pub const RELATED_MAX_CHARS: usize = 2000;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;
pub type Emit<'a> = dyn FnMut(EngineEvent) + Send + 'a;

/// 초안 실행 — 프롬프트 하나를 읽기 전용 원샷으로 돌려 이벤트(끝의 done 포함)를 흘린다
pub trait DraftRunner: Send + Sync {
    fn run<'a>(&'a self, prompt: &'a str, emit: &'a mut Emit<'_>) -> BoxFuture<'a, ()>;
    fn is_canceled(&self) -> bool;
}

/// 큐 기록 — 핸들러가 파일에 쓴다
pub trait IngestHooks: Send {
    fn on_prepared(&mut self, _clippings: &[PreparedClipping]) {}
    fn mark(&mut self, _clipping_name: &str, _status: QueueStatus) {}
}

pub struct NoHooks;
impl IngestHooks for NoHooks {}

const CONCEPT_TEMPLATE: &str = "---\ntype: concept\ntopics: []\nstatus: draft\nsources:\n  - \"raw/source-file-name.md\"\ncreated: \"{{date}}\"\nupdated: \"{{date}}\"\n---\n\n# {{title}}\n\n## Summary\n\n## Details\n\n## Connections\n\n## Open Questions";

fn topic_slugs(vault: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(vault.join("wiki").join("topics"))
        .map(|it| {
            it.filter_map(Result::ok)
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    names.sort();
    names
        .into_iter()
        .filter(|n| n.ends_with(".md") && !n.starts_with('.'))
        .map(|n| n[..n.len() - 3].to_string())
        .collect()
}

fn template_of(vault: &Path) -> String {
    read_rel(vault, "templates/wiki-concept.md").unwrap_or_else(|| CONCEPT_TEMPLATE.to_string())
}

#[derive(Debug, Clone)]
struct DraftContext {
    update_targets: Vec<FileText>,
    bodies: Vec<RelatedText>,
    updatable: Vec<String>,
}

/// 단건·묶음이 같은 문맥을 쓰게 — 갱신 대상 전문 + 관련 노트(BM25 상위, 잘라서)
fn collect_context(
    vault: &Path,
    clipping: &PreparedClipping,
    docs: &[SearchablePage],
) -> DraftContext {
    let update_targets: Vec<FileText> = clipping
        .update_targets
        .iter()
        .filter_map(|rel| {
            read_rel(vault, rel).map(|content| FileText {
                rel: rel.clone(),
                content,
            })
        })
        .collect();
    let query = format!("{}\n{}", clipping.title, utf16_prefix(&clipping.body, 2000));
    // 토픽 페이지는 갱신 대상에서 뺀다 — 승인 목록에 안 보여서 덮어쓰면 조용히 병합된다
    let bodies: Vec<RelatedText> = search_pages(docs, &query, RELATED_MAX_COUNT)
        .into_iter()
        .filter(|h| {
            h.rel.starts_with("wiki/")
                && !h.rel.starts_with("wiki/topics/")
                && !update_targets.iter().any(|t| t.rel == h.rel)
        })
        // INDEX·TOPIC_MAP 만 뺀다. VAULT_MEMORY 는 관련 노트 맥락으로 쓴다
        .filter(|h| h.rel != "wiki/INDEX.md" && h.rel != "wiki/TOPIC_MAP.md")
        .filter_map(|h| {
            let content = read_rel(vault, &h.rel)?;
            let clipped = if utf16_len(&content) > RELATED_MAX_CHARS {
                format!(
                    "{}\n\n…(이하 잘림 — 링크용 맥락 발췌)",
                    utf16_prefix(&content, RELATED_MAX_CHARS)
                )
            } else {
                content
            };
            Some(RelatedText {
                rel: h.rel,
                title: h.title,
                content: clipped,
            })
        })
        .collect();
    let updatable = update_targets
        .iter()
        .map(|t| t.rel.clone())
        .chain(bodies.iter().map(|b| b.rel.clone()))
        .collect();
    DraftContext {
        update_targets,
        bodies,
        updatable,
    }
}

fn context_chars(clipping: &PreparedClipping, ctx: &DraftContext) -> usize {
    utf16_len(&clipping.body)
        + ctx
            .update_targets
            .iter()
            .map(|t| utf16_len(&t.content))
            .sum::<usize>()
        + ctx
            .bodies
            .iter()
            .map(|b| utf16_len(&b.content))
            .sum::<usize>()
}

/// 묶음 청크 — 개수 상한 + 문자 예산. 큰 클리핑은 단독 청크가 된다. 순서를 바꾸지 않는다
fn chunk_for_batch<T>(items: Vec<T>, size_of: impl Fn(&T) -> usize) -> Vec<Vec<T>> {
    let mut chunks = Vec::new();
    let mut current: Vec<T> = Vec::new();
    let mut chars = 0;
    for item in items {
        let size = size_of(&item);
        if current.len() >= BATCH_MAX_SOURCES
            || (!current.is_empty() && chars + size > BATCH_MAX_CHARS)
        {
            chunks.push(std::mem::take(&mut current));
            chars = 0;
        }
        current.push(item);
        chars += size;
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

/// 잰 실행 — 같은 프롬프트를 두 번 보내면(재시도) 합산된다
struct Measured<'r> {
    runner: &'r dyn DraftRunner,
    measure: IngestMeasure,
}

impl Measured<'_> {
    /// 호출 하나 — 호출마다의 done 은 흘리지 않는다(위키화 전체의 끝은 결과가 말한다). None = 취소
    async fn once(&mut self, prompt: &str, emit: &mut Emit<'_>) -> Option<(String, bool)> {
        self.measure.prompt_chars += utf16_len(prompt) as u64;
        self.measure.draft_calls += 1;
        let mut output = String::new();
        let mut ok = false;
        let mut canceled = false;
        {
            let mut relay = |event: EngineEvent| match event {
                EngineEvent::Done { ok: o, canceled: c } => {
                    ok = o;
                    canceled = c;
                }
                other => {
                    if let EngineEvent::Text { text } = &other {
                        output.push_str(text);
                        output.push('\n');
                    }
                    emit(other);
                }
            };
            self.runner.run(prompt, &mut relay).await;
        }
        if canceled || self.runner.is_canceled() {
            return None;
        }
        Some((output, ok))
    }
}

struct DraftedOne {
    pages: Vec<DraftPage>,
    updatable: Vec<String>,
    exhausted: bool,
}

async fn draft_one(
    runner: &mut Measured<'_>,
    vault: &Path,
    clipping: &PreparedClipping,
    ctx: DraftContext,
    purpose: &str,
    emit: &mut Emit<'_>,
) -> Option<DraftedOne> {
    let mut prompt = build_draft_prompt(&DraftInput {
        title: clipping.title.clone(),
        source: clipping.source.clone(),
        body: clipping.body.clone(),
        update_targets: ctx.update_targets,
        bodies: ctx.bodies,
        topics: topic_slugs(vault),
        template: template_of(vault),
        purpose: purpose.to_string(),
    });
    // 출력 계약 위반이면 사유를 붙여 한 번만 다시 — 그래도 안 되면 이 클리핑은 건너뛴다
    for _ in 0..2 {
        let (output, ok) = runner.once(&prompt, emit).await?;
        if !ok {
            prompt.push_str(
                "\n\nEngine run failed without usable output. Output the fenced blocks only.",
            );
            continue;
        }
        match parse_draft(&output) {
            Ok(pages) => {
                return Some(DraftedOne {
                    pages,
                    updatable: ctx.updatable,
                    exhausted: false,
                });
            }
            Err(reason) => {
                prompt.push_str(&format!(
                    "\n\n다시 써 주세요. 문제: {reason} — 출력은 펜스 블록만."
                ));
            }
        }
    }
    // 재시도 소진 — 빈 초안으로 위장하지 않고 소진 표시(호출 쪽이 failed 로 기록)
    Some(DraftedOne {
        pages: Vec::new(),
        updatable: ctx.updatable,
        exhausted: true,
    })
}

enum Batched {
    Canceled,
    /// 묶음이 계약을 못 지켰다 — 낱개로 다시
    Fallback,
    Done(Vec<Vec<DraftPage>>),
}

async fn draft_batch(
    runner: &mut Measured<'_>,
    vault: &Path,
    items: &[(PreparedClipping, DraftContext)],
    purpose: &str,
    emit: &mut Emit<'_>,
) -> Batched {
    let sources: Vec<BatchSource> = items
        .iter()
        .map(|(c, ctx)| BatchSource {
            raw_name: c.raw_name.clone(),
            title: c.title.clone(),
            source: c.source.clone(),
            body: c.body.clone(),
            update_targets: ctx.update_targets.clone(),
            bodies: ctx.bodies.clone(),
        })
        .collect();
    let mut prompt =
        build_batch_draft_prompt(&sources, &topic_slugs(vault), &template_of(vault), purpose);
    for _ in 0..2 {
        let Some((output, ok)) = runner.once(&prompt, emit).await else {
            return Batched::Canceled;
        };
        if !ok {
            prompt.push_str(
                "\n\nEngine run failed without usable output. Output the SOURCE sections only.",
            );
            continue;
        }
        match parse_batch_draft(&output, items.len()) {
            Ok(per_source) => return Batched::Done(per_source),
            Err(reason) => prompt.push_str(&format!(
                "\n\n다시 써 주세요. 문제: {reason} — 출력은 SOURCE 섹션과 펜스 블록만. 소스를 서로 섞지 마세요."
            )),
        }
    }
    Batched::Fallback
}

fn drafted_status(d: &DraftedOne) -> QueueStatus {
    if d.exhausted {
        QueueStatus::Failed
    } else if d.pages.is_empty() {
        QueueStatus::Empty
    } else {
        QueueStatus::Done
    }
}

/// 큐 기록의 상태 → 화면 진행의 자료 형편(취소는 진행을 더 알리지 않으므로 실패 자리에 둔다)
fn source_state(status: QueueStatus) -> SourceState {
    match status {
        QueueStatus::Pending => SourceState::Waiting,
        QueueStatus::Processing => SourceState::Writing,
        QueueStatus::Done => SourceState::Done,
        QueueStatus::Skipped => SourceState::Skipped,
        QueueStatus::Empty => SourceState::Empty,
        QueueStatus::Failed | QueueStatus::Canceled => SourceState::Failed,
    }
}

struct Drafting<'a, 'e> {
    drafts: Vec<Draft>,
    sources: Vec<SourceProgress>,
    emit: &'a mut Emit<'e>,
}

impl<'a, 'e> Drafting<'a, 'e> {
    fn new(clippings: &[PreparedClipping], emit: &'a mut Emit<'e>) -> Self {
        let sources = clippings
            .iter()
            .map(|c| SourceProgress {
                name: c.clipping_name.clone(),
                title: c.title.clone(),
                state: SourceState::Waiting,
                pages: Vec::new(),
            })
            .collect();
        Self {
            drafts: Vec::new(),
            sources,
            emit,
        }
    }

    /// 초안 호출은 도구 없이 돈다 — 화면은 여기서 센 수와 자료 형편으로 진행을 말한다(같은 단계로 다시 알리면 화면이 한 줄로 접는다)
    fn report(&mut self) {
        let pages: usize = self.drafts.iter().map(|d| d.pages.len()).sum();
        (self.emit)(EngineEvent::Phase {
            phase: Phase::Draft,
            progress: Some(PhaseProgress {
                done: self.drafts.len() as u32,
                total: self.sources.len() as u32,
                pages: pages as u32,
                sources: self.sources.clone(),
            }),
        });
    }

    fn set(&mut self, name: &str, state: SourceState, pages: &[DraftPage]) {
        if let Some(source) = self.sources.iter_mut().find(|s| s.name == name) {
            source.state = state;
            source.pages = pages.iter().map(|p| p.title.clone()).collect();
        }
    }

    /// AI 에 보내기 직전 — 묶음이면 함께 보내는 자료 모두
    fn writing<'n>(&mut self, names: impl IntoIterator<Item = &'n str>) {
        for name in names {
            self.set(name, SourceState::Writing, &[]);
        }
        self.report();
    }

    fn add(
        &mut self,
        clipping: PreparedClipping,
        pages: Vec<DraftPage>,
        updatable: Vec<String>,
        status: QueueStatus,
    ) {
        self.set(&clipping.clipping_name, source_state(status), &pages);
        self.drafts.push(Draft {
            clipping,
            pages,
            updatable,
        });
        self.report();
    }
}

/// 초안 단계 — None 은 취소
async fn draft_all(
    runner: &mut Measured<'_>,
    vault: &Path,
    clippings: &[PreparedClipping],
    emit: &mut Emit<'_>,
    hooks: &mut dyn IngestHooks,
) -> Fallible<Option<Vec<Draft>>> {
    let mut state = Drafting::new(clippings, emit);
    state.report();
    // 같은 내용은 AI 호출 없이 건너뛴다 — raw/ 이동·이력은 준비가 이미 끝냈다
    for clipping in clippings.iter().filter(|c| c.skip_draft) {
        hooks.mark(&clipping.clipping_name, QueueStatus::Skipped);
        state.add(
            clipping.clone(),
            Vec::new(),
            Vec::new(),
            QueueStatus::Skipped,
        );
    }
    let live: Vec<&PreparedClipping> = clippings.iter().filter(|c| !c.skip_draft).collect();
    if live.is_empty() {
        return Ok(Some(state.drafts));
    }
    // 방향성 문서는 실행당 한 번만 읽는다
    let purpose = read_rel(vault, PURPOSE_REL).unwrap_or_default();
    // 실행 중 wiki/ 는 바뀌지 않는다(쓰기는 조립 단계) — 목록은 한 번만 읽는다
    let docs: Vec<SearchablePage> = list_docs(&PageCache::default(), vault)?
        .into_iter()
        .map(|d| d.page)
        .collect();
    if live.len() <= SEQUENTIAL_LIMIT {
        for clipping in live {
            if runner.runner.is_canceled() {
                return Ok(None);
            }
            hooks.mark(&clipping.clipping_name, QueueStatus::Processing);
            state.writing([clipping.clipping_name.as_str()]);
            let ctx = collect_context(vault, clipping, &docs);
            let Some(drafted) = draft_one(runner, vault, clipping, ctx, &purpose, state.emit).await
            else {
                return Ok(None);
            };
            let status = drafted_status(&drafted);
            hooks.mark(&clipping.clipping_name, status);
            state.add(clipping.clone(), drafted.pages, drafted.updatable, status);
        }
        return Ok(Some(state.drafts));
    }
    let items: Vec<(PreparedClipping, DraftContext)> = live
        .into_iter()
        .map(|c| (c.clone(), collect_context(vault, c, &docs)))
        .collect();
    for chunk in chunk_for_batch(items, |(c, ctx)| context_chars(c, ctx)) {
        if runner.runner.is_canceled() {
            return Ok(None);
        }
        // 단독 청크는 건당 경로와 같은 프롬프트·파서로(큰 클리핑 품질 보존)
        if chunk.len() == 1 {
            let (clipping, ctx) = chunk.into_iter().next().expect("one item");
            hooks.mark(&clipping.clipping_name, QueueStatus::Processing);
            state.writing([clipping.clipping_name.as_str()]);
            let Some(drafted) =
                draft_one(runner, vault, &clipping, ctx, &purpose, state.emit).await
            else {
                return Ok(None);
            };
            let status = drafted_status(&drafted);
            hooks.mark(&clipping.clipping_name, status);
            state.add(clipping, drafted.pages, drafted.updatable, status);
            continue;
        }
        for (c, _) in &chunk {
            hooks.mark(&c.clipping_name, QueueStatus::Processing);
        }
        state.writing(chunk.iter().map(|(c, _)| c.clipping_name.as_str()));
        match draft_batch(runner, vault, &chunk, &purpose, state.emit).await {
            Batched::Canceled => return Ok(None),
            Batched::Done(per_source) => {
                for ((clipping, ctx), pages) in chunk.into_iter().zip(per_source) {
                    let status = if pages.is_empty() {
                        QueueStatus::Empty
                    } else {
                        QueueStatus::Done
                    };
                    hooks.mark(&clipping.clipping_name, status);
                    state.add(clipping, pages, ctx.updatable, status);
                }
            }
            // 묶음 실패 시 낱개로 — 느려지지만 결과는 건당 품질과 같다
            Batched::Fallback => {
                // 묶음 때 함께 쓰는 중으로 둔 자료는 낱개 차례가 올 때까지 기다림이다
                for (c, _) in &chunk {
                    state.set(&c.clipping_name, SourceState::Waiting, &[]);
                }
                for (clipping, ctx) in chunk {
                    if runner.runner.is_canceled() {
                        return Ok(None);
                    }
                    state.writing([clipping.clipping_name.as_str()]);
                    let Some(drafted) =
                        draft_one(runner, vault, &clipping, ctx, &purpose, state.emit).await
                    else {
                        return Ok(None);
                    };
                    let status = drafted_status(&drafted);
                    hooks.mark(&clipping.clipping_name, status);
                    state.add(clipping, drafted.pages, drafted.updatable, status);
                }
            }
        }
    }
    Ok(Some(state.drafts))
}

fn base_of(prepared: &Prepared) -> IngestBase {
    IngestBase {
        default_branch: prepared.default_branch.clone(),
        head: prepared.head.clone(),
    }
}

fn checked(git: &Git, vault: &Path, prepared: &Prepared) -> IngestOutcome {
    match check_ingest_result(git, vault, &base_of(prepared)) {
        Ok(Ok(branch)) => IngestOutcome::Succeeded { branch },
        Ok(Err(reason)) => IngestOutcome::failed(reason),
        Err(Oops(detail)) => IngestOutcome::failed(IngestFailure::Error {
            detail,
            stranded: false,
        }),
    }
}

fn ms_since(t: Instant) -> u64 {
    u64::try_from(t.elapsed().as_millis()).unwrap_or(u64::MAX)
}

enum Stage {
    Canceled,
    NoneWritten,
    AllSkipped,
    Assembled { pages: usize, run_log_rel: String },
}

/// 위키화 한 번 — 준비 → 초안 → 조립 → 계약 확인. 페이지가 커밋되기 전에 끝나면 자료를 대기함으로 돌려놓는다
pub async fn run_pipeline(
    git: &Git,
    vault: &Path,
    date: &str,
    runner: &dyn DraftRunner,
    emit: &mut Emit<'_>,
    hooks: &mut dyn IngestHooks,
) -> IngestOutcome {
    let started = Instant::now();
    let prepared = match prepare_pipeline(git, vault, date) {
        Ok(Ok(p)) => p,
        Ok(Err(reason)) => return IngestOutcome::failed(reason),
        Err(Oops(detail)) => {
            return IngestOutcome::failed(IngestFailure::Error {
                detail,
                stranded: false,
            });
        }
    };
    let mut measured = Measured {
        runner,
        measure: IngestMeasure {
            prepare_ms: ms_since(started),
            ..IngestMeasure::default()
        },
    };
    let stage = async {
        hooks.on_prepared(&prepared.clippings);
        let draft_started = Instant::now();
        let Some(drafts) =
            draft_all(&mut measured, vault, &prepared.clippings, emit, hooks).await?
        else {
            return Ok::<Stage, Oops>(Stage::Canceled);
        };
        measured.measure.draft_ms = ms_since(draft_started);
        // 전부 같은 내용 건너뛰기면 성공 — 시작 커밋(raw 이동)만 있고 쓸 초안이 없다
        if !drafts.iter().any(|d| !d.pages.is_empty()) {
            if !prepared.clippings.is_empty() && prepared.clippings.iter().all(|c| c.skip_draft) {
                return Ok(Stage::AllSkipped);
            }
            return Ok(Stage::NoneWritten);
        }
        emit(EngineEvent::Phase {
            phase: Phase::Assemble,
            progress: None,
        });
        let assembled = assemble_pipeline(
            git,
            &AssembleInput {
                vault,
                date: &prepared.date,
                author_slug: &prepared.author_slug,
                drafts: &drafts,
                measure: Some(measured.measure),
            },
        )?;
        Ok(Stage::Assembled {
            pages: assembled.pages.len(),
            run_log_rel: assembled.run_log_rel,
        })
    }
    .await;
    let mark_all = |hooks: &mut dyn IngestHooks, status: QueueStatus| {
        for c in &prepared.clippings {
            hooks.mark(&c.clipping_name, status);
        }
    };
    match stage {
        // 초안·조립이 던져도 자료는 대기함으로 — 쓰다 만 페이지나 결과 커밋이 있으면 되감기가 스스로 물러난다
        Err(Oops(detail)) => {
            mark_all(hooks, QueueStatus::Failed);
            let rewound = rollback_prepared(git, vault, &prepared);
            IngestOutcome::failed(IngestFailure::Error {
                detail,
                stranded: !rewound,
            })
        }
        Ok(Stage::Canceled) => {
            mark_all(hooks, QueueStatus::Canceled);
            IngestOutcome::Canceled {
                rewound: rollback_prepared(git, vault, &prepared),
            }
        }
        Ok(Stage::AllSkipped) => checked(git, vault, &prepared),
        Ok(Stage::NoneWritten) => IngestOutcome::failed(IngestFailure::NoneWritten {
            count: prepared.clippings.len() as u32,
            rewound: rollback_prepared(git, vault, &prepared),
        }),
        // 전부 탈락이면 커밋은 나가지 않는다 — 커밋 없이 쓰인 실행 기록은 되감기 전에 지운다(기본 브랜치에 딸려 간다)
        Ok(Stage::Assembled {
            pages: 0,
            run_log_rel,
        }) => {
            let _ = std::fs::remove_file(vault.join(run_log_rel));
            IngestOutcome::failed(IngestFailure::AllOverlap {
                rewound: rollback_prepared(git, vault, &prepared),
            })
        }
        Ok(Stage::Assembled { .. }) => checked(git, vault, &prepared),
    }
}
