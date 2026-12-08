// @vitest-environment jsdom
// 설정 대화상자 — 왼쪽 목록이 절로 내려가고, 깊은 링크(settingsSection)가 그 절로 내려간 뒤 요청을 비우며,
// 닫아도 보던 화면(view)은 그대로다. 절 몸통은 따로 시험한다 — 여기서는 껍데기만 본다.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { useWorkbench } from '../store/workbench'
import { FakeResizeObserver } from '../views/chat/fake-resize-observer'

const scroll = vi.hoisted(() => vi.fn())
/** 몸통 대역이 그릴 때마다 본 "보이는가" */
const visibleLog = vi.hoisted((): boolean[] => [])
vi.mock('../lib/reveal-settings', async (original) => ({
  ...(await original<typeof import('../lib/reveal-settings')>()),
  scrollToSettingsSection: scroll
}))
vi.mock('../views/settings-sections', () => ({
  useSettingsSections: () => [
    { id: 'ai-settings', label: 'AI 설정' },
    { id: 'settings-github', label: '팀 저장소' }
  ]
}))
// 몸통 대역 — 쓰던 입력이 남는지, 보이는 상태를 아는지 본다
vi.mock('../views/settings-view', async () => {
  const { useState } = await import('react')
  const { useViewVisible } = await import('./layout/view-id')
  return {
    SettingsBody: (): React.JSX.Element => {
      const [text, setText] = useState('')
      const visible = useViewVisible()
      visibleLog.push(visible)
      return (
        <div data-testid="settings-body" data-visible={String(visible)}>
          <input
            data-testid="settings-draft"
            value={text}
            onChange={(e) => setText(e.target.value)}
          />
        </div>
      )
    }
  }
})

const { SettingsDialog } = await import('./settings-dialog')

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
;(globalThis as { ResizeObserver?: unknown }).ResizeObserver = FakeResizeObserver

let root: Root

const byId = (testId: string): HTMLElement | null =>
  document.querySelector<HTMLElement>(`[data-testid="${testId}"]`)

const mount = async (): Promise<void> => {
  const host = document.body.appendChild(document.createElement('div'))
  root = createRoot(host)
  await act(async () => root.render(<SettingsDialog open onFailed={() => undefined} />))
}

/** 열고 닫는다 — 앱처럼 store 의 열림과 호스트 속성을 같이 바꾼다 */
const setOpen = async (open: boolean): Promise<void> => {
  await act(async () => {
    useWorkbench.setState({ settingsOpen: open })
    root.render(<SettingsDialog open={open} onFailed={() => undefined} />)
  })
}

const type = async (input: HTMLInputElement, value: string): Promise<void> => {
  await act(async () => {
    const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')!.set!
    setter.call(input, value)
    input.dispatchEvent(new Event('input', { bubbles: true }))
  })
}

beforeEach(() => {
  scroll.mockReset()
  visibleLog.length = 0
  useWorkbench.setState({
    view: 'doc',
    settingsOpen: true,
    settingsSection: null,
    startFrom: null
  })
})

afterEach(() => {
  act(() => root.unmount())
  document.body.innerHTML = ''
  useWorkbench.setState({ settingsOpen: false, settingsSection: null })
})

describe('설정 대화상자', () => {
  it('대화상자로 뜨고 왼쪽 목록에 절이 선다 — 절 몸통은 오른쪽', async () => {
    await mount()
    const dialog = document.querySelector('[role="dialog"]')
    expect(dialog).not.toBeNull()
    const nav = byId('settings-nav')
    expect(dialog?.contains(nav)).toBe(true)
    expect([...nav!.querySelectorAll('a')].map((a) => a.textContent)).toEqual([
      'AI 설정',
      '팀 저장소'
    ])
    expect(dialog?.contains(byId('settings-body'))).toBe(true)
    // 요청이 없으면 맨 위에서 연다
    expect(scroll).not.toHaveBeenCalled()
  })

  it('깊은 링크로 열면 그 절로 내려가고 요청을 비운다 — 목록도 그 절을 가리킨다', async () => {
    useWorkbench.setState({ settingsSection: 'settings-github' })
    await mount()
    expect(scroll).toHaveBeenCalledWith('settings-github')
    expect(useWorkbench.getState().settingsSection).toBeNull()
    const current = byId('settings-nav')!.querySelector('[aria-current="location"]')
    expect(current?.textContent).toBe('팀 저장소')
  })

  it('열려 있는 채로 다른 절을 요청해도 내려간다', async () => {
    await mount()
    await act(async () => useWorkbench.getState().openSettings('ai-settings'))
    expect(scroll).toHaveBeenCalledWith('ai-settings')
  })

  it('목록 항목을 누르면 그 절로 내려가고 주소(해시)는 바뀌지 않는다', async () => {
    await mount()
    const link = byId('settings-nav')!.querySelectorAll('a')[1]!
    const event = new MouseEvent('click', { bubbles: true, cancelable: true })
    await act(async () => void link.dispatchEvent(event))
    expect(event.defaultPrevented).toBe(true)
    expect(scroll).toHaveBeenCalledWith('settings-github')
  })

  it('닫기 단추·Esc 는 대화상자를 닫고 보던 화면은 그대로다', async () => {
    useWorkbench.setState({ view: 'knowledge' })
    await mount()
    await act(async () => byId('settings-close')?.click())
    expect(useWorkbench.getState()).toMatchObject({ settingsOpen: false, view: 'knowledge' })
    useWorkbench.setState({ settingsOpen: true })
    await act(async () => {
      document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))
    })
    expect(useWorkbench.getState().settingsOpen).toBe(false)
    expect(useWorkbench.getState().view).toBe('knowledge')
  })

  it('처음 안내 다시 보기는 대화상자를 닫고 시작하기를 연다', async () => {
    await mount()
    await act(async () => byId('reopen-start')?.click())
    expect(useWorkbench.getState()).toMatchObject({
      settingsOpen: false,
      view: 'start',
      startFrom: 'settings'
    })
  })

  it('바깥을 눌러도 닫히지 않는다 — Esc·닫기 단추로만 닫힌다', async () => {
    await mount()
    await act(async () => {
      document.body.dispatchEvent(new MouseEvent('pointerdown', { bubbles: true }))
      document.body.dispatchEvent(new MouseEvent('click', { bubbles: true }))
    })
    expect(useWorkbench.getState().settingsOpen).toBe(true)
    expect(byId('settings-dialog')).not.toBeNull()
  })

  it('쓰던 입력은 닫았다 다시 열어도 남는다 — 몸통은 언마운트되지 않는다', async () => {
    await mount()
    await type(byId('settings-draft') as HTMLInputElement, '내 모델 이름')
    await setOpen(false)
    // 닫힌 동안 대화상자는 없고 몸통은 문서 밖에서 살아 있다
    expect(byId('settings-dialog')).toBeNull()
    await setOpen(true)
    expect((byId('settings-draft') as HTMLInputElement).value).toBe('내 모델 이름')
    expect(byId('settings-dialog')?.contains(byId('settings-body'))).toBe(true)
  })

  it('닫힌 동안은 몸통이 보이지 않는 상태로 알린다 — 폴링이 멈춘다', async () => {
    await mount()
    expect(visibleLog.at(-1)).toBe(true)
    await setOpen(false)
    // 문서 밖 상자 안이라 DOM 으로는 못 본다 — 몸통이 마지막으로 본 값으로 확인한다
    expect(visibleLog.at(-1)).toBe(false)
    await setOpen(true)
    expect(visibleLog.at(-1)).toBe(true)
  })
})
