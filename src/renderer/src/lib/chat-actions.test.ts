import { describe, expect, it } from 'vitest'
import { suggestActions } from './chat-actions'

describe('대화에서 이어지는 행동', () => {
  it('정리해 달라는 말은 위키화로 잇는다', () => {
    expect(suggestActions('넣어 둔 자료를 위키로 정리해줘').map((a) => a.id)).toContain('ingest')
  })

  it('승인·점검을 각각 알아본다', () => {
    expect(suggestActions('승인 기다리는 게 뭐야').map((a) => a.id)).toEqual(['review'])
    expect(suggestActions('위키에 이상한 데 없어?').map((a) => a.id)).toEqual(['lint'])
  })

  it('그냥 묻는 말에는 아무 행동도 권하지 않는다', () => {
    expect(suggestActions('RAG 가 뭐야')).toEqual([])
    expect(suggestActions('지난주 회의 내용 찾아줘')).toEqual([])
  })

  it('doki 템플릿의 말 — 클리핑 처리는 위키화, 연결 그래프는 그래프, 뷰어로 보여 달라는 문서는 그 문서 열기', () => {
    expect(suggestActions('클리핑 처리해줘').map((a) => a.id)).toEqual(['ingest'])
    expect(suggestActions('Process my clippings').map((a) => a.id)).toEqual(['ingest'])
    expect(suggestActions('연결 그래프 보여줘').map((a) => a.id)).toEqual(['graph'])
    expect(suggestActions('뷰어로 보여줘 wiki/INDEX.md')).toEqual([
      { id: 'open', label: '문서 열기', rel: 'wiki/INDEX.md' }
    ])
    expect(suggestActions('`./wiki/aws-s3.md` 열어줘')[0]).toMatchObject({ rel: 'wiki/aws-s3.md' })
    // 경로만 적고 보여 달라고 하지 않으면 열기 카드는 없다
    expect(suggestActions('wiki/INDEX.md 에 뭐가 있어?')).toEqual([])
  })

  it('여러 개가 걸려도 두 개까지만 권한다', () => {
    expect(suggestActions('자료 넣고 정리해서 승인까지 점검해줘').length).toBe(2)
  })
})
