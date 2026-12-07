import { describe, expect, it } from 'vitest'
import { messages } from '.'

// 처음 쓰는 사람 점검(2026-12-07, .impeccable/newbie-2026-12-07.md) 중 실패·안내 문장 행 — 저장 구조 이름을 내지 않고,
// 실패 문장은 다음 할 일 하나로 끝나며, 어미는 해요체다(DESIGN.md § 화면 말)
const ko = messages('ko')
const en = messages('en')

describe('newbie 2026-12-07 — failure and guidance copy', () => {
  it('N#12 상태 되돌리기 단추는 결과로 부르고, 안내 문장이 같은 이름을 인용한다', () => {
    expect(ko.vaultSettings.restore).not.toContain('되돌리기')
    expect(ko.vaultSettings.restoreHint).toContain('내 문서는 지우지 않아요')
    expect(ko.vaultSettings.restoreHint.startsWith(ko.vaultSettings.restore)).toBe(true)
    expect(ko.sync.stuck).toContain(`"${ko.vaultSettings.restore}"`)
    expect(ko.mainErrors.teamPending('x')).toContain(`"${ko.vaultSettings.restore}"`)
    for (const text of [ko.syncMain.mergeFailed, ko.noteRun.stuck, ko.noteRun.undoStuck]) {
      expect(text).toContain(`"${ko.vaultSettings.restore}"`)
      expect(text).not.toContain('보관함 상태를 되돌린')
    }
    expect(en.vaultSettings.restore).not.toMatch(/restore/i)
    expect(en.vaultSettings.restoreHint).toMatch(/doesn't delete your documents/)
    expect(en.sync.stuck).toContain(`"${en.vaultSettings.restore}"`)
    expect(en.mainErrors.teamPending('x')).toContain(`"${en.vaultSettings.restore}"`)
    for (const text of [en.syncMain.mergeFailed, en.noteRun.stuck, en.noteRun.undoStuck]) {
      expect(text).toContain(`"${en.vaultSettings.restore}"`)
    }
    expect(ko.syncMain.restoreSwitch).not.toContain('되돌리지')
    expect(en.syncMain.restoreLocal('a')).not.toMatch(/restor/i)
  })

  it('N#13 넣기 전 검사의 정보 칸 결함은 "속성 블록·탭" 대신 페이지 맨 위 정보 칸으로 말하고 페이지를 열게 한다', () => {
    for (const key of ['tabIndent', 'duplicateKey', 'listUnderValue', 'frontmatter'] as const) {
      expect(ko.verifyDefect[key]).not.toContain('속성 블록')
      expect(ko.verifyDefect[key]).toContain('페이지 맨 위 정보 칸')
      expect(ko.verifyDefect[key]).toContain('그 페이지를 열어')
      expect(en.verifyDefect[key]).not.toMatch(/properties block/i)
    }
  })

  it('N#19 그대로 화면 문장이 되는 실패 문구는 다음 할 일로 끝난다', () => {
    for (const text of [
      ko.mainErrors.badRequest,
      ko.mainErrors.saveFailed,
      ko.engineFailure.unknown,
      ko.engineFailure.sessionExpired('')
    ]) {
      expect(text).toMatch(/주세요$/)
    }
    for (const text of [
      en.mainErrors.badRequest,
      en.mainErrors.saveFailed,
      en.engineFailure.unknown,
      en.engineFailure.sessionExpired('')
    ]) {
      expect(text).toMatch(/\. [A-Z][^.]+$/)
    }
  })

  it('N#41 넣을 페이지가 없을 때 "딸린 파일" 대신 자료 파일이라고 말한다', () => {
    expect(ko.review.confirmNone).not.toContain('딸린')
    expect(ko.review.confirmNone).toContain('자료 파일')
  })

  it('N#45 위키 초안 검사의 기억 파일·실행 기록 결함은 위키 초안을 다시 만들게 한다', () => {
    for (const key of [
      'memoryMissing',
      'memoryLong',
      'memoryRepeated',
      'memoryLineLong',
      'runLogMissing'
    ] as const) {
      expect(ko.verifyDefect[key]).not.toMatch(/기억 파일|위키화/)
      expect(ko.verifyDefect[key]).toMatch(/위키 초안을 다시 만들어 주세요$/)
      expect(en.verifyDefect[key]).not.toMatch(/memory file|wikify/i)
      expect(en.verifyDefect[key]).toMatch(/Make the wiki draft again$/)
    }
  })

  it('N#46 어미가 해요체다 — 한다체·합니다체·명령형·"실패" 꼬리를 쓰지 않는다', () => {
    const lines = [
      ko.wiki.mergeAliasFailed('x'),
      ko.vaultMain.pickNewWindow,
      ko.review.items.stale,
      ko.shell.unsavedDetail,
      ko.diagnostics.traceHint
    ]
    for (const line of lines) expect(line).not.toMatch(/했다[:.]?|둡니다|실패\)|하세요|추세요/)
  })

  it('N#47(넘김) 원문이 뒤에 붙는 리드 문구에는 꼬리를 달지 않는다 — 할 일이 원문 앞에 끼면 문장이 꼬인다', () => {
    // 어댑터(lib/tauri-api/sync.ts)가 "${리드}${원문}" 으로 잇고, review-text publishFailedText 는 올리기 머리를 글자로 떼어 낸다
    expect(ko.syncMain.pushFailed).toBe(ko.review.publishFailedHead)
    expect(en.syncMain.pushFailed).toBe(en.review.publishFailedHead)
    for (const text of [
      ko.syncMain.fetchFailed,
      ko.syncMain.pushFailed,
      ko.githubMain.sendFailed(500)
    ]) {
      expect(text).not.toMatch(/주세요/)
    }
  })
})
