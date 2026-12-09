// 3D 그래프를 그릴지 말지 — 움직이는 것이 없으면 라이브러리 루프를 멈춘다(그리지 않는다).
// 그리는 때: 자동 회전, 카메라가 움직인다(손·감속·전환), 성장 재생, 고른 점의 흐르는 점, 그리고 무언가 바뀌어
// 한동안 그려 달라고 찌른 때(poke — 호버·필터·고르기·무대 전환). 쉬는 프레임이 IDLE_FRAMES 번 이어지면 멈춘다
export type RedrawInput = {
  autoRotate: boolean
  playing: boolean
  sparks: boolean
  cameraMoved: boolean
  /** 찌른 뒤 이때까지는 그린다(performance.now 기준) */
  pokedUntil: number
  now: number
}

/** 이 프레임을 그려야 하나 */
export const wantsFrame = (s: RedrawInput): boolean =>
  s.autoRotate || s.playing || s.sparks || s.cameraMoved || s.now < s.pokedUntil

/** 멈추기 전에 쉬는 프레임 수 — 감속이 막 끝난 프레임에서 바로 멈추지 않게 */
export const IDLE_FRAMES = 2

/** 프레임마다 부르면 'run'(그리기 시작)·'pause'(멈춤)·'keep'(그대로) 중 하나를 준다 */
export const makeRedraw = (): ((s: RedrawInput, running: boolean) => 'run' | 'pause' | 'keep') => {
  let idle = 0
  return (s, running) => {
    if (wantsFrame(s)) {
      idle = 0
      return running ? 'keep' : 'run'
    }
    if (!running) return 'keep'
    idle += 1
    return idle >= IDLE_FRAMES ? 'pause' : 'keep'
  }
}
