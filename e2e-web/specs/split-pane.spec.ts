// 오른쪽에 열기(좌우 분할) — 두 칸이 각자 스크롤된다. 한쪽을 굴려도 다른 쪽은 제자리다
import { expect, test } from '@playwright/test'
import { expectClean, openApp } from './helpers'

test('분할한 두 칸은 따로 스크롤된다', async ({ page }) => {
  // 문서가 짧아 넘치지 않으면 스크롤을 볼 수 없다 — 창을 낮게 연다
  await page.setViewportSize({ width: 1280, height: 420 })
  const watched = await openApp(page, 'ready')
  await page.getByTestId('doc-menu').click()
  await page.getByRole('menu').getByTestId('doc-menu-split').click()
  const split = page.getByTestId('split-pane')
  await expect(split).toBeVisible()

  // 가짜 보관함 문서는 짧다 — 두 칸 내용을 길게 늘여 넘치게 한다(배치만 보는 시험이라 글 대신 높이)
  await page.addStyleTag({
    content:
      '#doc-panel .overflow-y-auto > *, [data-testid="split-pane"] .overflow-y-auto > * { min-height: 2000px }'
  })
  const doc = page.locator('#doc-panel .overflow-y-auto').first()
  const side = split.locator('.overflow-y-auto').first()
  // 두 칸 다 제 상자 안에서 넘친다 — 바깥 상자가 대신 구르지 않는다
  await expect.poll(() => side.evaluate((el) => el.scrollHeight > el.clientHeight)).toBe(true)

  await side.hover()
  await page.mouse.wheel(0, 300)
  await expect.poll(() => side.evaluate((el) => el.scrollTop)).toBeGreaterThan(0)
  expect(await doc.evaluate((el) => el.scrollTop)).toBe(0)

  await doc.hover()
  await page.mouse.wheel(0, 200)
  await expect.poll(() => doc.evaluate((el) => el.scrollTop)).toBeGreaterThan(0)
  const sideTop = await side.evaluate((el) => el.scrollTop)
  await page.mouse.wheel(0, 100)
  expect(await side.evaluate((el) => el.scrollTop)).toBe(sideTop)
  await expectClean(page, watched)
})
