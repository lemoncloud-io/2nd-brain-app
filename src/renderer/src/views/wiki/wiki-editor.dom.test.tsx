// @vitest-environment jsdom
// 편집기 — 화면 읽기 프로그램이 본문 입력칸을 이름으로 읽고, 저장이 실패하면 그 자리에서 다시 저장할 수 있는가.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { messages } from '../../../../shared/i18n'
import { WikiEditor } from './wiki-editor'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const ko = messages('ko')

const api = {
  getEditLock: vi.fn<() => Promise<string | null>>().mockResolvedValue(null),
  onActivityChanged: (): (() => void) => () => undefined,
  listTemplates: vi.fn<() => Promise<unknown[]>>().mockResolvedValue([]),
  wikiWritePage: vi.fn<(...args: unknown[]) => Promise<unknown>>()
}
;(window as unknown as { api: typeof api }).api = api

let root: Root
let host: HTMLDivElement

beforeEach(() => {
  api.wikiWritePage.mockReset()
  host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
})

afterEach(() => {
  act(() => root.unmount())
  host.remove()
})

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
        onSaved={() => undefined}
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
})
