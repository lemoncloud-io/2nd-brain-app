// 미리보기(양옆 칸 숨김)의 계산 — 들어가기 전 값이 나올 때 그대로 돌아오는가, 미리보기 중 칸을 열면 어떻게 되는가.
import { describe, expect, it } from 'vitest'
import { previewExit, restoredChat, shownPanels } from './preview-mode'

describe('shownPanels', () => {
  it('미리보기 중에는 두 칸 다 숨고, 아니면 칸이 든 값 그대로다', () => {
    expect(shownPanels(null, { sidebar: true, chat: false })).toEqual({
      sidebar: true,
      chat: false
    })
    expect(shownPanels({ chat: true }, { sidebar: true, chat: true })).toEqual({
      sidebar: false,
      chat: false
    })
  })

  it('들어갔다 나오면 들어가기 전 값이다 — 접혀 있던 칸은 접힌 채, 열려 있던 칸은 열린 채', () => {
    for (const sidebar of [true, false]) {
      for (const chat of [true, false]) {
        const before = { sidebar, chat }
        const preview = { chat: before.chat }
        // 들어간 동안
        expect(shownPanels(preview, before)).toEqual({ sidebar: false, chat: false })
        // 나올 때: 아무도 칸을 열지 않았으니(채팅 칸은 들어가며 닫혔다) 기억한 값
        expect(previewExit({ view: 'home', chatOpen: false })).toBe(false)
        expect(restoredChat(preview, false)).toBe(before.chat)
        // 나온 뒤 사이드바는 가리기만 했으니 sidebarShown 값 그대로다
        expect(shownPanels(null, before)).toEqual(before)
      }
    }
  })
})

describe('previewExit', () => {
  it('문서 화면에서 칸이 닫힌 채면 그대로 둔다', () => {
    expect(previewExit({ view: 'doc', chatOpen: false })).toBeNull()
  })

  it('다른 화면·홈·웹 탭으로 가면 끝낸다 — 채팅 칸은 들어가기 전 값(false)', () => {
    for (const view of ['home', 'knowledge', 'web', 'guide', 'start'] as const) {
      expect(previewExit({ view, chatOpen: false })).toBe(false)
    }
  })

  it('미리보기 중에 채팅 칸이 열리면(어느 길이든) 끝내고 열린 채로 둔다(true)', () => {
    expect(previewExit({ view: 'doc', chatOpen: true })).toBe(true)
    // 다른 화면으로 가면서 열려도 사용자가 연 것이다
    expect(previewExit({ view: 'home', chatOpen: true })).toBe(true)
  })
})

describe('restoredChat — 채팅 칸이 문서 위에 뜨는 좁은 창', () => {
  it('들어가기 전에 열려 있던 채팅 칸도 접힌 채로 나온다', () => {
    expect(restoredChat({ chat: true }, true)).toBe(false)
    expect(restoredChat({ chat: true }, false)).toBe(true)
    expect(restoredChat({ chat: false }, false)).toBe(false)
  })
})
