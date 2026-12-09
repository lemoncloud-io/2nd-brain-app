// @vitest-environment jsdom
import { describe, expect, it } from 'vitest'
import { COMMANDS, availableCommands, commandForKey } from './commands'
import { useWorkbench } from '../store/workbench'

describe('commands — test: commands.ts', () => {
  it('단축키는 한 키에 하나, 표에 있는 것만 잡힌다', () => {
    const seen = new Set<string>()
    for (const c of COMMANDS) {
      if (!c.shortcut) continue
      const key = `${c.shortcut.alt ? 'alt+' : ''}${c.shortcut.code}`
      expect(seen.has(key), key).toBe(false)
      seen.add(key)
    }
    expect(commandForKey('KeyT', false)).toBeUndefined()
    expect(commandForKey('KeyT', true)?.id).toBe('tab-new')
    expect(commandForKey('KeyZ', false)).toBeUndefined()
  })

  it('새 탭·숫자 탭 명령이 표에 있다 — 새 탭 열기는 팔레트에 안 보인다', () => {
    expect(commandForKey('KeyN', false)?.id).toBe('note-new')
    expect(commandForKey('Digit1', false)?.id).toBe('tab-1')
    expect(commandForKey('Digit8', false)?.id).toBe('tab-8')
    expect(commandForKey('Digit9', false)?.id).toBe('tab-last')
    useWorkbench.setState({ view: 'doc', selectedPage: null, paletteOpen: false, editing: null })
    const ids = availableCommands(useWorkbench.getState()).map((c) => c.id)
    expect(ids).not.toContain('note-new')
    expect(ids).not.toContain('tab-1')
    expect(ids).not.toContain('tab-last')
  })

  it('묻기는 동작을 풀어 쓴 이름이다 — 팔레트 행도 같은 이름', () => {
    expect(COMMANDS.find((c) => c.id === 'ask')?.label).toBe('채팅 입력칸으로 가기')
  })

  it('⌘, 는 설정이다 — 표에서만 정해지고, 탭 닫기(⌥⌘W)와 키가 겹치지 않는다', () => {
    expect(commandForKey('Comma', false)?.id).toBe('settings')
    expect(commandForKey('Comma', true)).toBeUndefined()
    expect(commandForKey('KeyW', true)?.id).toBe('tab-close')
    expect(commandForKey('KeyW', false)).toBeUndefined()
    useWorkbench.setState({ view: 'doc', selectedPage: null, paletteOpen: false, editing: null })
    COMMANDS.find((c) => c.id === 'settings')!.run(useWorkbench.getState())
    expect(useWorkbench.getState().settingsOpen).toBe(true)
  })

  it('설정은 글을 고치는 중이면 양보한다 — 팔레트 목록에서도 빠진다', () => {
    const settings = COMMANDS.find((c) => c.id === 'settings')!
    const state = useWorkbench.getState()
    expect(settings.when?.(state, { editing: true, textarea: false })).toBe(false)
    expect(settings.when?.(state, { editing: false, textarea: false })).toBe(true)
    useWorkbench.setState({ view: 'doc', paletteOpen: false, editing: 'wiki/a.md' })
    expect(availableCommands(useWorkbench.getState()).map((c) => c.id)).not.toContain('settings')
    useWorkbench.setState({ editing: null })
    expect(availableCommands(useWorkbench.getState()).map((c) => c.id)).toContain('settings')
  })

  it('팔레트 목록은 지금 부를 수 있는 것만, 팔레트 자신은 뺀다', () => {
    useWorkbench.setState({ view: 'doc', selectedPage: null, paletteOpen: false, editing: null })
    const ids = availableCommands(useWorkbench.getState()).map((c) => c.id)
    expect(ids).not.toContain('palette')
    expect(ids).not.toContain('palette-commands')
    expect(ids).not.toContain('find')
    useWorkbench.setState({ selectedPage: 'wiki/a.md' })
    const withPage = availableCommands(useWorkbench.getState()).map((c) => c.id)
    expect(withPage).toEqual(expect.arrayContaining(['find', 'back', 'tab-new']))
    // 편집기가 열려 있으면 이동·찾기는 목록에서 빠진다(초점 대신 store 편집 상태)
    useWorkbench.setState({ editing: 'wiki/a.md' })
    const whileEditing = availableCommands(useWorkbench.getState()).map((c) => c.id)
    expect(whileEditing).not.toContain('back')
    expect(whileEditing).not.toContain('find')
    expect(whileEditing).toContain('tab-new')
    useWorkbench.setState({ editing: null })
  })

  it('아무 페이지나 열기는 지금 페이지 말고 고를 페이지가 있을 때만 보이고, 그 페이지로 간다', () => {
    const pages = (rels: string[]): ReturnType<typeof useWorkbench.getState>['pages'] =>
      rels.map((rel) => ({ rel })) as ReturnType<typeof useWorkbench.getState>['pages']
    const ids = (): string[] => availableCommands(useWorkbench.getState()).map((c) => c.id)
    useWorkbench.setState({
      view: 'doc',
      selectedPage: 'wiki/a.md',
      editing: null,
      pages: pages(['wiki/a.md', 'wiki/INDEX.md'])
    })
    expect(ids()).not.toContain('random-page')
    useWorkbench.setState({ pages: pages(['wiki/a.md', 'wiki/b.md']) })
    expect(ids()).toContain('random-page')
    COMMANDS.find((c) => c.id === 'random-page')!.run(useWorkbench.getState())
    expect(useWorkbench.getState().selectedPage).toBe('wiki/b.md')
    useWorkbench.setState({ pages: null, selectedPage: null })
  })
})
