import { describe, expect, it } from 'vitest'
import { messages } from '.'

// 처음 쓰는 사람 점검(2026-12-07, .impeccable/newbie-2026-12-07.md) 중 화면 이름 행 — 저장 구조·개발 말(브랜치·엔진·HTML·스킬·MCP·PR)을
// 내지 않고, 단추 이름은 누르면 일어나는 일을 말한다(DESIGN.md § 화면 말)
const ko = messages('ko')
const en = messages('en')

describe('newbie 2026-12-07 — names on screen', () => {
  it('N#15 확인 요청 줄에 브랜치 이름을 내지 않는다', () => {
    expect(ko.prReview.byline('mina')).toContain('mina')
    expect(ko.prReview.byline('mina')).not.toMatch(/→|main|app\//)
    expect(en.prReview.byline('mina')).toContain('mina')
    expect(en.prReview.byline('mina')).not.toMatch(/→/)
  })

  it('N#26 자료를 넣은 알림에 파일 형식 꼬리를 떼고 이름만 보인다', () => {
    expect(ko.sources.clip.added('article.md')).toBe('자료로 넣었어요: article')
    expect(ko.sources.clip.added('2026.12 회의.pdf')).toBe('자료로 넣었어요: 2026.12 회의')
    expect(ko.sources.clip.added('README')).toBe('자료로 넣었어요: README')
    expect(en.sources.clip.added('article.md')).toBe('Added to sources: article')
  })

  it('N#27 자료 넣기 안내가 실제 탭 이름 "승인"으로 가리킨다', () => {
    expect(ko.sources.intro).not.toContain('승인 구역')
    expect(ko.sources.intro).toContain(`${ko.knowledge.sections.review.label} 탭에서`)
  })

  it('N#29 위키 초안 진행 줄에 "엔진"을 쓰지 않는다', () => {
    expect(ko.ingestMain.phaseEngine).not.toContain('엔진')
    expect(ko.ingestMain.phaseDone.engine).not.toContain('엔진')
    expect(en.ingestMain.phaseEngine).not.toMatch(/engine/i)
    expect(en.ingestMain.phaseDone.engine).not.toMatch(/engine/i)
  })

  it('N#32 파일 종류의 HTML 을 웹 페이지로 부른다', () => {
    expect(ko.library.kind.html).toBe('웹 페이지')
    expect(en.library.kind.html).toBe('Web page')
  })

  it('N#34 문서 머리의 바뀐 곳 토글 이름이 무엇을 켜는지 말한다', () => {
    expect(ko.wikiDoc.changes.label).toBe('바뀐 곳 표시')
    expect(en.wikiDoc.changes.label).toMatch(/^Show changes/)
  })

  it('N#35 압축·답 남기기 단추가 결과를 말한다', () => {
    expect(ko.chatView.composer.compact).toBe('대화 줄이기')
    expect(ko.chatView.composer.compactHint).not.toContain('압축')
    expect(ko.chatView.composer.compactTitle).not.toContain('압축')
    expect(ko.chatView.messages.save).toBe('노트로 남기기')
    expect(en.chatView.composer.compact).toBe('Shorten chat')
    expect(en.chatView.messages.save).toBe('Save as note')
  })

  it('N#36 / 메뉴를 입력칸 안내와 같은 "명령" 이름으로 부른다', () => {
    expect(ko.chatView.chips.commands).toBe('빠른 명령')
    expect(ko.chatView.chips.skillsLoading).not.toContain('스킬')
    expect(en.chatView.chips.commands).toBe('Quick commands')
    expect(en.chatView.chips.skillsLoading).not.toMatch(/skill/i)
  })

  it('N#38 채팅 허용 방식 설명이 무엇을 묻지 않는지 구체적으로 말한다', () => {
    expect(ko.tools.mode.ask.hint).not.toContain('허용 범위 밖')
    expect(ko.tools.mode.all.hint).not.toContain('주의가 필요해요')
    expect(ko.tools.mode.all.hint).toContain('명령')
    expect(en.tools.mode.all.hint).toMatch(/command/i)
  })

  it('N#39 MCP 설정 제목과 붙여 넣기 오류에 MCP·JSON 을 내지 않는다', () => {
    expect(ko.settings.mcp.title).toBe('외부 도구 연결')
    expect(ko.mcp.notJson).not.toContain('JSON')
    expect(en.settings.mcp.title).toBe('External tools')
    expect(en.mcp.notJson).not.toContain('JSON')
  })

  it('N#40 비교 화면의 "견주기"를 "비교"로 부른다', () => {
    expect(ko.wikiPanes.diff.rebase).toBe('지금 글과 다시 비교')
    expect(ko.wikiPanes.diff.moved).not.toContain('견주')
  })

  it('N#42 채팅 답 실패에 PR 대신 확인 요청이라고 말한다', () => {
    expect(ko.githubMain.filesUnread).not.toContain('PR')
    expect(ko.githubMain.filesUnread).toContain('GitHub 확인 요청')
    expect(en.githubMain.filesUnread).not.toMatch(/\bPR\b/)
  })

  it('N#44 그래프가 community 를 "묶음" 하나로 부른다', () => {
    const texts = [ko.graph.weak(2), ko.graph.community, ko.graph.communityN(1)]
    for (const text of texts) expect(text).not.toContain('주제 무리')
    expect(ko.graph.community).toBe('묶음')
    expect(en.graph.community).toBe('Cluster')
  })
})
