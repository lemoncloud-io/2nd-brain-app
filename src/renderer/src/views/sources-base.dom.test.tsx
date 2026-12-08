// @vitest-environment jsdom
// .base 미리보기 — 보기 종류마다 표·카드·목록·칸반으로 그리고, 원래 설정과 다르게 그린 점을 말한다
import { afterEach, describe, expect, it } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import type { BaseTable, BaseView } from '../../../shared/bases/evaluate'
import { BasePreview } from './sources-base'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const roots: Root[] = []
afterEach(() => {
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
})

const rows: BaseView['rows'] = [
  {
    rel: 'books/a.md',
    cells: [{ text: 'a', rel: 'books/a.md' }, { text: 'reading' }],
    group: 'reading',
    image: { kind: 'vault', value: 'covers/a.png' }
  },
  {
    rel: 'books/b.md',
    cells: [{ text: 'b', rel: 'books/b.md' }, { text: 'done' }],
    group: 'done',
    image: { kind: 'color', value: '#ff8800' }
  }
]
const columns = [
  { key: 'file.name', label: '이름' },
  { key: 'status', label: 'status' }
]

const mount = async (view: Omit<BaseView, 'columns' | 'rows'>): Promise<HTMLElement> => {
  const table: BaseTable = { views: [{ columns, rows, ...view }] }
  ;(window as unknown as { api: unknown }).api = {
    readBase: async () => table,
    getAppInfo: async () => ({ platform: 'darwin' }),
    revealInFinder: async () => undefined
  }
  const host = document.body.appendChild(document.createElement('div'))
  const root = createRoot(host)
  roots.push(root)
  await act(async () => root.render(<BasePreview rel="books.base" />))
  return host
}

const all = (host: HTMLElement, id: string): Element[] => [
  ...host.querySelectorAll(`[data-testid="${id}"]`)
]

describe('BasePreview 보기 종류', () => {
  it('cards 는 카드마다 표지와 제목을 그린다 — 보관함 그림은 vault 주소, 색은 칠한 칸', async () => {
    const host = await mount({ name: 'C', type: 'cards', cards: { fit: 'cover' } })
    expect(all(host, 'base-table')).toHaveLength(0)
    expect(all(host, 'base-card')).toHaveLength(2)
    const covers = all(host, 'base-card-cover')
    expect(covers[0]!.tagName).toBe('IMG')
    expect(covers[0]!.getAttribute('src')).toContain('covers/a.png')
    expect((covers[1] as HTMLElement).style.backgroundColor).not.toBe('')
    expect(all(host, 'base-row-open').map((one) => one.textContent)).toEqual(['a', 'b'])
  })

  it('list 는 문서마다 한 줄이다', async () => {
    const host = await mount({ name: 'L', type: 'list' })
    expect(all(host, 'base-list-item').map((one) => one.textContent)).toEqual([
      'a · reading',
      'b · done'
    ])
  })

  it('kanban 은 묶음마다 칸을 세운다', async () => {
    const host = await mount({ name: 'K', type: 'kanban', cards: { fit: 'cover' } })
    expect(all(host, 'base-kanban-column')).toHaveLength(2)
  })

  it('표로 대신 보인 보기·넘긴 설정·뺀 행 수를 한 줄씩 말한다', async () => {
    const host = await mount({
      name: 'M',
      type: 'table',
      asTable: 'map',
      ignored: ['summaries'],
      hidden: 3
    })
    expect(all(host, 'base-table')).toHaveLength(1)
    expect(all(host, 'base-as-table')[0]!.textContent).toContain('map')
    expect(all(host, 'base-ignored')[0]!.textContent).toContain('summaries')
    expect(all(host, 'base-hidden')[0]!.textContent).toContain('3')
  })

  it('표는 그대로 그리고 다른 앱 이름을 말하지 않는다', async () => {
    const host = await mount({ name: 'T', type: 'table' })
    expect(all(host, 'base-table')).toHaveLength(1)
    expect(host.textContent).not.toMatch(/obsidian/i)
  })
})
