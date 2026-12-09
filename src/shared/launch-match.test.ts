import { describe, expect, it } from 'vitest'
import { matchLauncher } from './launch-match'
import type { LaunchItem } from './ipc/launch'

const item = (over: Partial<LaunchItem>): LaunchItem => ({
  id: 'knowledge-viewer',
  title: '볼트 뷰어',
  description: '',
  ask: '볼트 뷰어 열어줘',
  runnable: true,
  apps: [],
  ...over
})

describe('matchLauncher', () => {
  const items = [
    item({}),
    item({ id: 'golden-review', title: '골든리뷰', ask: '골든리뷰 보여줘' }),
    item({ id: 'hybrid-app', title: '하이브리드 앱 셸', ask: '〈앱〉 시작', runnable: false })
  ]

  it('offers the tool for its ask phrase and for its name with an opening verb', () => {
    expect(matchLauncher('볼트 뷰어 열어줘', items)?.id).toBe('knowledge-viewer')
    expect(matchLauncher('  볼트뷰어 띄워줘!', items)?.id).toBe('knowledge-viewer')
    expect(matchLauncher('볼트 뷰어 좀 띄워 줄래?', items)?.id).toBe('knowledge-viewer')
    expect(matchLauncher('골든리뷰 보여줘', items)?.id).toBe('golden-review')
    expect(matchLauncher('Open 골든리뷰', items)?.id).toBe('golden-review')
    expect(matchLauncher('볼트 뷰어 켜 주세요', items)?.id).toBe('knowledge-viewer')
    expect(matchLauncher('골든리뷰 실행해줘', items)?.id).toBe('golden-review')
    expect(matchLauncher('볼트 뷰어 열기', items)?.id).toBe('knowledge-viewer')
  })

  it('leaves ordinary questions and tools Doki cannot start to the AI', () => {
    expect(matchLauncher('', items)).toBeNull()
    expect(matchLauncher('볼트 뷰어', items)).toBeNull()
    expect(
      matchLauncher('볼트 뷰어에서 본 문서를 열어서 요약하고 표로 정리해 줘', items)
    ).toBeNull()
    expect(matchLauncher('하이브리드 앱 셸 열어줘', items)).toBeNull()
    expect(matchLauncher('회의록 열어줘', items)).toBeNull()
    // 이름과 동사가 같이 있어도 짧은 질문은 AI 로 간다
    for (const question of [
      '볼트 뷰어 어떻게 열어?',
      '볼트 뷰어 왜 안 켜져?',
      '볼트 뷰어 실행 로그 알려줘',
      '볼트 뷰어 어디서 열어',
      'how do I run 볼트 뷰어',
      '볼트 뷰어 열면 뭐가 보여?'
    ])
      expect(matchLauncher(question, items), question).toBeNull()
  })
})
