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

test('채팅 — 파일을 고치려 하면 승인 카드가 뜨고, 허용하면 카드가 닫히고 답이 이어진다', async ({
  page
}) => {
  const watched = await openApp(page, 'ready')
  await goTo(page, 'chat')
  await page.getByTestId('chat-input').fill('keep 페이지 고쳐 줘')
  await page.getByTestId('chat-ask').click()
  await expect(page.getByTestId('chat-permission-card')).toBeVisible()
  await page.getByTestId('chat-permission-allow').click()
  await expect(page.getByTestId('chat-permission-card')).toHaveCount(0)
  await expect(page.getByTestId('chat-message-assistant')).toContainText('keep-page 를 고쳤어요')
  const answered = await page.evaluate(() =>
    (window as unknown as { __fake: { calls: { cmd: string; args: unknown }[] } }).__fake.calls
      .filter((c) => c.cmd === 'chatAnswerPermission')
      .map((c) => (c.args as { answer: string }).answer)
  )
  expect(answered).toEqual(['allow'])
  await expectClean(page, watched)
})
