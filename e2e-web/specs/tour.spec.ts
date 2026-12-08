import { expect, test } from '@playwright/test'
import { expectClean, goTo, openApp } from './helpers'

// 소개 투어(Onlook 레퍼런스) — 그림 + 제목 + 설명 두 줄, 점 진행, 건너뛰기·뒤로·다음, 마지막은 시작
test('사용 안내에서 소개 투어를 열어 끝까지 넘기고 닫는다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await goTo(page, 'guide')
  await page.getByTestId('guide-tour-open').click()
  const tour = page.getByRole('dialog')
  await expect(tour.getByTestId('tour-image')).toBeVisible()
  const steps = await tour.getByTestId('tour-dot').count()
  expect(steps).toBeGreaterThanOrEqual(4)
  for (let i = 1; i < steps; i++) await tour.getByTestId('tour-next').click()
  await tour.getByTestId('tour-done').click()
  await expect(page.getByRole('dialog')).toHaveCount(0)
  await expectClean(page, watched)
})
// 사이드바 둘러보기 알약도 투어를 연다 — Esc·바깥 누르기로 닫히고, Tab 은 대화상자 안을 돈다
test('사이드바 알약으로 연 투어는 Esc·바깥 누르기로 닫히고 초점이 안에 갇힌다', async ({
  page
}) => {
  const watched = await openApp(page, 'ready')
  await page.getByTestId('sidebar-tour-pill').click()
  const tour = page.getByRole('dialog')
  await expect(tour.getByTestId('tour-skip')).toBeVisible()
  for (let i = 0; i < 4; i++) {
    await page.keyboard.press('Tab')
    expect(await tour.evaluate((el) => el.contains(document.activeElement))).toBe(true)
  }
  // 다음을 눌러 단추가 바뀌어도 초점은 대화상자 안이다
  await tour.getByTestId('tour-next').click()
  await expect(tour.getByTestId('tour-back')).toBeVisible()
  expect(await tour.evaluate((el) => el.contains(document.activeElement))).toBe(true)
  await page.keyboard.press('Escape')
  await expect(page.getByRole('dialog')).toHaveCount(0)

  await page.getByTestId('sidebar-tour-pill').click()
  await expect(page.getByRole('dialog')).toBeVisible()
  await page.mouse.click(8, 400)
  await expect(page.getByRole('dialog')).toHaveCount(0)
  await expectClean(page, watched)
})
