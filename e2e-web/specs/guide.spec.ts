import { expect, test } from '@playwright/test'
import { expectClean, goTo, openApp } from './helpers'

test('처음 실행은 사용 안내로 한 번만 열리고, 준비 시작하기가 시작하기로 데려간다', async ({
  page
}) => {
  const watched = await openApp(page, 'fresh', { firstRun: true })
  await expect(page.getByTestId('guide-flow')).toBeVisible()
  // 준비가 안 끝났으니 맨 위에서 시작하기로 보낸다
  await page.getByTestId('guide-start').click()
  await expect(page.getByTestId('start-step-purpose')).toBeVisible()

  // 다시 열면 시작하기로 연다 — 사용 안내 자동 열기는 한 번뿐이다
  await page.reload()
  await expect(page.getByTestId('start-step-purpose')).toBeVisible({ timeout: 30000 })
  await expect(page.getByTestId('guide-flow')).toHaveCount(0)
  await expectClean(page, watched)
})

test('이미 쓰던 사람은 사용 안내로 열리지 않고, 사이드바에서 열어 걸음 단추로 그 화면에 간다', async ({
  page
}) => {
  const watched = await openApp(page, 'ready', { firstRun: true })
  await expect(page.getByTestId('nav-guide')).toBeVisible()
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
