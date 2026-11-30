import { expect, test } from '@playwright/test'
import { expectClean, goTo, openApp } from './helpers'

test('채팅 — 질문 한 턴에 흘러온 답과 참고한 페이지가 보인다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await goTo(page, 'chat')
  await page.getByTestId('chat-input').fill('keep 페이지가 뭐야')
  await page.getByTestId('chat-ask').click()
  await expect(page.getByTestId('chat-message-user')).toContainText('keep 페이지가 뭐야')
  await expect(page.getByTestId('chat-message-assistant')).toContainText(
    '웹 e2e 가 여는 위키 페이지'
  )
  await expect(page.getByTestId('chat-refs')).toContainText('keep-page')
  await expectClean(page, watched)
})
