// 답 끝 소리가 쓰는 AudioContext 하나 — 첫 화면 묶음에 들어가는 작은 몫이다(합성은 agent-sound-player.ts 가 쓸 때 받는다).
// WKWebView 는 사용자 몸짓 전의 AudioContext 를 멈춰 둔다 — 질문을 보내는 순간(몸짓 안)에 resume 해 두어야
// 답이 끝날 때 소리가 난다. 실패는 삼키고 기록만 남긴다(소리가 안 나는 것뿐이다).
import { readAgentSound, type AgentSound } from './agent-sound-pref'
import { reportError } from './report-error'

/** 소리가 안 나는 것뿐이라 오류가 아니라 경고로 — 배포본에는 DevTools 가 없어 앱 기록(main.log)이 유일한 흔적이다 */
export const warnAudio = (what: string, cause: unknown): void =>
  reportError({
    level: 'warn',
    message: `agent-sound: ${what}: ${cause instanceof Error ? cause.message : String(cause)}`
  })

let context: AudioContext | null = null

type AudioWindow = Window & { webkitAudioContext?: typeof AudioContext }

export const audioContext = (): AudioContext | null => {
  if (context !== null) return context
  const Ctor = window.AudioContext ?? (window as AudioWindow).webkitAudioContext
  if (Ctor === undefined) return null
  try {
    context = new Ctor()
  } catch (error) {
    warnAudio('no audio context', error)
    return null
  }
  return context
}

/** 몸짓 안에서 부른다 — 멈춰 있는 컨텍스트를 깨운다 */
export const primeAudio = (): void => {
  const ctx = audioContext()
  if (ctx === null || ctx.state !== 'suspended') return
  ctx.resume().catch((error: unknown) => warnAudio('resume failed', error))
}

/** 질문을 보내는 몸짓 안에서 부른다 — 소리를 껐으면 컨텍스트도 만들지 않는다 */
export const primeAnswerAudio = (): void => {
  if (readAgentSound() !== 'off') primeAudio()
}

/** 소리 재생기는 쓸 때 받는다 — 첫 화면 묶음에 합성 코드를 싣지 않는다. 못 받으면 기록만 남기고 삼킨다(소리가 안 나는 것뿐이다) */
export const playAgentSoundLazy = (sound: AgentSound): void => {
  void import('./agent-sound-player')
    .then((player) => player.playAgentSound(sound))
    .catch((error: unknown) => warnAudio('could not load the player', error))
}
