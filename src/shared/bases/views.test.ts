import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { evaluateBase, type BaseNote } from './evaluate'

const note = (rel: string, props: Record<string, unknown>): BaseNote => {
  const base = rel.slice(rel.lastIndexOf('/') + 1)
  return {
    rel,
    basename: base.replace(/\.md$/, ''),
    folder: rel.includes('/') ? rel.slice(0, rel.lastIndexOf('/')) : '',
    props,
    mtimeMs: 0
  }
}

const books: BaseNote[] = [
  note('books/a.md', { type: 'book', status: 'reading', cover: '[[covers/a.png]]' }),
  note('books/b.md', { type: 'book', status: 'done', cover: 'https://example.com/b.jpg' }),
  note('books/c.md', { type: 'book', status: 'reading', cover: '#ff8800' }),
  note('books/d.md', { type: 'book', status: 'later' })
]

const viewOf = (lines: string[]): ReturnType<typeof evaluateBase>['views'][number] =>
  evaluateBase(['views:', ...lines].join('\n'), books).views[0]!

describe('보기 종류 — 표 밖의 보기도 이 앱이 그린다', () => {
  it('cards 보기는 행과 표지를 낸다 — 보관함 그림·바깥 주소·색을 가른다', () => {
    const view = viewOf([
      '  - type: cards',
      '    name: 책',
      '    image: note.cover',
      '    imageFit: contain',
      '    cardSize: 240',
      '    imageAspectRatio: 1.5',
      '    order:',
      '      - file.name',
      '      - status'
    ])
    expect(view.unsupported).toBeUndefined()
    expect(view.type).toBe('cards')
    expect(view.cards).toEqual({ fit: 'contain', size: 240, ratio: 1.5 })
    expect(view.rows.map((row) => row.image)).toEqual([
      { kind: 'vault', value: 'covers/a.png' },
      { kind: 'url', value: 'https://example.com/b.jpg' },
      { kind: 'color', value: '#ff8800' },
      undefined
    ])
  })

  it('마크다운 그림 표지는 주소를 풀고, 깨진 % 가 있어도 표를 막지 않는다', () => {
    const covers = [
      note('x/a.md', { cover: '![a](covers/a%20b.png)' }),
      note('x/b.md', { cover: '![b](covers/a%zz.png)' })
    ]
    const view = evaluateBase(
      ['views:', '  - type: cards', '    name: C', '    image: note.cover'].join('\n'),
      covers
    ).views[0]!
    expect(view.rows.map((row) => row.image)).toEqual([
      { kind: 'vault', value: 'covers/a b.png' },
      { kind: 'vault', value: 'covers/a%zz.png' }
    ])
  })

  it('list 보기는 표와 같은 행을 목록 모양으로 낸다', () => {
    const view = viewOf(['  - type: list', '    name: 목록', '    order:', '      - file.name'])
    expect(view.unsupported).toBeUndefined()
    expect(view.type).toBe('list')
    expect(view.rows.map((row) => row.rel)).toEqual(books.map((one) => one.rel))
  })

  it('kanban 보기는 groupBy 묶음을 단다', () => {
    const view = viewOf([
      '  - type: kanban',
      '    name: 판',
      '    groupBy:',
      '      property: status',
      '      direction: ASC'
    ])
    expect(view.unsupported).toBeUndefined()
    expect(view.type).toBe('kanban')
    expect(view.rows.map((row) => row.group)).toEqual(['done', 'later', 'reading', 'reading'])
  })

  it('그리지 못하는 보기(map)는 같은 행을 표로 내고 원래 종류를 알린다', () => {
    const view = viewOf(['  - type: map', '    name: 지도'])
    expect(view.unsupported).toBeUndefined()
    expect(view.type).toBe('table')
    expect(view.asTable).toBe('map')
    expect(view.rows).toHaveLength(books.length)
  })

  it('행을 바꾸지 않는 모르는 설정은 넘기고 그 이름을 알린다', () => {
    const view = viewOf([
      '  - type: table',
      '    name: T',
      '    summaries:',
      '      status: Unique'
    ])
    expect(view.unsupported).toBeUndefined()
    expect(view.rows).toHaveLength(books.length)
    expect(view.ignored).toEqual(['summaries'])
  })

  it('groupOrder 는 보일 묶음과 그 순서를 정한다', () => {
    const view = viewOf([
      '  - type: table',
      '    name: T',
      '    groupBy:',
      '      property: status',
      '    groupOrder:',
      '      - reading',
      '      - done'
    ])
    expect(view.rows.map((row) => row.group)).toEqual(['reading', 'reading', 'done'])
  })

  it('groupOrder 로 뺀 행 수를 알리고, groupBy 없는 groupOrder 는 넘긴 설정으로 알린다', () => {
    const kept = viewOf([
      '  - type: table',
      '    name: T',
      '    groupBy:',
      '      property: status',
      '    groupOrder:',
      '      - reading'
    ])
    expect(kept.hidden).toBe(2)
    const loose = viewOf(['  - type: table', '    name: T', '    groupOrder:', '      - reading'])
    expect(loose.rows).toHaveLength(books.length)
    expect(loose.ignored).toEqual(['groupOrder'])
  })

  it('표지 설정을 읽지 못해도 행은 그린다', () => {
    const odd = viewOf(['  - type: cards', '    name: C', '    image: 3'])
    expect(odd.rows).toHaveLength(books.length)
    expect(odd.ignored).toEqual(['image'])
    const unknown = viewOf(['  - type: cards', '    name: C', '    image: cover.toFixed(2)'])
    expect(unknown.unsupported).toBeUndefined()
    expect(unknown.rows.every((row) => row.image === undefined)).toBe(true)
  })

  it('계산하지 못한 보기는 다른 앱으로 보내지 않는다', () => {
    const view = viewOf([
      '  - type: table',
      '    name: T',
      '    order:',
      '      - price.toFixed(2)'
    ])
    expect(view.unsupported).toContain('toFixed')
    expect(view.unsupported).not.toMatch(/obsidian/i)
  })
})

// lemon/knowledge 보관함의 실제 표(2026-12-08 복사) — 모든 보기가 막힘 없이 그려져야 한다
describe('실제 보관함 표', () => {
  const vault: BaseNote[] = [
    note('ideas/a.md', {
      type: 'idea',
      status: 'live',
      'first-seen': '2026-01-01',
      related: '[[x]]'
    }),
    note('ideas/b.md', { type: 'idea', status: 'adopted', 'first-seen': '2026-02-01' }),
    note('runs/r.md', {
      type: 'run-log',
      kind: 'ingest',
      author: 'me',
      run_date: '2026-01-02',
      summary: 's',
      pr: 1,
      new_notes: 2,
      updated_notes: 1,
      processed: 3
    }),
    note('runs/p.md', { type: 'run-log', kind: 'promotion', author: 'me', run_date: '2026-01-03' }),
    note('projects/doki/README.md', {
      type: 'project',
      review: 'pending',
      status: 'doing',
      repo: 'org/doki',
      scope: 'team',
      next_action: 'n',
      review_since: '2026-01-01'
    }),
    note('projects/home/README.md', { type: 'project', status: 'doing', scope: 'personal' }),
    note('templates/idea.md', { type: 'idea', status: 'live' })
  ]

  for (const name of ['ideas', 'runs', 'projects']) {
    it(name + '.base 의 모든 보기가 행을 낸다', () => {
      const text = readFileSync(join(__dirname, 'fixtures', name + '.base'), 'utf8')
      const table = evaluateBase(text, vault)
      expect(table.error).toBeUndefined()
      expect(table.views.length).toBeGreaterThan(0)
      for (const view of table.views) expect(view.unsupported, view.name).toBeUndefined()
      expect(table.views[0]!.rows.length).toBeGreaterThan(0)
    })
  }
})
