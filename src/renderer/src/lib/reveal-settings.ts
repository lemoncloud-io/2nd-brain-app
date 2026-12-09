// 다른 화면이 설정의 한 묶음으로 바로 데려올 때 — 설정 대화상자를 열고 그 묶음까지 내려가 제목에 초점을 둔다.
import { useWorkbench } from '../store/workbench'

/** 설정의 GitHub 묶음 — 받기 줄의 "로그인" 이 데려오는 곳 */
export const GITHUB_SECTION = 'settings-github'

/** 설정의 보관함 묶음 — 사이드바 보관함 이름의 "바꾸기" 가 데려오는 곳 */
export const VAULT_SECTION = 'settings-vault'

/** 설정의 AI 묶음(엔진·모델) — 채팅 맨 아래 모델 메뉴의 "설정에서 AI 바꾸기" 가 데려오는 곳 */
export const AI_SECTION = 'ai-settings'

/** 설정의 채팅 묶음(묻는 방식) — 채팅 맨 아래 묻는 방식 메뉴의 "설정에서 더 보기" 가 데려오는 곳 */
export const CHAT_SECTION = 'settings-chat'

/**
 * 설정 대화상자를 열고 그 묶음으로 내려간다 — 대화상자 조각을 받는 동안은 대화상자가 `settingsSection` 을 받아 내려간다.
 * 옛 설정 화면 때의 이름을 그대로 둔다(부르는 곳이 여럿)
 */
export const revealSettingsSection = (id: string): void => useWorkbench.getState().openSettings(id)

/**
 * 그 묶음으로 스크롤해 제목(`<id>-title`)에 초점을 둔다. 대화상자는 마운트 직후라 아직 크기가 없을 수 있어
 * 보일 때까지 기다린다 — 최대 60프레임(약 1초). 그래도 안 보이면 설정 맨 위에 둔다:
 * 설정은 이미 열렸고 그 묶음은 스크롤하면 있다. onDone 은 스크롤한 직후(또는 포기한 때) 한 번 부른다
 */
export const scrollToSettingsSection = (id: string, onDone?: () => void): void => {
  const attempt = (tries: number): void => {
    requestAnimationFrame(() => {
      const section = document.getElementById(id)
      if (!section || section.offsetParent === null) {
        if (tries > 0) attempt(tries - 1)
        else onDone?.()
        return
      }
      section.scrollIntoView({ block: 'start' })
      document.getElementById(`${id}-title`)?.focus({ preventScroll: true })
      onDone?.()
    })
  }
  attempt(60)
}
