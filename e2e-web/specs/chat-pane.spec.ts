import { expect, test } from '@playwright/test'
import { expectClean, openApp } from './helpers'

// 채팅 칸 틀(Onlook 레퍼런스) — 머리는 답 끝 소리 종 · 새 대화, 입력칸 아래 고르기 · 첨부 · 둥근 보내기,
// 맨 아래 줄은 엔진·모델 · 모드 · 대화 사용량 고리. 창 머리줄 오른쪽 끝에 보관함 상태 알약
test('채팅 칸 머리·입력칸·맨 아래 줄과 창 머리줄 상태 알약이 Onlook 자리에 있다', async ({
  page
}) => {
  const watched = await openApp(page, 'ready')
  const pane = page.getByTestId('chat-pane')
  await expect(pane.getByTestId('chat-bell')).toBeVisible()
  await expect(pane.getByTestId('chat-new')).toBeVisible()
  await expect(pane.getByTestId('chat-pick')).toBeVisible()
  await expect(pane.getByTestId('chat-attach')).toBeVisible()
  await expect(pane.getByTestId('chat-ask')).toBeVisible()
  await expect(pane.getByTestId('chat-model')).toHaveText(/\S/)
  await expect(pane.getByTestId('chat-context-ring')).toBeVisible()
  await expect(page.getByTestId('window-bar').getByTestId('vault-state-pill')).toHaveText(/\S/)

  await pane.getByTestId('chat-bell').click()
  await expect(page.getByRole('dialog').getByTestId('agent-sound')).toBeVisible()
  await page.keyboard.press('Escape')
  await pane.getByTestId('chat-model').click()
  await expect(page.getByRole('menu')).toBeVisible()
  await page.keyboard.press('Escape')
  await expectClean(page, watched)
})
