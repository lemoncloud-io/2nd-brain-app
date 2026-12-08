import { expect, test } from '@playwright/test'
import { expectClean, goTo, openApp } from './helpers'

// 첫 실행은 덮개(시작하기)가 먼저다 — 사용 안내를 먼저 열면 덮개가 그 뒤에 숨는다(2026-12-08 Onlook 온보딩)
test('처음 실행은 사용 안내가 아니라 첫 실행 덮개로 열린다', async ({ page }) => {
  const watched = await openApp(page, 'fresh', { firstRun: true })
  await expect(page.getByTestId('onboarding')).toBeVisible()
  await expect(page.getByTestId('start-step-purpose')).toBeAttached()
  await expect(page.getByTestId('guide-flow')).toHaveCount(0)
  await expectClean(page, watched)
})

test('이미 쓰던 사람은 사용 안내로 열리지 않고, 레일 도움말 메뉴에서 열어 걸음 단추로 그 화면에 간다', async ({
  page
}) => {
  const watched = await openApp(page, 'ready', { firstRun: true })
  await expect(page.getByTestId('help-menu')).toBeVisible()
  await expect(page.getByTestId('guide-flow')).toHaveCount(0)

  await goTo(page, 'guide')
  await expect(page.getByTestId('guide-flow')).toBeVisible()
  await expect(page.getByTestId('guide-setup')).toHaveCount(0)
  await page.getByTestId('guide-go-review').click()
  await expect(page.getByTestId('knowledge-tab-review')).toHaveAttribute('aria-selected', 'true')

  await goTo(page, 'guide')
  await page.getByTestId('guide-go-ingest').click()
  await expect(page.getByTestId('chat-tab-ingest')).toHaveAttribute('aria-selected', 'true')
  await expectClean(page, watched)
})
