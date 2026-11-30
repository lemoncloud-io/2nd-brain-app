// 위키화 대조표 — Rust 판(`crates/doki-ingest/tests/ingest_parity.rs`)이 같은 입력으로 같은 답을 내는지 본다:
// raw 파일명 정규화, 초안·묶음 초안 프롬프트, 초안·묶음 초안 파싱. 이 테스트가 TS 의 답을 기대값 파일과 비교하고,
// DOKI_PARITY_WRITE=1 이면 기대값 파일을 다시 쓴다
// ui-hangul-ignore: 대조 입력(볼트에 남는 글·AI 프롬프트 재료)
import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import {
  buildBatchDraftPrompt,
  buildDraftPrompt,
  parseBatchDraft,
  parseDraft,
  type BatchDraftSource,
  type DraftInput
} from './draft-prompt'
import { normalizeRawName } from './raw-name'

const EXPECTED = join(__dirname, '../../../crates/doki-ingest/tests/fixtures/ingest-parity.json')

/** 조합형(NFD) 한글 — macOS 파일 이름이 이렇게 온다 */
const jamo = String.fromCharCode(0x1100, 0x1161, 0x11a8)

const RAW_NAMES: Array<{ original: string; taken: string[] }> = [
  { original: 'Back Pressure.md', taken: [] },
  { original: 'He said “hi” — it’s fine….md', taken: [] },
  { original: 'a<b>c:d"e/f\\g|h?i*j.md', taken: [] },
  { original: '🚀 Launch 👨‍👩‍👧 day 1️⃣.md', taken: [] },
  { original: '  spaced   out   name  .md', taken: [] },
  { original: 'trailing dots....md', taken: [] },
  { original: 'con.md', taken: [] },
  { original: 'LPT1', taken: [] },
  { original: '🎉.md', taken: [] },
  { original: '.md', taken: [] },
  { original: 'note.md', taken: ['note.md', 'note-1.md'] },
  { original: 'Note.md', taken: ['note.md'] },
  { original: `${jamo} 한글 NFD.md`.normalize('NFD'), taken: [] },
  { original: `${'word '.repeat(40)}end.md`, taken: [] },
  { original: `${'가'.repeat(60)}.md`, taken: [] },
  { original: `${'a'.repeat(116)}.md`, taken: [`${'a'.repeat(116)}.md`] },
  { original: 'tab\tand\nnewline.md', taken: [] }
]

const purposeLong = `# 방향\n\n${'긴 방향 문장. '.repeat(300)}`

const DRAFT_INPUTS: DraftInput[] = [
  {
    title: '백프레셔',
    source: 'https://example.com/bp',
    body: '큐가 넘치면 생산자를 늦춘다.',
    updateTargets: [],
    bodies: [],
    topics: [],
    template: '---\ntype: concept\n---\n# {{title}}',
    purpose: ''
  },
  {
    title: 'Rate limit',
    body: 'Token bucket.',
    updateTargets: [{ rel: 'wiki/rate-limit.md', content: '# Rate limit\n\nold' }],
    bodies: [{ rel: 'wiki/queue.md', title: 'Queue', content: '# Queue\n\nfifo' }],
    topics: ['networking', 'systems'],
    template: 'T',
    purpose: purposeLong
  },
  {
    title: '😀 emoji',
    source: undefined,
    body: 'x'.repeat(10),
    updateTargets: [],
    bodies: [{ rel: 'wiki/a.md', title: 'A', content: 'a' }],
    topics: ['t'],
    template: '',
    purpose: '# short purpose'
  }
]

const BATCH: Array<{
  sources: BatchDraftSource[]
  topics: string[]
  template: string
  purpose?: string
}> = [
  {
    sources: [
      {
        rawName: 'a.md',
        title: 'A',
        source: 'https://a',
        body: 'aa',
        updateTargets: [],
        bodies: []
      },
      {
        rawName: 'b.md',
        title: 'B',
        body: 'bb',
        updateTargets: [{ rel: 'wiki/b.md', content: '# B' }],
        bodies: [{ rel: 'wiki/c.md', title: 'C', content: '# C' }]
      }
    ],
    topics: ['x'],
    template: 'TPL',
    purpose: purposeLong
  },
  {
    sources: [{ rawName: 'only.md', title: 'Only', body: 'o', updateTargets: [], bodies: [] }],
    topics: [],
    template: ''
  }
]

const page = (rel: string, fm: string, body: string): string =>
  `@@ ${rel}\n---\n${fm}\n---\n${body}\n`
const FM = 'type: concept\ntopics: []\nstatus: draft'

const DRAFTS: string[] = [
  '```\n' +
    page(
      'wiki/back-pressure.md',
      'type: concept\ntopics: [systems]\nstatus: draft',
      '# 백프레셔\n\n## Summary\n\n늦춘다.'
    ) +
    '```',
  page('wiki/a.md', 'type: tool\ntopics: []\nstatus: stub', '# A') +
    page('wiki/b.md', 'type: model\ntopics:\n  - x\n  - y\nstatus: complete', '# B\n\nbody'),
  'no blocks here',
  page('wiki/Bad_Slug.md', FM, '# Bad'),
  page('wiki/a.md', 'type: unknown\ntopics: []\nstatus: draft', '# A'),
  page('wiki/a.md', 'type: concept\ntopics: []\nstatus: weird', '# A'),
  page('wiki/a.md', FM, 'no title line'),
  '@@ wiki/a.md\nno frontmatter\n# A',
  page('raw/a.md', FM, '# A'),
  page('wiki/topics/a.md', FM, '# A'),
  page('wiki/a.md', FM, '# A') + page('wiki/a.md', FM, '# A again'),
  page('wiki/a', FM, '# A')
]

const BATCH_DRAFTS: Array<{ output: string; expected: number }> = [
  {
    output: `## SOURCE 1: a.md\n${page('wiki/a.md', FM, '# A')}\n## SOURCE 2: b.md\n${page('wiki/b.md', FM, '# B')}`,
    expected: 2
  },
  {
    output: '## SOURCE 1: a.md\n\n## SOURCE 2: b.md\n' + page('wiki/b.md', FM, '# B'),
    expected: 2
  },
  { output: page('wiki/a.md', FM, '# A'), expected: 1 },
  { output: '## SOURCE 1: a\n## SOURCE 1: a\n', expected: 1 },
  { output: '## SOURCE 1: a\n', expected: 2 },
  { output: '## SOURCE 1: a\n## SOURCE 3: c\n', expected: 2 },
  { output: '## SOURCE 1: a\n## SOURCE 2: b\n## SOURCE 3: c\n', expected: 2 },
  {
    output: `## SOURCE 2: b\n${page('wiki/b.md', FM, '# B')}## SOURCE 1: a\n${page('wiki/a.md', FM, '# A')}`,
    expected: 2
  },
  {
    output: `## SOURCE 1: a\n${page('wiki/same.md', FM, '# S')}## SOURCE 2: b\n${page('wiki/same.md', FM, '# S2')}`,
    expected: 2
  },
  { output: '## SOURCE 1: a\nno blocks', expected: 1 }
]

const snapshot = (): unknown =>
  JSON.parse(
    JSON.stringify({
      rawNames: RAW_NAMES.map((c) => ({
        ...c,
        name: normalizeRawName(c.original, new Set(c.taken))
      })),
      draftPrompts: DRAFT_INPUTS.map((input) => ({
        input: { ...input, source: input.source ?? null, purpose: input.purpose ?? '' },
        prompt: buildDraftPrompt(input)
      })),
      batchPrompts: BATCH.map((b) => ({
        sources: b.sources.map((s) => ({ ...s, source: s.source ?? null })),
        topics: b.topics,
        template: b.template,
        purpose: b.purpose ?? '',
        prompt: buildBatchDraftPrompt(b.sources, b.topics, b.template, b.purpose)
      })),
      drafts: DRAFTS.map((output) => ({ output, result: parseDraft(output) })),
      batchDrafts: BATCH_DRAFTS.map((b) => ({
        ...b,
        result: parseBatchDraft(b.output, b.expected)
      }))
    })
  )

describe('위키화 대조표', () => {
  it('TS 답이 기대값 파일과 같다', () => {
    const actual = snapshot()
    if (process.env.DOKI_PARITY_WRITE === '1') {
      writeFileSync(EXPECTED, `${JSON.stringify(actual, null, 2)}\n`)
    }
    expect(actual).toEqual(JSON.parse(readFileSync(EXPECTED, 'utf8')))
  })
})
