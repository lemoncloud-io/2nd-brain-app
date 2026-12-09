// @vitest-environment jsdom
// 창 머리줄 보관함 상태 알약 — 사이드바 받기 줄과 같은 상태(useSetup)를 한 낱말 묶음으로.
import { afterEach, describe, expect, it } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import type { SyncState } from '../../../../shared/ipc-contract'
import { SetupContext } from '../../hooks/use-setup'
import { useWorkbench } from '../../store/workbench'
import { getLocale } from '../../lib/i18n'
import { VaultStatePill } from './vault-state-pill'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const roots: Root[] = []

const sync = (over: Partial<SyncState> = {}): SyncState => ({
  received: 0,
  conflicts: [],
  at: null,
  error: null,
  running: false,
  ahead: 0,
  aheadFiles: [],
  newDocs: [],
  behind: 0,
  shared: null,
  skipped: null,
  held: null,
  via: null,
  ...over
})

const pill = (state: {
  remote: { url: string; webUrl: string } | null
  remoteKnown: boolean
  sync: SyncState
}): HTMLElement => {
  const container = document.createElement('div')
  document.body.appendChild(container)
  const root = createRoot(container)
  roots.push(root)
  act(() =>
    root.render(
      <SetupContext.Provider value={state as never}>
        <VaultStatePill />
      </SetupContext.Provider>
    )
  )
  return container.querySelector<HTMLElement>('[data-testid="vault-state-pill"]')!
}

const team = { url: 'https://github.com/acme/notes.git', webUrl: 'https://github.com/acme/notes' }

afterEach(() => {
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
})

describe('보관함 상태 알약', () => {
  it('팀 저장소가 없다고 확인했으면 "내 PC 에만"', () => {
    const el = pill({ remote: null, remoteKnown: true, sync: sync() })
    expect(el.textContent).toBe('내 PC 에만')
    expect(el.getAttribute('data-state')).toBe('solo')
  })

  it('아직 읽는 중이면 확인 중 — 내 PC 에만 이라고 단정하지 않는다', () => {
    expect(pill({ remote: null, remoteKnown: false, sync: sync() }).textContent).toBe('확인 중…')
  })

  it('팀과 맞으면 "팀과 맞음"', () => {
    const el = pill({ remote: team, remoteKnown: true, sync: sync({ at: Date.now() }) })
    expect(el.textContent).toBe('팀과 맞음')
    expect(el.getAttribute('data-state')).toBe('synced')
  })

  it('받을 것·보낼 것이 있으면 그 수를 말한다', () => {
    expect(
      pill({ remote: team, remoteKnown: true, sync: sync({ behind: 2, ahead: 3 }) }).textContent
    ).toBe('받을 것 2 · 보낼 것 3')
    expect(pill({ remote: team, remoteKnown: true, sync: sync({ ahead: 1 }) }).textContent).toBe(
      '보낼 것 1'
    )
  })

  it('올리면 툴팁에 팀 저장소 이름·보낼 것·받을 것·확인한 시각이 있다', () => {
    const at = new Date(2026, 11, 8, 14, 3).getTime()
    const el = pill({ remote: team, remoteKnown: true, sync: sync({ at, ahead: 1, behind: 4 }) })
    const tip = el.getAttribute('title')!
    expect(tip).toContain('acme/notes')
    expect(tip).toContain('보낼 것 1')
    expect(tip).toContain('받을 것 4')
    expect(tip).toContain(new Date(at).toLocaleTimeString(getLocale()))
  })

  it('받으러 나가 보니 팀 저장소가 없었으면 그것도 내 PC 에만이다', () => {
    expect(
      pill({ remote: null, remoteKnown: false, sync: sync({ skipped: 'no-remote' }) }).textContent
    ).toBe('내 PC 에만')
  })

  it('누르면 설정으로 간다', () => {
    useWorkbench.setState({ view: 'doc' })
    const el = pill({ remote: team, remoteKnown: true, sync: sync() })
    act(() => el.click())
    expect(useWorkbench.getState()).toMatchObject({
      view: 'doc',
      settingsOpen: true,
      settingsSection: 'settings-github'
    })
  })
})
