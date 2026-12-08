// 로고 메뉴의 업데이트 — 받아 둔 새 버전이 있으면 로고에 점이 서고 메뉴에 "다시 시작" 항목이 선다.
// 웹 탭이 열린 채로도 메뉴가 role=menu 로 붙어 use-web-overlay 가 웹 view 를 걷어 올린다.
import { expect, test } from '@playwright/test'
import { expectClean, openApp } from './helpers'

interface UpdateFake {
  calls: { cmd: string; args: unknown }[]
  webOpened: string[]
}

test('받아 둔 새 버전이 있으면 로고에 점이 서고 메뉴가 다시 시작을 권한다', async ({ page }) => {
  const watched = await openApp(page, 'ready', { query: 'update=ready' })
  await expect(page.getByTestId('logo-menu-dot')).toBeAttached()
  await expect(page.getByTestId('logo-menu')).toContainText('9.9.9')
  // 예전 사이드바 패널의 다시 시작 줄은 없다
  await expect(page.getByTestId('sidebar-update-restart')).toHaveCount(0)
  await page.getByTestId('logo-menu').click()
  const item = page.getByRole('menu').getByTestId('logo-menu-update')
  await expect(item).toContainText('9.9.9')
  await item.click()
  await expect
    .poll(() =>
      page.evaluate(() =>
        (window as unknown as { __fake: UpdateFake }).__fake.calls.some(
          (c) => c.cmd === 'updateInstall'
        )
      )
    )
    .toBe(true)
  await expectClean(page, watched)
})

test('업데이트를 받지 않는 빌드는 점이 없고 항목이 잠겨 있다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await expect(page.getByTestId('logo-menu-dot')).toHaveCount(0)
  await page.getByTestId('logo-menu').click()
  await expect(page.getByRole('menu').getByTestId('logo-menu-update')).toHaveAttribute(
    'data-disabled',
    ''
  )
  await expectClean(page, watched)
})

test('웹 탭이 열린 채 로고 메뉴를 열어도 role=menu 가 붙는다', async ({ page }) => {
  const watched = await openApp(page, 'ready', { query: 'launch' })
  await page.getByTestId('chat-input').fill('볼트 뷰어 열어줘')
  await page.getByTestId('launch-offer-open').click()
  await page.getByTestId('launch-run').click()
  await expect
    .poll(() =>
      page.evaluate(() => (window as unknown as { __fake: UpdateFake }).__fake.webOpened.length)
    )
    .toBeGreaterThan(0)
  await page.getByTestId('logo-menu').click()
  await expect(page.getByRole('menu')).toBeVisible()
  await expect(page.getByRole('menu').getByTestId('logo-menu-settings')).toBeVisible()
  await expectClean(page, watched)
})

test('웹 탭이 열린 채 설정 대화상자를 열어도 role=dialog 가 붙는다', async ({ page }) => {
  const watched = await openApp(page, 'ready', { query: 'launch' })
  await page.getByTestId('chat-input').fill('볼트 뷰어 열어줘')
  await page.getByTestId('launch-offer-open').click()
  await page.getByTestId('launch-run').click()
  await expect
    .poll(() =>
      page.evaluate(() => (window as unknown as { __fake: UpdateFake }).__fake.webOpened.length)
    )
    .toBeGreaterThan(0)
  await page.getByTestId('logo-menu').click()
  await page.getByTestId('logo-menu-settings').click()
  await expect(page.getByRole('dialog').getByTestId('settings-nav')).toBeVisible()
  await expectClean(page, watched)
})

test('웹 탭이 열린 채 홈의 계정 메뉴를 열어도 role=menu 가 붙는다', async ({ page }) => {
  const watched = await openApp(page, 'ready', { query: 'launch' })
  await page.getByTestId('chat-input').fill('볼트 뷰어 열어줘')
  await page.getByTestId('launch-offer-open').click()
  await page.getByTestId('launch-run').click()
  await expect
    .poll(() =>
      page.evaluate(() => (window as unknown as { __fake: UpdateFake }).__fake.webOpened.length)
    )
    .toBeGreaterThan(0)
  await page.getByTestId('home-open').click()
  await page.getByTestId('account-menu').click()
  await expect(page.getByRole('menu').getByTestId('account-menu-signout')).toBeVisible()
  await expectClean(page, watched)
})
