// @vitest-environment jsdom
// 확인 요청 바뀐 줄(AC-29) — hunk 목록을 주면 추가·삭제 줄을 바탕색과 읽어 주는 말로 가르고, 큰 파일은 나눠 그린다.
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import type { PrFile } from '../../../../shared/ipc-contract'
import { messages } from '../../../../shared/i18n'
import { DiffView } from './diff-view'
import { PAGE_LINES, lineTone, visibleHunks } from './diff-lines'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const ko = messages('ko')
let root: Root
let host: HTMLDivElement
const rows = (kind?: string): HTMLElement[] =>
  Array.from(
    host.querySelectorAll<HTMLElement>(
      kind ? `[data-testid="pr-line"][data-kind="${kind}"]` : '[data-testid="pr-line"]'
    )
  )
const byTestId = (id: string): HTMLElement | null => host.querySelector(`[data-testid="${id}"]`)

const file = (
  lines: PrFile['hunks'][number]['lines'],
  patch: PrFile['patch'] = 'shown'
): PrFile => ({
  path: 'wiki/meeting.md',
  previousPath: null,
  status: 'modified',
  additions: 2,
  deletions: 1,
  patch,
  hunks: [{ header: '@@ -1,2 +1,3 @@', lines }]
})

beforeEach(() => {
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})

afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

describe('DiffView', () => {
  it('추가·삭제 줄만 칠하고 읽어 주는 말을 단다 — 앞뒤 줄은 그대로', async () => {
    await act(async () =>
      root.render(
        <DiffView
          file={file([
            { kind: 'context', old: 1, new: 1, text: '# Meeting' },
            { kind: 'del', old: 2, new: null, text: 'old line' },
            { kind: 'add', old: null, new: 2, text: 'new line' },
            { kind: 'add', old: null, new: 3, text: 'second' }
          ])}
        />
      )
    )
    expect(rows()).toHaveLength(4)
    const [add] = rows('add')
    expect(add.className).toContain('bg-added/10')
    expect(add.textContent).toContain(`${ko.prReview.added}: new line`)
    const [del] = rows('del')
    expect(del.className).toContain('bg-destructive/10')
    expect(del.textContent).toContain(`${ko.prReview.removed}: old line`)
    const [ctx] = rows('context')
    expect(ctx.className).not.toMatch(/bg-(added|destructive)/)
    expect(ctx.textContent).toContain('# Meeting')
    // 줄 번호 두 칸 — 지운 줄은 예전 번호만, 더한 줄은 지금 번호만
    expect(del.textContent?.startsWith('2')).toBe(true)
    expect(host.textContent).toContain(ko.prReview.counts(2, 1))
    expect(lineTone('note')).toBe('')
  })

  it('큰 파일은 PAGE_LINES 줄씩 — 더 보기로 늘리고, 접으면 줄을 그리지 않는다', async () => {
    const many = Array.from({ length: 1500 }, (_, i) => ({
      kind: 'add' as const,
      old: null,
      new: i + 1,
      text: `line ${i}`
    }))
    await act(async () => root.render(<DiffView file={file(many, 'cut')} />))
    expect(rows()).toHaveLength(PAGE_LINES)
    expect(byTestId('pr-more-lines')?.textContent).toContain(ko.prReview.more(1500 - PAGE_LINES))
    await act(async () => (byTestId('pr-more-lines') as HTMLButtonElement).click())
    expect(rows()).toHaveLength(PAGE_LINES * 2)
    await act(async () => (byTestId('pr-file-toggle') as HTMLButtonElement).click())
    expect(rows()).toHaveLength(0)
  })

  it('접힌 채 시작한 파일과 줄이 없는 큰 파일', async () => {
    await act(async () =>
      root.render(
        <>
          <DiffView
            file={file([{ kind: 'add', old: null, new: 1, text: 'x' }])}
            initiallyOpen={false}
          />
          <DiffView file={{ ...file([], 'too-large'), hunks: [] }} />
        </>
      )
    )
    expect(rows()).toHaveLength(0)
    expect(host.textContent).toContain(ko.prReview.tooLarge)
  })

  it('hunk 경계를 지키며 앞에서 자른다', () => {
    const f: PrFile = {
      ...file([]),
      hunks: [
        {
          header: 'a',
          lines: Array.from({ length: 3 }, () => ({
            kind: 'add' as const,
            old: null,
            new: 1,
            text: ''
          }))
        },
        {
          header: 'b',
          lines: Array.from({ length: 3 }, () => ({
            kind: 'del' as const,
            old: 1,
            new: null,
            text: ''
          }))
        }
      ]
    }
    const got = visibleHunks(f, 4)
    expect(got.hunks.map((h) => [h.header, h.lines.length])).toEqual([
      ['a', 3],
      ['b', 1]
    ])
    expect(got.left).toBe(2)
  })
})
