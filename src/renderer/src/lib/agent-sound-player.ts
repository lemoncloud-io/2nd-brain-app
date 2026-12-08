// 답 끝 소리 합성 — 파일 없이 OscillatorNode 로 만든다. 처음 소리를 낼 때 받는다(import() — 첫 화면 묶음 밖).
import { audioContext, warnAudio } from './audio-context'
import type { AgentSound } from './agent-sound-pref'

type Note = { at: number; length: number; from: number; to: number; peak: number }

/** 소리별 음 — Hz 는 from → to 로 미끄러진다 */
const NOTES: Record<AgentSound, Note[]> = {
  // 짧게 올라가는 한 번
  chirp: [{ at: 0, length: 0.16, from: 880, to: 1760, peak: 0.18 }],
  // 낮은 음 뒤에 높은 음
  'two-tone': [
    { at: 0, length: 0.14, from: 660, to: 660, peak: 0.16 },
    { at: 0.16, length: 0.2, from: 880, to: 880, peak: 0.16 }
  ]
}

/** 소리를 한 번 낸다 — 못 내면(컨텍스트 없음·차단) 기록만 남기고 삼킨다 */
export const playAgentSound = (sound: AgentSound): void => {
  try {
    const ctx = audioContext()
    if (ctx === null) return
    // 몸짓 밖에서 불려도 한 번 더 깨워 본다 — 막히면 아래 소리는 조용히 사라진다
    if (ctx.state === 'suspended') {
      ctx.resume().catch((error: unknown) => warnAudio('resume failed', error))
    }
    const start = ctx.currentTime + 0.02
    for (const note of NOTES[sound]) {
      const osc = ctx.createOscillator()
      const gain = ctx.createGain()
      const at = start + note.at
      osc.type = 'sine'
      osc.frequency.setValueAtTime(note.from, at)
      osc.frequency.exponentialRampToValueAtTime(note.to, at + note.length)
      // 딱 소리가 나지 않게 빨리 올라가 부드럽게 줄인다
      gain.gain.setValueAtTime(0.0001, at)
      gain.gain.exponentialRampToValueAtTime(note.peak, at + 0.015)
      gain.gain.exponentialRampToValueAtTime(0.0001, at + note.length)
      osc.connect(gain).connect(ctx.destination)
      osc.start(at)
      osc.stop(at + note.length + 0.02)
    }
  } catch (error) {
    warnAudio('play failed', error)
  }
}
