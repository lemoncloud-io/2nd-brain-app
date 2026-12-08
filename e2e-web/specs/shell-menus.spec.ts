import { expect, test } from '@playwright/test'
import { expectClean, openApp } from './helpers'

// 로고·도움말 메뉴와 설정 대화상자(Onlook 레퍼런스) — 레일 맨 위 로고, 맨 아래 도움말
test('레일 로고 메뉴와 도움말 메뉴가 열린다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await page.getByTestId('logo-menu').click()
  const logo = page.getByRole('menu')
  await expect(logo.getByTestId('logo-menu-settings')).toBeVisible()
  await expect(logo.getByTestId('logo-menu-update')).toBeVisible()
  await expect(logo.getByTestId('logo-menu-new-tab')).toBeVisible()
  await page.keyboard.press('Escape')
  await page.getByTestId('help-menu').click()
  const help = page.getByRole('menu')
  await expect(help.getByTestId('help-menu-guide')).toBeVisible()
  await expect(help.getByTestId('help-menu-tour')).toBeVisible()
  await expect(help.getByTestId('help-menu-shortcuts')).toBeVisible()
  await expect(help.getByTestId('help-menu-start')).toBeVisible()
  // 설정은 바로 위 레일 칸이 맡는다 — 같은 입구를 도움말 메뉴에 또 두지 않는다
  await expect(help.getByTestId('help-menu-settings')).toHaveCount(0)
  await expectClean(page, watched)
})

test('설정은 셸 위 대화상자로 열리고 닫으면 보던 화면이 남는다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await page.getByTestId('logo-menu').click()
  await page.getByTestId('logo-menu-settings').click()
  const dialog = page.getByRole('dialog')
  await expect(dialog.getByTestId('settings-nav')).toBeVisible()
  await expect(page.getByTestId('chat-pane')).toBeAttached()
  await page.keyboard.press('Escape')
  await expect(page.getByRole('dialog')).toHaveCount(0)
  await expect(page.getByTestId('chat-pane')).toBeVisible()
  await expectClean(page, watched)
})
test('홈 화면에 최근 보관함 카드가 서고 계정 메뉴가 열린다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await page.getByTestId('home-open').click()
  const home = page.getByTestId('home-view')
  await expect(home.getByTestId('home-vault-card').first()).toBeVisible()
  await home.getByTestId('account-menu').click()
  await expect(page.getByRole('menu').getByTestId('account-menu-signout')).toBeVisible()
  await expectClean(page, watched)
})

test('문서 머리 메뉴가 열리고 미리보기는 양옆 칸을 숨긴다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await page.getByTestId('doc-menu').click()
  await expect(page.getByRole('menu').getByTestId('doc-menu-rename')).toBeVisible()
  await page.keyboard.press('Escape')
  await page.getByTestId('doc-mode-preview').click()
  await expect(page.getByTestId('sidebar-rail')).toBeHidden()
  await expect(page.getByTestId('chat-pane')).toBeHidden()
  await expectClean(page, watched)
})
