// @vitest-environment jsdom
// 문서 머리가 셸에 거는 일 — 미리보기 들어가기·나오기와 트리 요청. 사이드바 가림은 App 이 store 의 preview 로 파생한다.
import { beforeEach, describe, expect, it } from 'vitest'
import { useWorkbench } from './workbench'

const reset = (chatOpen: boolean): void =>
  useWorkbench.setState({
    view: 'doc',
    chatOpen,
    preview: null,
    treeRequest: null,
    sidebarPane: 'tags'
  })

describe('미리보기', () => {
  it('들어가면 채팅 칸을 닫고, 나오면 들어가기 전 값으로 돌린다', () => {
    for (const chat of [true, false]) {
      reset(chat)
      useWorkbench.getState().enterPreview()
      expect(useWorkbench.getState()).toMatchObject({ preview: { chat }, chatOpen: false })
      useWorkbench.getState().leavePreview()
      expect(useWorkbench.getState()).toMatchObject({ preview: null, chatOpen: chat })
    }
  })

  it('문서 화면이 아니면 들어가지 않고, 이미 안이면 다시 들어가도 기억을 덮지 않는다', () => {
    reset(true)
    useWorkbench.setState({ view: 'home' })
    useWorkbench.getState().enterPreview()
    expect(useWorkbench.getState().preview).toBeNull()
    expect(useWorkbench.getState().chatOpen).toBe(true)

    useWorkbench.setState({ view: 'doc' })
    useWorkbench.getState().enterPreview()
    useWorkbench.getState().enterPreview()
    expect(useWorkbench.getState().preview).toEqual({ chat: true })
  })

  it('나오면서 채팅 칸 값을 줄 수 있다 — 미리보기 중에 열린 칸을 닫지 않는다', () => {
    reset(false)
    useWorkbench.getState().enterPreview()
    useWorkbench.getState().leavePreview(true)
    expect(useWorkbench.getState()).toMatchObject({ preview: null, chatOpen: true })
  })

  it('나오는 규칙은 한 곳이다 — 인자 없는 나오기는 채팅 칸이 문서 위에 뜨는 좁은 창이면 접힌 채, 넓으면 들어가기 전 값', () => {
    const was = window.innerWidth
    try {
      for (const [width, expected] of [
        [700, false],
        [1400, true]
      ] as const) {
        Object.defineProperty(window, 'innerWidth', { value: width, configurable: true })
        reset(true)
        useWorkbench.getState().enterPreview()
        useWorkbench.getState().leavePreview()
        expect(useWorkbench.getState().chatOpen, String(width)).toBe(expected)
      }
    } finally {
      Object.defineProperty(window, 'innerWidth', { value: was, configurable: true })
    }
  })

  it('미리보기가 아닐 때 나오기는 아무것도 하지 않는다', () => {
    reset(false)
    useWorkbench.getState().leavePreview()
    expect(useWorkbench.getState().chatOpen).toBe(false)
  })
})

describe('트리 요청', () => {
  beforeEach(() => reset(true))

  it('요청마다 새 객체이고 파일 칸을 보이게 한다', () => {
    useWorkbench.getState().requestTree('rename', 'wiki/a.md')
    const first = useWorkbench.getState().treeRequest
    expect(first).toEqual({ kind: 'rename', rel: 'wiki/a.md' })
    expect(useWorkbench.getState().sidebarPane).toBe('files')
    useWorkbench.getState().requestTree('rename', 'wiki/a.md')
    expect(useWorkbench.getState().treeRequest).not.toBe(first)
  })

  it('미리보기 중이면 먼저 나온다 — 이름 칸·확인 창이 보여야 한다', () => {
    reset(true)
    useWorkbench.getState().enterPreview()
    useWorkbench.getState().requestTree('trash', 'wiki/a.md')
    expect(useWorkbench.getState()).toMatchObject({
      preview: null,
      chatOpen: true,
      treeRequest: { kind: 'trash', rel: 'wiki/a.md' }
    })
  })
})
