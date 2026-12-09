// @vitest-environment jsdom
// 레일 맨 아래 도움말 칸 — 사용 안내·둘러보기·단축키 표·시작하기·문제 알리기(진단 내보내기)가 지금 있는 동작을 그대로 부른다.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { COMMANDS } from '../../lib/commands'
import { useWorkbench } from '../../store/workbench'
import { HelpMenu } from './help-menu'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const roots: Root[] = []
const exportDiagnostics = vi.fn<() => Promise<string | null>>()

const tick = (): Promise<void> => act(async () => void (await new Promise((r) => setTimeout(r, 0))))

const mount = async (): Promise<void> => {
  // 몸통 묶음을 먼저 받아 둔다 — 첫 시험이 받는 중에 단추를 누르지 않게
  await import('./help-menu-body')
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)
  roots.push(root)
  await act(async () => root.render(<HelpMenu />))
  // 메뉴 몸통(lazyPart)이 다 돈 뒤
  await tick()
  await tick()
}

const byId = (testId: string): HTMLElement | null =>
  document.querySelector<HTMLElement>(`[data-testid="${testId}"]`)

const open = async (): Promise<void> => {
  await act(async () => {
    const trigger = byId('help-menu')!
    trigger.focus()
    trigger.dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))
  })
}

const choose = async (testId: string): Promise<void> => {
  await act(async () => byId(testId)?.click())
  await tick()
}

beforeEach(() => {
  exportDiagnostics.mockReset().mockResolvedValue('/tmp/doki-diagnostics.zip')
  ;(window as unknown as { api: unknown }).api = { exportDiagnostics }
  useWorkbench.setState({ view: 'doc', tourOpen: false, editing: null, paletteOpen: false })
})

afterEach(() => {
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
  delete (window as unknown as { api?: unknown }).api
})

describe('도움말 메뉴', () => {
  it('배우기 셋 · 준비·알리기 둘, 다섯 항목이 서고 설정은 없다', async () => {
    await mount()
    await open()
    const ids = [...document.querySelectorAll('[role="menuitem"]')].map((el) =>
      el.getAttribute('data-testid')
    )
    expect(ids).toEqual([
      'help-menu-guide',
      'help-menu-tour',
      'help-menu-shortcuts',
      'help-menu-start',
      'help-menu-report'
    ])
    // 레일 칸처럼 글자가 보이고 그 글자가 이름이다
    expect(byId('help-menu')?.textContent).toBe('도움말')
    expect(byId('help-menu')?.getAttribute('aria-current')).toBeNull()
  })

  it('사용 안내를 보는 중이면 도움말 칸이 켜진 모양이다', async () => {
    useWorkbench.setState({ view: 'guide' })
    await mount()
    expect(byId('help-menu')?.querySelector('span')?.className).toContain(
      'bg-accent text-primary-ink'
    )
  })

  it('사용 안내·시작하기는 그 화면으로 보낸다', async () => {
    await mount()
    await open()
    await choose('help-menu-guide')
    expect(useWorkbench.getState().view).toBe('guide')
    await open()
    await choose('help-menu-start')
    expect(useWorkbench.getState().view).toBe('start')
  })

  it('둘러보기는 소개 투어를 연다', async () => {
    await mount()
    await open()
    await choose('help-menu-tour')
    expect(useWorkbench.getState().tourOpen).toBe(true)
  })

  it('단축키는 명령 표의 키를 그대로 보여 준다', async () => {
    await mount()
    await open()
    await choose('help-menu-shortcuts')
    const table = byId('help-shortcuts')
    expect(table).not.toBeNull()
    // 같은 이름의 명령은 한 줄에 묶인다 — 줄 수는 키 있는 명령의 서로 다른 이름 수
    const labels = new Set(COMMANDS.filter((c) => c.keys !== undefined).map((c) => c.label))
    expect(table?.querySelectorAll('li')).toHaveLength(labels.size)
    expect(table?.textContent).toContain(COMMANDS.find((c) => c.id === 'settings')!.keys)
  })

  it('같은 이름의 명령은 한 줄에 키 둘로 묶인다 — 새 탭 ⌥⌘T · ⌘N', async () => {
    await mount()
    await open()
    await choose('help-menu-shortcuts')
    const rows = [...(byId('help-shortcuts')?.querySelectorAll('li') ?? [])]
    const newTab = rows.filter((li) => li.textContent?.startsWith('새 탭'))
    expect(newTab).toHaveLength(1)
    expect(newTab[0].querySelector('kbd')?.textContent).toMatch(/T.*·.*N/)
    // 묻기는 동작을 풀어 쓴 이름이다
    expect(rows.some((li) => li.textContent?.startsWith('채팅 입력칸으로 가기'))).toBe(true)
    // 낮은 창에서 목록만 스크롤한다
    expect(byId('help-shortcuts')?.querySelector('ul')?.className).toContain('overflow-y-auto')
    expect(byId('help-shortcuts')?.className).toContain('max-h-')
  })

  it('문제 알리기는 진단 정보를 내보내고 저장한 파일 이름을 말한다', async () => {
    await mount()
    await open()
    await choose('help-menu-report')
    expect(exportDiagnostics).toHaveBeenCalledTimes(1)
    expect(byId('help-report')?.textContent).toContain('doki-diagnostics.zip')
  })

  it('저장 창을 취소하면 아무 말도 하지 않는다', async () => {
    exportDiagnostics.mockResolvedValue(null)
    await mount()
    await open()
    await choose('help-menu-report')
    expect(exportDiagnostics).toHaveBeenCalledTimes(1)
    expect(byId('help-report')).toBeNull()
  })

  it('내보내기가 실패하면 사유를 보인다', async () => {
    exportDiagnostics.mockRejectedValue(new Error('disk full'))
    vi.spyOn(console, 'error').mockImplementation(() => undefined)
    await mount()
    await open()
    await choose('help-menu-report')
    expect(byId('help-report-failed')).not.toBeNull()
    // 다음 할 일 한 줄과 다시 시도 단추
    expect(byId('help-report')?.textContent).toContain('다시 시도해 주세요')
    exportDiagnostics.mockResolvedValue('/tmp/doki-diagnostics.zip')
    await choose('help-report-retry')
    expect(exportDiagnostics).toHaveBeenCalledTimes(2)
    expect(byId('help-report')?.textContent).toContain('doki-diagnostics.zip')
  })
})
