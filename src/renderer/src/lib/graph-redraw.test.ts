import { describe, expect, it } from 'vitest'
import { IDLE_FRAMES, makeRedraw, wantsFrame, type RedrawInput } from './graph-redraw'

const still: RedrawInput = {
  autoRotate: false,
  playing: false,
  sparks: false,
  cameraMoved: false,
  pokedUntil: 0,
  now: 1000
}

describe('graph-redraw', () => {
  it('draws while anything moves', () => {
    expect(wantsFrame(still)).toBe(false)
    expect(wantsFrame({ ...still, autoRotate: true })).toBe(true)
    expect(wantsFrame({ ...still, playing: true })).toBe(true)
    expect(wantsFrame({ ...still, sparks: true })).toBe(true)
    expect(wantsFrame({ ...still, cameraMoved: true })).toBe(true)
    expect(wantsFrame({ ...still, pokedUntil: 1001 })).toBe(true)
  })

  it('pauses only after IDLE_FRAMES still frames and resumes on the first moving one', () => {
    const decide = makeRedraw()
    let running = true
    const out: string[] = []
    for (let i = 0; i < IDLE_FRAMES; i += 1) {
      const d = decide(still, running)
      out.push(d)
      if (d === 'pause') running = false
    }
    expect(out[out.length - 1]).toBe('pause')
    expect(out.slice(0, -1).every((d) => d === 'keep')).toBe(true)
    // 멈춘 동안은 아무것도 안 한다
    expect(decide(still, running)).toBe('keep')
    // 자동 회전이 돌기 시작하면 바로 다시 그린다
    expect(decide({ ...still, autoRotate: true }, running)).toBe('run')
  })

  it('never pauses during growth, auto-rotate or a camera move', () => {
    const decide = makeRedraw()
    for (const moving of [{ playing: true }, { autoRotate: true }, { cameraMoved: true }])
      for (let i = 0; i < 10; i += 1) expect(decide({ ...still, ...moving }, true)).toBe('keep')
  })
})
