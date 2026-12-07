// @vitest-environment jsdom
// 편집기 — 화면 읽기 프로그램이 본문 입력칸을 이름으로 읽고, 저장이 실패하면 그 자리에서 다시 저장할 수 있는가.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { messages } from '../../../../shared/i18n'
import { WikiEditor } from './wiki-editor'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
// jsdom 의 Range 에는 자리 재기가 없다 — CodeMirror 가 커서 자리를 잴 때 부른다
Range.prototype.getClientRects = () => [] as unknown as DOMRectList

const ko = messages('ko')

const api = {
  getEditLock: vi.fn<() => Promise<string | null>>().mockResolvedValue(null),
  onActivityChanged: (): (() => void) => () => undefined,
  listTemplates: vi.fn<() => Promise<unknown[]>>().mockResolvedValue([]),
  writeWikiPage: vi.fn<(...args: unknown[]) => Promise<unknown>>()
}
;(window as unknown as { api: typeof api }).api = api

let root: Root
let host: HTMLDivElement

beforeEach(() => {
  api.writeWikiPage.mockReset()
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})

afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

const onSaved = vi.fn()

const renderEditor = async (): Promise<void> => {
  await act(async () =>
    root.render(
      <WikiEditor
        rel="wiki/a.md"
        initialText={'# a\n\n본문\n'}
        baseHash="h"
        index={[]}
        onNavigate={() => undefined}
        onOpenExternal={() => undefined}
        onSaved={onSaved}
        onCancel={() => undefined}
        onDirtyChange={() => undefined}
      />
    )
  )
}

describe('WikiEditor', () => {
  it('[ux-1207] 본문 입력칸에 사전의 접근 이름이 있다 — 화면 읽기 프로그램이 이름 없이 읽지 않는다', async () => {
    await renderEditor()
    const content = host.querySelector('.cm-content')
    expect(content?.getAttribute('aria-label')).toBe(ko.wikiDoc.editor.body)
  })

  it('[ux-1207] 저장이 실패하면 그 줄에 다시 저장이 있고, 누르면 같은 글을 다시 쓴다', async () => {
    api.writeWikiPage
      .mockRejectedValueOnce(new Error('fake backend: wikiWritePage is not faked'))
      .mockResolvedValueOnce({ ok: true, hash: 'h2' })
    await renderEditor()
    await act(async () => host.querySelector<HTMLElement>('[data-testid="wiki-save"]')?.click())
    const bar = host.querySelector('[data-testid="wiki-edit-error"]')
    expect(bar?.querySelector('p')?.textContent).toBe(ko.wikiDoc.editor.saveFailed)
    expect(bar?.querySelector('details')?.textContent).toContain('wikiWritePage')
    await act(async () =>
      host.querySelector<HTMLElement>('[data-testid="wiki-edit-save-again"]')?.click()
    )
    expect(api.writeWikiPage).toHaveBeenCalledTimes(2)
    expect(api.writeWikiPage).toHaveBeenLastCalledWith('wiki/a.md', '# a\n\n본문\n', 'h')
    expect(onSaved).toHaveBeenCalledWith(null)
  })
})
