// 검색·파싱 대조표 — Rust 판(`crates/doki-wiki/tests/search_parity.rs`)이 같은 픽스처 볼트로 같은 답을 내는지 본다.
// 이 테스트가 TS 의 답을 기대값 파일과 비교하고, DOKI_PARITY_WRITE=1 이면 기대값 파일을 다시 쓴다
import { readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { WikiService } from './wiki-service'
import { searchVault } from './search-vault'
import { currentT } from '../../shared/i18n'

const FIXTURES = join(__dirname, '../../../crates/doki-wiki/tests/fixtures')
const VAULT = join(FIXTURES, 'parity-vault')
const EXPECTED = join(FIXTURES, 'search-parity.json')

// 한글 부분 일치·2글자 쌍·불용어·대소문자·기호·#태그 거르개·태그만·없는 말
const PARITY_QUERIES: { query: string; limit?: number }[] = [
  { query: '지식' },
  { query: '지식관리' },
  { query: '지식 관리' },
  { query: '관리' },
  { query: '그래프' },
  { query: '그래프 탐색' },
  { query: 'graph' },
  { query: 'Graph Notes' },
  { query: 'borrow checker' },
  { query: 'c++' },
  { query: '소유권' },
  { query: '러스트의 소유권' },
  { query: '회의' },
  { query: '회의 검색' },
  { query: '검색 품질', limit: 3 },
  { query: '한글 부분 일치' },
  { query: '노트' },
  { query: 'notes' },
  { query: 'mixed case' },
  { query: 'UPPER' },
  { query: '개인 기록' },
  { query: '2026' },
  { query: 'ownership rules' },
  { query: 'Tauri' },
  { query: '검' },
  { query: '검 색' },
  { query: 'the' },
  { query: 'the and' },
  { query: '없는단어' },
  { query: '#회의' },
  { query: '#회의 예산' },
  { query: '#rust' },
  { query: '#노트' },
  { query: '#지식 그래프' },
  { query: '#개인' },
  { query: '#건강!' },
  { query: '#없는태그' },
  { query: 'needle' },
  { query: 'marker' },
  { query: '🦀' },
  { query: 'crab 🦀' },
  { query: '😀' },
  { query: 'İstanbul' },
  { query: 'ΟΔΟΣ' },
  { query: 'straße' },
  { query: '#이모지' },
  { query: '#1e+21' },
  { query: '   ' }
]

const frontmatterErrorKind = (error: string | undefined): string | undefined =>
  error === undefined
    ? undefined
    : error === currentT().wiki.frontmatterNotMap
      ? 'not-map'
      : 'invalid'

const snapshot = async (): Promise<unknown> => {
  const docs = WikiService.listDocs(VAULT).map(({ rel, slug, title, tags, links }) => ({
    rel,
    slug,
    title,
    tags,
    links
  }))
  const wiki = WikiService.list(VAULT).map((p) => ({
    rel: p.rel,
    slug: p.slug,
    title: p.title,
    frontmatter: p.frontmatter,
    frontmatterError: frontmatterErrorKind(p.frontmatterError),
    links: p.links,
    size: p.size
  }))
  const searches: { query: string; limit: number | null; hits: unknown }[] = []
  for (const { query, limit } of PARITY_QUERIES) {
    const hits = await searchVault(() => WikiService.listDocs(VAULT), query, limit)
    searches.push({ query, limit: limit ?? null, hits })
  }
  return JSON.parse(JSON.stringify({ docs, wiki, tags: WikiService.tags(VAULT), searches }))
}

describe('검색·파싱 대조표', () => {
  it('TS 의 답이 Rust 판이 읽는 기대값 파일과 같다', async () => {
    const actual = await snapshot()
    if (process.env.DOKI_PARITY_WRITE === '1') {
      writeFileSync(EXPECTED, `${JSON.stringify(actual, null, 2)}\n`)
    }
    expect(actual).toEqual(JSON.parse(readFileSync(EXPECTED, 'utf8')))
  })
})
