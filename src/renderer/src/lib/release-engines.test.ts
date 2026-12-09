import { describe, expect, it } from 'vitest'
import { pickableEngines } from './release-engines'

describe('고를 수 있는 AI 프로그램', () => {
  it('개발 빌드에서는 넷 다 고른다', () => {
    expect(pickableEngines('claude', true)).toEqual(['claude', 'codex', 'pi', 'opencode'])
  })

  it('설치본에서는 Claude·Codex 만 보인다', () => {
    expect(pickableEngines('claude', false)).toEqual(['claude', 'codex'])
  })

  it('설치본에서도 지금 쓰는 pi·OpenCode 단추는 남긴다', () => {
    expect(pickableEngines('pi', false)).toEqual(['claude', 'codex', 'pi'])
    expect(pickableEngines('opencode', false)).toEqual(['claude', 'codex', 'opencode'])
  })
})
