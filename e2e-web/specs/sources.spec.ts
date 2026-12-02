import { expect, test } from '@playwright/test'
import { expectClean, goTo, openApp } from './helpers'

test('자료 넣기 — 주소로 넣으면 담았다고 말하고 주소 칸을 비운다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await goTo(page, 'sources')
  await page.getByTestId('clip-url').fill('https://example.com/rust-notes')
  await page.getByTestId('clip-url-button').click()
  await expect(page.getByTestId('clip-result')).toContainText('자료에 담았어요')
  await expect(page.getByTestId('clip-result')).toContainText('rust-notes')
  // 다음 주소를 바로 넣을 수 있게 비운다 — 남겨 두면 같은 주소를 두 번 넣기 쉽다
  await expect(page.getByTestId('clip-url')).toHaveValue('')
  await expectClean(page, watched)
})
