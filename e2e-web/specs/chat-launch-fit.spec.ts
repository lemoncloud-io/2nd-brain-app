import { expect, test } from '@playwright/test'
import { expectClean, openApp } from './helpers'

// 보관함 도구 실행 카드(launch-status, fixed 오른쪽 아래 bottom-32 = 바닥에서 128px)가 입력칸 보내기 줄과
// 맨 아래 줄(모델·묻는 방식·고리)을 가리지 않는다 — 보내기 단추 윗선이 바닥에서 128px 안이면 카드는 그 위에 선다
test('채팅 맨 아래 줄과 보내기 줄은 도구 실행 카드 자리(바닥에서 128px) 아래에 있다', async ({
  page
}) => {
  const watched = await openApp(page, 'ready', { query: 'launch' })
  await page.getByTestId('chat-input').fill('질문')
  const height = page.viewportSize()?.height ?? 0
  for (const id of ['chat-ask', 'chat-model', 'chat-context-ring', 'chat-engine-line']) {
    const box = await page.getByTestId(id).first().boundingBox()
    expect(box, id).not.toBeNull()
    expect(height - (box?.y ?? 0), id).toBeLessThanOrEqual(128)
  }
  await expectClean(page, watched)
})
