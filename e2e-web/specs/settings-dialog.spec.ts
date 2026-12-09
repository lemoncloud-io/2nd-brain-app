// 설정 대화상자 — 어디서 열어도 같은 대화상자이고, 깊은 링크는 그 절로 내려가며, 닫으면 보던 화면이 남는다
import { expect, test } from '@playwright/test'
import { expectClean, goTo, openApp } from './helpers'

test('레일·로고 메뉴·⌘, 가 모두 같은 설정 대화상자를 연다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await goTo(page, 'settings')
  await expect(page.getByRole('dialog')).toHaveCount(1)
  await page.keyboard.press('Escape')
  await expect(page.getByRole('dialog')).toHaveCount(0)

  await page.getByTestId('logo-menu').click()
  await page.getByTestId('logo-menu-settings').click()
  await expect(page.getByTestId('settings-dialog')).toBeVisible()
  await page.keyboard.press('Escape')

  await expect(page.getByRole('dialog')).toHaveCount(0)

  // 초점이 어느 입력칸에도 없을 때 ⌘, (웹 e2e 는 Chrome 이라 Control 도 같은 키로 잡힌다)
  await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur())
  await page.keyboard.press('ControlOrMeta+Comma')
  await expect(page.getByTestId('settings-dialog')).toBeVisible()
  await expect(page.getByRole('dialog')).toHaveCount(1)
  await expectClean(page, watched)
})

test('채팅 맨 아래 "설정에서 더 보기" 는 대화상자를 열고 채팅 묶음으로 내려간다', async ({
  page
}) => {
  const watched = await openApp(page, 'ready')
  await page.getByTestId('chat-mode').click()
  await page.getByTestId('chat-mode-settings').click()
  const dialog = page.getByTestId('settings-dialog')
  await expect(dialog).toBeVisible()
  await expect(dialog.locator('#settings-chat-title')).toBeInViewport()
  await expect(dialog.locator('#settings-chat-title')).toBeFocused()
  // 같은 대화상자에서 목록으로 다른 절로 옮긴다
  await dialog.getByTestId('settings-nav').getByRole('link', { name: '화면', exact: true }).click()
  await expect(dialog.locator('#settings-appearance-title')).toBeInViewport()
  await expectClean(page, watched)
})

test('본문을 스크롤하면 왼쪽 목록 표시가 보고 있는 절을 따라온다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await goTo(page, 'settings')
  const dialog = page.getByTestId('settings-dialog')
  const nav = dialog.getByTestId('settings-nav')
  const link = (name: string): ReturnType<typeof nav.getByRole> =>
    nav.getByRole('link', { name, exact: true })
  await expect(link('AI 연결')).toHaveAttribute('aria-current', 'location')
  // 목록을 누르지 않고 본문만 굴려 팀 저장소 머리를 위로 올린다
  await dialog.locator('#settings-github').evaluate((el) => el.scrollIntoView({ block: 'start' }))
  await expect(link('팀 저장소')).toHaveAttribute('aria-current', 'location')
  await expect(link('AI 연결')).not.toHaveAttribute('aria-current', 'location')
  // 맨 아래까지 내리면 짧은 마지막 절
  await dialog.getByTestId('settings-body').evaluate((el) => el.scrollTo({ top: el.scrollHeight }))
  await expect(link('고급')).toHaveAttribute('aria-current', 'location')
  // 목록으로 고른 맨 아래 앞 절은 옆 절로 바뀌지 않는다
  await link('앱 업데이트').click()
  await expect(link('앱 업데이트')).toHaveAttribute('aria-current', 'location')
  // 그 뒤 사람이 굴리면 다시 따라간다
  await dialog.getByTestId('settings-body').evaluate((el) => el.scrollTo({ top: 0 }))
  await expect(link('AI 연결')).toHaveAttribute('aria-current', 'location')
  await expectClean(page, watched)
})

test('닫으면 보던 화면이 그대로다 — 지식 관리에서 열고 닫아도 지식 관리다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await goTo(page, 'review')
  await expect(page.getByTestId('knowledge-view')).toBeVisible()
  await goTo(page, 'settings')
  await page.getByTestId('settings-close').click()
  await expect(page.getByTestId('settings-dialog')).toHaveCount(0)
  await expect(page.getByTestId('knowledge-view')).toBeVisible()
  await expectClean(page, watched)
})

test('바깥을 눌러도 안 닫히고, 쓰던 입력은 닫았다 다시 열어도 남는다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await goTo(page, 'settings')
  const dialog = page.getByTestId('settings-dialog')
  const advanced = dialog
    .getByTestId('settings-nav')
    .getByRole('link', { name: '고급', exact: true })
  await advanced.click()
  // 모델 직접 입력 칸(고급)에 저장하지 않은 글을 쓴다
  const toggle = dialog.getByTestId('settings-advanced-toggle')
  if ((await toggle.getAttribute('aria-expanded')) !== 'true') await toggle.click()
  await dialog.getByTestId('engine-model-custom').fill('my-custom-model')
  // 바깥(왼쪽 위 모서리의 가려진 셸)을 눌러도 닫히지 않는다
  await page.mouse.click(4, 4)
  await expect(dialog).toBeVisible()
  await page.keyboard.press('Escape')
  await expect(page.getByTestId('settings-dialog')).toHaveCount(0)
  await goTo(page, 'settings')
  await advanced.click()
  await expect(dialog.getByTestId('engine-model-custom')).toHaveValue('my-custom-model')
  await expectClean(page, watched)
})
