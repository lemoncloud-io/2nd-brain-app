import { expect, test, type Page } from '@playwright/test'
import { expectClean, goTo, openApp } from './helpers'

const ask = async (page: Page, question: string, answers: number): Promise<void> => {
  await page.getByTestId('chat-input').fill(question)
  await page.getByTestId('chat-ask').click()
  await expect(page.getByTestId('chat-message-assistant')).toHaveCount(answers)
}

// 위를 읽다가 새 대화로 갔다 오면 읽던 자리로 돌아온다 — 맨 아래로 튀면 어디까지 읽었는지 잃는다
test('채팅 — 이전 대화로 돌아오면 읽던 자리에 있다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await goTo(page, 'chat')
  for (let i = 1; i <= 8; i += 1) await ask(page, `keep 페이지가 뭐야 ${i}`, i)
  const scroller = page.getByTestId('chat-thread').getByRole('region').first()
  await expect
    .poll(() => scroller.evaluate((el) => el.scrollHeight - el.clientHeight))
    .toBeGreaterThan(200)
  await scroller.evaluate((el) => {
    el.scrollTop = 40
  })
  await expect.poll(() => scroller.evaluate((el) => el.scrollTop)).toBe(40)

  await page.getByTestId('chat-new').click()
  await expect(page.getByTestId('chat-message-assistant')).toHaveCount(0)
  await page.getByTestId('chat-history').click()
  await page.locator('[data-testid^="chat-conv-item:"]').first().click()
  await expect(page.getByTestId('chat-message-assistant')).toHaveCount(8)
  await expect.poll(() => scroller.evaluate((el) => Math.round(el.scrollTop))).toBe(40)
  await expectClean(page, watched)
})

// 작은 단추도 손가락·마우스가 닿는 높이(24px 이상)
test('채팅 — 대화 줄이기 단추는 24px 이상이다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await goTo(page, 'chat')
  await ask(page, 'keep 페이지가 뭐야', 1)
  // 대화 줄이기는 맨 아래 사용량 고리를 올리면 뜨는 카드 안에 있다
  await page.getByTestId('chat-context-ring').hover()
  await expect(page.getByTestId('chat-context-card')).toBeVisible()
  const box = await page.getByTestId('chat-compact').boundingBox()
  expect(box?.height ?? 0).toBeGreaterThanOrEqual(24)
  await expectClean(page, watched)
})
