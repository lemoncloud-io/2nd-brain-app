// @vitest-environment jsdom
// 예시 글로 해보기 — 넣지 못하면 원문을 접고, 다시 누를 단추가 그대로 닿는가.
import { afterEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { DETAIL_MARK } from '../../../../shared/engine-failure'
import { SetupContext } from '../../hooks/use-setup'
import type { SetupState } from '../../hooks/use-setup-state'
import { FirstSample } from './first-sample'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const roots: Root[] = []
afterEach(() => {
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
})

const mount = async (saveChatToWiki: () => Promise<unknown>): Promise<HTMLElement> => {
  ;(window as unknown as { api: unknown }).api = { saveChatToWiki }
  const host = document.body.appendChild(document.createElement('div'))
  const root = createRoot(host)
  roots.push(root)
  const setup = { refreshJourney: vi.fn() } as unknown as SetupState
  await act(async () =>
    root.render(
      <SetupContext.Provider value={setup}>
        <FirstSample />
      </SetupContext.Provider>
    )
  )
  return host
}

const at = (host: HTMLElement, id: string): HTMLElement | null =>
  host.querySelector<HTMLElement>(`[data-testid="${id}"]`)

describe('FirstSample', () => {
  it('[ux-1207] 넣지 못하면 문장만 보이고 원문은 "자세히" 로 접으며, 다시 누를 단추가 살아 있다', async () => {
    const host = await mount(async () => ({
      ok: false,
      reason: `저장하지 못했어요${DETAIL_MARK}Error: fake backend: chat_save_to_wiki is not faked`
    }))
    await act(async () => at(host, 'first-sample')?.click())
    const error = at(host, 'first-sample-error')
    expect(error?.querySelector('p')?.textContent).toBe('저장하지 못했어요')
    expect(error?.querySelector('p')?.textContent).not.toContain(DETAIL_MARK)
    expect(error?.querySelector('details')?.textContent).toContain('chat_save_to_wiki')
    expect((at(host, 'first-sample') as HTMLButtonElement).disabled).toBe(false)
  })

  it('[ux-1207] 던진 오류도 영어 원문을 문장에 붙이지 않는다', async () => {
    const host = await mount(async () => {
      throw new Error('ipc closed')
    })
    await act(async () => at(host, 'first-sample')?.click())
    const error = at(host, 'first-sample-error')
    expect(error?.querySelector('p')?.textContent).toBe('예시 자료를 넣지 못했어요')
    expect(error?.querySelector('details')?.textContent).toContain('ipc closed')
  })
})
