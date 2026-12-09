// @vitest-environment jsdom
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { useWorkbench } from '../store/workbench'
import { StartLanding } from './start-landing'

// 준비 상태만 바꿔 끼운다 — 연결·보관함이 'ok' 가 되는 순간이 첫 준비를 마친 때다
const setup = vi.hoisted(() => ({ engine: 'checking', vault: 'checking' }))
vi.mock('../hooks/use-setup', () => ({ useSetup: () => setup }))

// react-dom 의 act 를 쓰는 시험임을 알린다 — 빠지면 act 경고가 찍힌다
;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

let root: Root | null = null
const mount = (): void => {
  const host = document.createElement('div')
  document.body.append(host)
  root = createRoot(host)
  act(() => root!.render(<StartLanding />))
}
const unmount = (): void => {
  act(() => root?.unmount())
  root = null
}
const finishSetup = (): void => {
  setup.engine = 'ok'
  setup.vault = 'ok'
  act(() => root!.render(<StartLanding />))
}

beforeEach(() => {
  localStorage.clear()
  setup.engine = 'checking'
  setup.vault = 'checking'
  useWorkbench.setState({ tourOpen: false })
})
afterEach(unmount)

describe('첫 준비를 마치면 소개 투어', () => {
  it('처음 준비를 마친 순간 한 번 열린다', () => {
    mount()
    expect(useWorkbench.getState().tourOpen).toBe(false)
    finishSetup()
    expect(useWorkbench.getState().tourOpen).toBe(true)
  })

  // 보관함을 지워 준비를 다시 하거나(시작 기록이 지워진다) 다음 실행에서 또 뜨면 안 된다
  it('한 번 본 뒤에는 준비를 다시 마쳐도 또 열리지 않는다', () => {
    mount()
    finishSetup()
    unmount()
    useWorkbench.setState({ tourOpen: false })
    localStorage.removeItem('second-brain.start.done')
    setup.engine = 'checking'
    setup.vault = 'checking'
    mount()
    finishSetup()
    expect(useWorkbench.getState().tourOpen).toBe(false)
  })

  // 이미 준비를 끝낸 사람이 앱을 열면(업데이트 뒤 첫 실행 포함) 투어가 끼어들지 않는다
  it('이미 준비를 끝낸 사람이 앱을 열 때는 열리지 않는다', () => {
    localStorage.setItem('second-brain.start.done', '1')
    setup.engine = 'ok'
    setup.vault = 'ok'
    mount()
    expect(useWorkbench.getState().tourOpen).toBe(false)
  })
})
