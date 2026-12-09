import { expect, test, type Page } from '@playwright/test'
import { expectClean, openApp } from './helpers'

// 문서 머리 "…" 메뉴와 읽기 / 미리보기 전환의 세부 — 메뉴가 열리고 양옆 칸이 숨는 가장 짧은 길은 shell-menus.spec.ts 가 본다.

const SIDEBAR_KEY = 'second-brain.sidebar.shown'
const storedSidebar = (page: Page): Promise<string | null> =>
  page.evaluate((key) => localStorage.getItem(key), SIDEBAR_KEY)

test('전환은 문서 화면에서만 서고, 문서만 보기 중에도 남아 기본으로 나올 수 있다', async ({
  page
}) => {
  const watched = await openApp(page, 'ready')
  await expect(page.getByTestId('doc-mode-read')).toHaveAttribute('aria-pressed', 'true')
  await page.getByTestId('doc-mode-preview').click()
  await expect(page.getByTestId('doc-mode-preview')).toHaveAttribute('aria-pressed', 'true')
  await expect(page.getByTestId('doc-mode-read')).toBeVisible()
  await expect(page.getByTestId('sidebar-rail')).toBeHidden()
  await page.getByTestId('doc-mode-read').click()
  await expect(page.getByTestId('sidebar-rail')).toBeVisible()
  await expect(page.getByTestId('chat-pane')).toBeVisible()
  // 다른 화면에서는 문서 자리와 같이 숨는다
  await page.getByTestId('home-open').click()
  await expect(page.getByTestId('doc-mode-read')).toBeHidden()
  await expectClean(page, watched)
})

test('나올 때 들어가기 전 칸 상태로 돌아온다 — 접혀 있던 칸은 접힌 채, 미리보기가 저장값을 바꾸지 않는다', async ({
  page
}) => {
  const watched = await openApp(page, 'ready')
  // 채팅 칸도 사이드바 패널도 접어 두고 들어간다
  await page.getByTestId('toggle-chat').click()
  await page.getByTestId('toggle-sidebar').click()
  await expect(page.getByTestId('chat-pane')).toBeHidden()
  await expect(page.getByTestId('toggle-sidebar')).toHaveAttribute('aria-pressed', 'false')
  const before = await storedSidebar(page)
  expect(before).toBe('no')

  await page.getByTestId('doc-mode-preview').click()
  await expect(page.getByTestId('sidebar-rail')).toBeHidden()
  expect(await storedSidebar(page)).toBe(before)

  await page.getByTestId('doc-mode-read').click()
  await expect(page.getByTestId('sidebar-rail')).toBeVisible()
  await expect(page.getByTestId('chat-pane')).toBeHidden()
  await expect(page.getByTestId('toggle-sidebar')).toHaveAttribute('aria-pressed', 'false')
  expect(await storedSidebar(page)).toBe(before)
  await expectClean(page, watched)
})

test('미리보기 중에 칸 토글을 누르면 미리보기를 끝내고 그 칸을 연다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await page.getByTestId('toggle-chat').click()
  await expect(page.getByTestId('chat-pane')).toBeHidden()
  await page.getByTestId('doc-mode-preview').click()
  await page.getByTestId('toggle-chat').click()
  await expect(page.getByTestId('chat-pane')).toBeVisible()
  await expect(page.getByTestId('sidebar-rail')).toBeVisible()
  await expect(page.getByTestId('doc-mode-read')).toHaveAttribute('aria-pressed', 'true')

  await page.getByTestId('doc-mode-preview').click()
  await page.getByTestId('toggle-sidebar').click()
  await expect(page.getByTestId('sidebar-rail')).toBeVisible()
  await expect(page.getByTestId('doc-mode-read')).toHaveAttribute('aria-pressed', 'true')
  await expectClean(page, watched)
})

test('홈으로 가면 미리보기가 끝나고 양옆 칸이 돌아온다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await page.getByTestId('doc-mode-preview').click()
  await expect(page.getByTestId('sidebar-rail')).toBeHidden()
  await page.getByTestId('home-open').click()
  await expect(page.getByTestId('sidebar-rail')).toBeVisible()
  await expect(page.getByTestId('chat-pane')).toBeVisible()
  await expectClean(page, watched)
})

test('"…" 메뉴의 이름 바꾸기·새 노트·휴지통은 트리가 하던 길로 간다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  const menu = page.getByRole('menu')

  await page.getByTestId('doc-menu').click()
  await page.getByTestId('doc-menu-rename').click()
  // 메뉴가 닫히며 초점을 단추로 돌려 이름 칸을 낚아채지 않는다 — 바로 이어 칠 수 있어야 한다
  await expect(page.getByTestId('tree-rename-input')).toBeFocused()
  await page.keyboard.press('Escape')
  await expect(page.getByTestId('tree-rename-input')).toHaveCount(0)

  await page.getByTestId('doc-menu').click()
  await page.getByTestId('doc-menu-new-note').click()
  await expect(page.getByTestId('tree-create-input')).toBeFocused()
  await page.keyboard.press('Escape')

  // 휴지통은 언제나 확인을 거친다 — 바로 지우지 않는다
  await page.getByTestId('doc-menu').click()
  await page.getByTestId('doc-menu-trash').click()
  const dialog = page.getByTestId('tree-trash-dialog')
  await expect(dialog).toBeVisible()
  await dialog.getByRole('button').first().click()
  await expect(dialog).toHaveCount(0)
  await expect(menu).toHaveCount(0)
  await expectClean(page, watched)
})

test('미리보기 중에 "…" 메뉴로 이름을 바꾸러 가면 미리보기를 나와 사이드바에 이름 칸이 선다', async ({
  page
}) => {
  const watched = await openApp(page, 'ready')
  await page.getByTestId('toggle-sidebar').click()
  await page.getByTestId('doc-mode-preview').click()
  await page.getByTestId('doc-menu').click()
  await page.getByTestId('doc-menu-rename').click()
  await expect(page.getByTestId('doc-mode-read')).toHaveAttribute('aria-pressed', 'true')
  await expect(page.getByTestId('toggle-sidebar')).toHaveAttribute('aria-pressed', 'true')
  await expect(page.getByTestId('tree-rename-input')).toBeFocused()
  await expectClean(page, watched)
})

// 채팅 칸이 도킹된 채 사이드바가 못 들어가는 창(900) — 이름 칸이 display:none 사이드바 안에서 돌면 안 된다
test('좁은 창에서 "…" 이름 바꾸기는 채팅 칸을 접어 자리를 만들고 이름 칸이 보인다', async ({
  page
}) => {
  await page.setViewportSize({ width: 900, height: 700 })
  const watched = await openApp(page, 'ready')
  await expect(page.getByTestId('sidebar-panel')).toBeHidden()
  await expect(page.getByTestId('chat-pane')).toBeVisible()
  await page.getByTestId('doc-menu').click()
  await page.getByTestId('doc-menu-rename').click()
  await expect(page.getByTestId('chat-pane')).toBeHidden()
  await expect(page.getByTestId('sidebar-panel')).toBeVisible()
  await expect(page.getByTestId('tree-rename-input')).toBeFocused()
  await expectClean(page, watched)
})

test('채팅을 접어도 사이드바가 못 들어가는 창에서는 이름 바꾸기·새 노트가 막혀 있다', async ({
  page
}) => {
  await page.setViewportSize({ width: 640, height: 500 })
  const watched = await openApp(page, 'ready')
  await page.getByTestId('doc-menu').click()
  await expect(page.getByTestId('doc-menu-rename')).toHaveAttribute('aria-disabled', 'true')
  await expect(page.getByTestId('doc-menu-new-note')).toHaveAttribute('aria-disabled', 'true')
  await expect(page.getByTestId('doc-menu-trash')).not.toHaveAttribute('aria-disabled', 'true')
  expect(await storedSidebar(page)).not.toBe('no')
  await expectClean(page, watched)
})

test('문서만 보기에서 Esc 로 나온다 — 메뉴가 열려 있으면 메뉴만 닫힌다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await page.getByTestId('doc-mode-preview').click()
  await expect(page.getByTestId('sidebar-rail')).toBeHidden()
  await page.getByTestId('doc-menu').click()
  await expect(page.getByRole('menu')).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(page.getByRole('menu')).toHaveCount(0)
  await expect(page.getByTestId('sidebar-rail')).toBeHidden()
  await page.locator('body').click({ position: { x: 5, y: 300 } })
  await page.keyboard.press('Escape')
  await expect(page.getByTestId('sidebar-rail')).toBeVisible()
  await expect(page.getByTestId('chat-pane')).toBeVisible()
  await expectClean(page, watched)
})
