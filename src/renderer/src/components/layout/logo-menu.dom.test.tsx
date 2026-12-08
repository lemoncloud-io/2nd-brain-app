// @vitest-environment jsdom
// 레일 로고 메뉴 — 항목은 명령 표를 그대로 부르고, 받아 둔 새 버전이 있으면 로고에 점이 서며 다시 시작 항목이 선다
// (예전 사이드바 패널의 다시 시작 줄 시험을 옮겼다: 받았을 때만·두 번 눌러도 한 번·편집이 있으면 먼저 묻기·설치 실패 뒤 다시 살리기).
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import type { UpdateState } from '../../../../shared/ipc-contract'
import { useWorkbench } from '../../store/workbench'
import { FakeResizeObserver } from '../../views/chat/fake-resize-observer'
import { LogoMenu } from './logo-menu'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true
// Radix 메뉴는 크기 관찰자를 쓴다 — jsdom 에는 없다
;(globalThis as { ResizeObserver?: unknown }).ResizeObserver = FakeResizeObserver

const roots: Root[] = []
let push: (state: UpdateState) => void = () => undefined
const installUpdate = vi.fn<() => Promise<boolean>>()
const checkUpdate = vi.fn<() => Promise<void>>()

const setApi = (initial: UpdateState): void => {
  ;(window as unknown as { api: unknown }).api = {
    getUpdateState: () => Promise.resolve(initial),
    onUpdateChanged: (listener: (state: UpdateState) => void) => {
      push = listener
      return () => undefined
    },
    installUpdate,
    checkUpdate
  }
}

const tick = (): Promise<void> => act(async () => void (await new Promise((r) => setTimeout(r, 0))))

const mount = async (): Promise<void> => {
  // 몸통 묶음을 먼저 받아 둔다 — 첫 시험이 받는 중에 단추를 누르지 않게
  await import('./logo-menu-body')
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)
  roots.push(root)
  await act(async () => root.render(<LogoMenu />))
  // 메뉴 몸통(lazyPart)과 업데이트 상태 읽기가 다 돈 뒤
  await tick()
  await tick()
}

const byId = (testId: string): HTMLElement | null =>
  document.querySelector<HTMLElement>(`[data-testid="${testId}"]`)

const open = async (): Promise<void> => {
  await act(async () => {
    const trigger = byId('logo-menu')!
    trigger.focus()
    trigger.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))
  })
}

const choose = async (testId: string): Promise<void> => {
  await act(async () => byId(testId)?.click())
}

beforeEach(() => {
  installUpdate.mockReset().mockResolvedValue(true)
  checkUpdate.mockReset().mockResolvedValue(undefined)
  useWorkbench.setState({
    view: 'doc',
    editorDirty: false,
    pendingNavigation: null,
    editing: null,
    paletteOpen: false,
    settingsOpen: false,
    settingsSection: null
  })
})

afterEach(() => {
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
})

describe('로고 점 — 받아 둔 새 버전', () => {
  it('받아 둔 새 버전이 없으면 점이 없다', async () => {
    setApi({ kind: 'failed', during: 'check', detail: 'offline' })
    await mount()
    expect(byId('logo-menu-dot')).toBeNull()
    expect(byId('logo-menu')?.textContent).toBe('')
  })

  it('상태 푸시로 준비되면 점이 서고 화면 읽기에는 버전이 들린다', async () => {
    setApi({ kind: 'downloading', version: '0.2.0', percent: 90 })
    await mount()
    expect(byId('logo-menu-dot')).toBeNull()
    await act(async () => push({ kind: 'ready', version: '0.2.0' }))
    expect(byId('logo-menu-dot')).not.toBeNull()
    expect(byId('logo-menu')?.textContent).toContain('0.2.0')
  })
})

describe('로고 점 풀이', () => {
  it('받아 둔 새 버전이 있을 때만 단추가 그 풀이를 잇는다', async () => {
    setApi({ kind: 'latest' })
    await mount()
    expect(byId('logo-menu')?.getAttribute('aria-describedby')).toBeNull()
    await act(async () => push({ kind: 'ready', version: '0.2.0' }))
    const id = byId('logo-menu')?.getAttribute('aria-describedby')
    expect(id).toBeTruthy()
    expect(document.getElementById(id!)?.textContent).toContain('0.2.0')
  })
})

describe('로고 메뉴 항목', () => {
  it('설정 · 업데이트 · 파일 · 보기 항목이 선다', async () => {
    setApi({ kind: 'idle' })
    await mount()
    await open()
    for (const id of ['settings', 'update', 'new-tab', 'close-tab', 'chat-toggle', 'back']) {
      expect(byId('logo-menu-' + id), id).not.toBeNull()
    }
    // 단축키 글자는 명령 표에서 읽는다
    expect(byId('logo-menu-settings')?.textContent).toContain(',')
    expect(byId('logo-menu-new-tab')?.textContent).toContain('T')
  })

  it('설정 항목은 설정 화면으로 보낸다', async () => {
    setApi({ kind: 'idle' })
    await mount()
    await open()
    await choose('logo-menu-settings')
    expect(useWorkbench.getState().settingsOpen).toBe(true)
  })

  it('글을 고치는 중이면 단축키와 같이 설정 항목도 잠긴다', async () => {
    setApi({ kind: 'idle' })
    useWorkbench.setState({ editing: 'wiki/a.md' })
    await mount()
    await open()
    expect(byId('logo-menu-settings')?.getAttribute('data-disabled')).toBe('')
    await choose('logo-menu-settings')
    expect(useWorkbench.getState().settingsOpen).toBe(false)
  })

  it('뒤로·앞으로는 갈 기록이 없으면 흐리고, 있으면 켜진다', async () => {
    setApi({ kind: 'idle' })
    useWorkbench.setState({ history: { entries: [], cursor: -1 }, view: 'doc' })
    await mount()
    await open()
    expect(byId('logo-menu-back')?.getAttribute('data-disabled')).toBe('')
    expect(byId('logo-menu-forward')?.getAttribute('data-disabled')).toBe('')
    const entry = { view: 'doc', page: null, source: null, mode: 'read', scroll: 0 }
    await act(async () =>
      useWorkbench.setState({
        history: { entries: [entry, entry, entry] as never, cursor: 1 }
      })
    )
    expect(byId('logo-menu-back')?.getAttribute('data-disabled')).toBeNull()
    expect(byId('logo-menu-forward')?.getAttribute('data-disabled')).toBeNull()
  })

  it('새 탭 항목은 탭을 하나 연다', async () => {
    setApi({ kind: 'idle' })
    await mount()
    const before = useWorkbench.getState().tabs.length
    await open()
    await choose('logo-menu-new-tab')
    expect(useWorkbench.getState().tabs.length).toBe(before + 1)
  })
})

describe('업데이트 항목 글자', () => {
  const textFor = async (state: UpdateState): Promise<string | null | undefined> => {
    setApi(state)
    await mount()
    await open()
    return byId('logo-menu-update')?.textContent
  }

  it('상태마다 그 말이 항목에 보인다', async () => {
    expect(await textFor({ kind: 'idle' })).toBe('업데이트 확인')
  })
  it('확인하는 중', async () => {
    expect(await textFor({ kind: 'checking' })).toContain('확인하는 중')
  })
  it('최신이면 그렇다고 말한다', async () => {
    expect(await textFor({ kind: 'latest' })).toBe('최신 버전이에요')
  })
  it('확인 실패와 설치 실패는 다른 말이고 둘 다 다시 누를 수 있다', async () => {
    expect(await textFor({ kind: 'failed', during: 'check', detail: 'x' })).toContain(
      '확인하지 못했어요'
    )
    expect(byId('logo-menu-update')?.getAttribute('data-disabled')).toBeNull()
  })
  it('설치 실패', async () => {
    expect(await textFor({ kind: 'failed', during: 'install', detail: 'x' })).toContain(
      '설치하지 못했어요'
    )
  })
  it('받는 중에는 퍼센트', async () => {
    expect(await textFor({ kind: 'downloading', version: '0.2.0', percent: 40 })).toContain('40%')
  })

  it('지금 확인을 눌러도 메뉴가 열려 있어 결과를 본다', async () => {
    setApi({ kind: 'idle' })
    await mount()
    await open()
    await choose('logo-menu-update')
    expect(checkUpdate).toHaveBeenCalledTimes(1)
    expect(byId('logo-menu-update')).not.toBeNull()
    await act(async () => push({ kind: 'latest' }))
    expect(byId('logo-menu-update')?.textContent).toBe('최신 버전이에요')
  })
})

describe('업데이트 항목', () => {
  it('받아 둔 버전이 없으면 지금 확인을 부른다', async () => {
    setApi({ kind: 'idle' })
    await mount()
    await open()
    expect(byId('logo-menu-update')?.textContent).toContain('업데이트 확인')
    await choose('logo-menu-update')
    expect(checkUpdate).toHaveBeenCalledTimes(1)
    expect(installUpdate).not.toHaveBeenCalled()
  })

  it('업데이트를 받지 않는 설치본은 잠겨 있다', async () => {
    setApi({ kind: 'off' })
    await mount()
    await open()
    expect(byId('logo-menu-update')?.getAttribute('data-disabled')).toBe('')
    await choose('logo-menu-update')
    expect(checkUpdate).not.toHaveBeenCalled()
  })

  it('받아 두었으면 다시 시작을 권하고, 눌러도 한 번만 설치한다', async () => {
    setApi({ kind: 'ready', version: '0.2.0' })
    await mount()
    await open()
    expect(byId('logo-menu-update')?.textContent).toContain('0.2.0')
    await choose('logo-menu-update')
    await open()
    // 설치 중에는 항목이 잠겨 두 번째 누름이 가지 않는다
    expect(byId('logo-menu-update')?.getAttribute('data-disabled')).toBe('')
    await choose('logo-menu-update')
    expect(installUpdate).toHaveBeenCalledTimes(1)
  })

  it('저장 안 한 편집이 있으면 확인 전에는 설치하지 않고, 취소하면 끝까지 안 한다', async () => {
    setApi({ kind: 'ready', version: '0.2.0' })
    useWorkbench.setState({ editorDirty: true })
    await mount()
    await open()
    await choose('logo-menu-update')
    expect(installUpdate).not.toHaveBeenCalled()
    expect(useWorkbench.getState().pendingNavigation).not.toBeNull()
    act(() => useWorkbench.getState().cancelNavigation())
    expect(installUpdate).not.toHaveBeenCalled()
  })

  it('버리기를 고르면 편집 표시를 풀고 설치한다 — 닫기 확인이 설치를 막지 않게', async () => {
    setApi({ kind: 'ready', version: '0.2.0' })
    useWorkbench.setState({ editorDirty: true })
    await mount()
    await open()
    await choose('logo-menu-update')
    await act(async () => useWorkbench.getState().confirmNavigation())
    expect(useWorkbench.getState().editorDirty).toBe(false)
    expect(installUpdate).toHaveBeenCalledTimes(1)
  })

  it('설치가 실패로 돌아오면 항목을 다시 살린다', async () => {
    setApi({ kind: 'ready', version: '0.2.0' })
    installUpdate.mockResolvedValue(false)
    await mount()
    await open()
    await choose('logo-menu-update')
    await open()
    expect(byId('logo-menu-update')?.getAttribute('data-disabled')).toBeNull()
  })
})
