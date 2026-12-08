// 답 끝 소리 — 고른 값을 이 컴퓨터(localStorage)에 둔다. 설정 파일·Rust 는 건드리지 않는다.
// 저장소가 막혔거나 던지면(사생활 보호 모드 등) 기본값으로 — 소리는 없어도 되는 기능이다.

/** 고를 수 있는 소리 — 합성 방법은 `agent-sound-player.ts` 가 안다 */
export const AGENT_SOUNDS = ['chirp', 'two-tone'] as const
export type AgentSound = (typeof AGENT_SOUNDS)[number]

/** 저장하는 값 — 소리 하나, 또는 끄기 */
export type AgentSoundPref = AgentSound | 'off'

/** 처음에는 조용하다 — 일하는 소리를 허락 없이 내지 않는다. 종 단추에서 고른다 */
export const DEFAULT_AGENT_SOUND: AgentSoundPref = 'off'

const KEY = 'doki:agent-sound'

const isPref = (value: unknown): value is AgentSoundPref =>
  value === 'off' || AGENT_SOUNDS.some((sound) => sound === value)

export const readAgentSound = (): AgentSoundPref => {
  try {
    const stored = window.localStorage.getItem(KEY)
    return isPref(stored) ? stored : DEFAULT_AGENT_SOUND
  } catch {
    return DEFAULT_AGENT_SOUND
  }
}

/** 저장한다 — 못 쓰면 조용히 넘어간다(이번 실행에서만 고른 값이 없는 셈) */
export const writeAgentSound = (pref: AgentSoundPref): void => {
  try {
    window.localStorage.setItem(KEY, pref)
  } catch {
    // 저장소가 막혔다 — 다음 실행은 기본값이다
  }
}
