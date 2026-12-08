import { expect, test } from '@playwright/test'
import { expectClean, openApp } from './helpers'

// 셸 개정(Onlook 레퍼런스) — 사이드바는 글자 붙은 아이콘 레일 + 패널, 창 맨 위 한 줄에 탭 띠가 창 끌기 영역으로 선다
test('사이드바 레일의 항목마다 글자가 보이고, 탭 띠는 창 맨 위 전폭 끌기 줄이다', async ({
  page
}) => {
  const watched = await openApp(page, 'ready')
  const rail = page.getByTestId('sidebar-rail')
  await expect(rail).toBeVisible()
  for (const id of ['nav-files', 'nav-tags', 'nav-knowledge', 'nav-settings', 'help-menu']) {
    const item = rail.getByTestId(id)
    await expect(item).toBeVisible()
    // 아이콘만 있는 레일이 아니다 — 처음 여는 사람이 이름을 읽는다
    await expect(item).toHaveText(/\S/)
  }

  const bar = page.getByTestId('window-bar')
  await expect(bar).toHaveAttribute('data-tauri-drag-region', /.*/)
  const box = (await bar.boundingBox())!
  const viewport = page.viewportSize()!
  expect(box.y).toBe(0)
  expect(box.x).toBe(0)
  expect(box.width).toBe(viewport.width)
  // 탭 띠가 그 줄 안에 있다
  await expect(bar.getByRole('tablist')).toBeVisible()
  await expectClean(page, watched)
})

test('AI 연결 상태는 사이드바가 아니라 채팅 입력 아래에 있다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await expect(page.getByTestId('sidebar-claude')).toHaveCount(0)
  await expect(page.getByTestId('chat-pane').getByTestId('chat-engine-line')).toBeVisible()
  await expectClean(page, watched)
})

// 연결 줄은 채팅 입력 아래에 있어서 칸을 접으면 안 보인다 — 그때 끊긴 연결은 창 머리줄 채팅 토글이 알린다
test('AI 연결이 끊긴 채 채팅 칸을 접으면 채팅 토글에 점이 찍히고 읽힌다', async ({ page }) => {
  const watched = await openApp(page, 'ready', { query: 'engine=missing' })
  const toggle = page.getByTestId('toggle-chat')
  await expect(page.getByTestId('toggle-chat-alert')).toHaveCount(0)
  if ((await toggle.getAttribute('aria-pressed')) === 'true') await toggle.click()
  await expect(toggle).toHaveAttribute('aria-pressed', 'false')
  await expect(page.getByTestId('toggle-chat-alert')).toBeAttached()
  const described = await toggle.getAttribute('aria-describedby')
  expect(described).not.toBeNull()
  await expect(page.locator('#' + described)).toHaveText(/Claude/)
  await toggle.click()
  await expect(page.getByTestId('toggle-chat-alert')).toHaveCount(0)
  await expectClean(page, watched)
})
