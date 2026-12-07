import { expect, test } from '@playwright/test'
import { expectClean, goTo, openApp } from './helpers'

// 검색 결과를 옆 칸에서 읽고 닫으면 결과 목록의 그 행으로 돌아온다 — 키보드로 다음 결과를 이어 고른다
test('검색 — 결과를 옆 칸에서 열었다 닫으면 초점이 그 결과로 돌아온다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await goTo(page, 'search')
  await page.getByTestId('search-input').fill('keep')
  const hit = page.getByTestId('search-hit:wiki/keep-page.md')
  await hit.click()
  await expect(page.getByTestId('wiki-peek')).toBeVisible()
  await page.getByTestId('wiki-peek-close').click()
  await expect(page.getByTestId('wiki-peek')).toHaveCount(0)
  await expect(hit).toBeFocused()
  await expectClean(page, watched)
})
