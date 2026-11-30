// 그래프·구조 점검·링크 없는 언급 대조표 — Rust 판(`crates/doki-wiki/tests/graph_lint_parity.rs`)이 같은 픽스처 볼트로
// 같은 답을 내는지 본다. 이 테스트가 TS 의 답을 기대값 파일과 비교하고, DOKI_PARITY_WRITE=1 이면 기대값 파일을 다시 쓴다
import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { WikiService } from './wiki-service'
import { buildGraph } from '../../shared/wiki/graph'

const FIXTURES = join(__dirname, '../../../crates/doki-wiki/tests/fixtures')
const VAULT = join(FIXTURES, 'parity-vault')
const EXPECTED = join(FIXTURES, 'graph-lint-parity.json')

const snapshot = async (): Promise<unknown> => {
  const graphPages = WikiService.listGraphPages(VAULT)
  // 묶음(Louvain)은 화면 몫이라 대조하지 않는다 — 점·선만
  const graph = buildGraph(graphPages, () => 0.5)
  const { structure } = await WikiService.lint(VAULT, {
    verify: () => Promise.resolve({ status: 'pass' })
  })
  const rels = [
    ...WikiService.list(VAULT).map((p) => p.rel),
    'projects/doki/README.md',
    'README.md'
  ]
  const mentions = rels
    .map((rel) => ({ rel, mentions: WikiService.unlinkedMentions(VAULT, rel) }))
    .filter((m) => m.mentions.length > 0)
  return JSON.parse(
    JSON.stringify({
      graphPages,
      nodes: graph.nodes.map(({ key, rel, label, ghost }) => ({ key, rel, label, ghost })),
      edges: graph.edges,
      structure: structure.map((f) =>
        f.kind === 'broken-link'
          ? { kind: f.kind, rel: f.rel, line: f.line, target: f.target }
          : { kind: f.kind, rel: f.rel }
      ),
      mentions
    })
  )
}

describe('그래프·구조 점검·언급 대조표', () => {
  it('TS 의 답이 Rust 판이 읽는 기대값 파일과 같다', async () => {
    const actual = await snapshot()
    if (process.env.DOKI_PARITY_WRITE === '1') {
      writeFileSync(EXPECTED, `${JSON.stringify(actual, null, 2)}\n`)
    }
    expect(actual).toEqual(JSON.parse(readFileSync(EXPECTED, 'utf8')))
  })
})
