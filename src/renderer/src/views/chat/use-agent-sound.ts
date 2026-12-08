// 답이 끝나면 고른 소리를 낸다 — 세션이 알려 주는 "잘 끝난 답"(ChatSession.answerDone)을 들을 때.
// 어느 대화든 그 대화의 답이 끝나면 한 번 난다. 멈춤(■)·실패·압축은 세션이 이미 걸러 준다.
// 끄면 재생기를 받지도 않는다. 오디오를 깨우는 일은 질문을 보내는 몸짓 안에서 한다(lib/audio-context.ts primeAnswerAudio).
import { useEffect, useRef } from 'react'
import { readAgentSound } from '../../lib/agent-sound-pref'
import { warnAudio } from '../../lib/audio-context'
import type { ChatSession } from './use-chat-session'

export const useAgentSound = (answerDone: ChatSession['answerDone']): void => {
  // 마운트 때 이미 있던 값은 이번 실행의 소리가 아니다 — 바뀔 때만
  const heard = useRef(answerDone?.seq ?? 0)
  useEffect(() => {
    const seq = answerDone?.seq ?? 0
    if (seq === heard.current) return
    heard.current = seq
    const pref = readAgentSound()
    if (pref === 'off') return
    // 재생기는 쓸 때 받는다 — 첫 화면 묶음에 합성 코드를 싣지 않는다
    void import('../../lib/agent-sound-player')
      .then((player) => player.playAgentSound(pref))
      .catch((failure: unknown) => warnAudio('could not load the player', failure))
  }, [answerDone])
}
