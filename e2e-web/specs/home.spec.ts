// 홈 화면 — 탭 띠 왼쪽 홈 단추로 연다. 최근 보관함 카드에서 보관함을 바꾸고, 계정 메뉴에서 로그아웃(확인을 거친다)
import { expect, test, type Page } from '@playwright/test'
import { expectClean, openApp } from './helpers'

interface HomeFake {
  calls: { cmd: string; args: unknown }[]
}
const called = (page: Page, cmd: string): Promise<unknown[]> =>
  page.evaluate(
    (name) =>
      (window as unknown as { __fake: HomeFake }).__fake.calls
        .filter((c) => c.cmd === name)
        .map((c) => c.args),
    cmd
  )

test('홈은 새 탭으로 열리고, 문서 탭을 누르거나 열려 있는 카드를 누르면 보관함으로 돌아온다', async ({
  page
}) => {
  const watched = await openApp(page, 'ready')
  const docTab = page.getByTestId('window-bar').getByRole('tab').first()
  await page.getByTestId('home-open').click()
  await expect(page.getByTestId('home-view')).toBeVisible()
  await expect(page.getByTestId('window-bar').getByRole('tab')).toHaveCount(2)
  // 문서 탭을 누르면 홈이 물러나고 보관함이 보인다
  await docTab.click()
  await expect(page.getByTestId('home-view')).toBeHidden()
  await expect(page.getByTestId('chat-pane')).toBeVisible()
  // 홈 단추를 다시 누르면 같은 홈 탭으로 간다 — 탭이 늘지 않는다
  await page.getByTestId('home-open').click()
  await expect(page.getByTestId('window-bar').getByRole('tab')).toHaveCount(2)
  // 지금 열려 있는 카드가 보관함으로 돌려보낸다
  const current = page.getByTestId('home-vault-card').first()
  await expect(current.getByTestId('home-vault-open-badge')).toHaveText('열려 있음')
  await current.click()
  await expect(page.getByTestId('home-view')).toBeHidden()
  await expectClean(page, watched)
})

test('다른 최근 보관함 카드를 누르면 보관함 바꾸기를 부르고, 새 보관함 단추는 만들기를 부른다', async ({
  page
}) => {
  const watched = await openApp(page, 'ready', { query: 'recent=more' })
  await page.getByTestId('home-open').click()
  const cards = page.getByTestId('home-vault-card')
  await expect(cards).toHaveCount(2)
  await cards.nth(1).click()
  await expect
    .poll(() => called(page, 'vaultOpenRecent'))
    .toEqual([{ dir: '/Users/e2e/Documents/Team' }])
  // 바꾸면 홈에 머물지 않고 그 보관함으로 돌아간다 — 새 보관함은 홈을 다시 열어 누른다
  await expect(page.getByTestId('home-view')).toBeHidden()
  await page.getByTestId('home-open').click()
  await page.getByTestId('home-new-vault').click()
  await expect.poll(async () => (await called(page, 'vaultCreate')).length).toBe(1)
  await expectClean(page, watched)
})

test('로그아웃은 확인을 거친다 — 취소하면 그대로, 확인하면 로그인 전 행으로 바뀐다', async ({
  page
}) => {
  const watched = await openApp(page, 'ready')
  await page.getByTestId('home-open').click()
  const account = page.getByTestId('account-menu')
  await expect(account).toContainText('e2e-user')
  await account.click()
  await page.getByTestId('account-menu-signout').click()
  const confirm = page.getByRole('alertdialog')
  await expect(confirm).toBeVisible()
  expect(await called(page, 'githubSignOut')).toHaveLength(0)
  await confirm.getByTestId('account-signout-cancel').click()
  await expect(confirm).toHaveCount(0)
  expect(await called(page, 'githubSignOut')).toHaveLength(0)
  await account.click()
  await page.getByTestId('account-menu-signout').click()
  await page.getByTestId('account-signout-confirm-action').click()
  await expect.poll(() => called(page, 'githubSignOut')).toHaveLength(1)
  await expect(account).toContainText('GitHub 로그인')
  await expectClean(page, watched)
})

test('로그인 전이면 계정 메뉴에 GitHub 로그인이 서고 로그아웃은 없다', async ({ page }) => {
  const watched = await openApp(page, 'ready', { query: 'github=out' })
  await page.getByTestId('home-open').click()
  await page.getByTestId('account-menu').click()
  const menu = page.getByRole('menu')
  await expect(menu.getByTestId('account-menu-login')).toBeVisible()
  await expect(menu.getByTestId('account-menu-signout')).toHaveCount(0)
  await menu.getByTestId('account-menu-login').click()
  await expect(page.getByTestId('settings-dialog')).toBeVisible()
  await expectClean(page, watched)
})

for (const size of [
  { width: 840, height: 600 },
  { width: 1040, height: 700 }
]) {
  test(`${size.width}x${size.height} 에서 카드가 채팅 칸 아래로 잘리지 않는다`, async ({
    page
  }) => {
    await page.setViewportSize(size)
    const watched = await openApp(page, 'ready', { query: 'recent=more' })
    await page.getByTestId('home-open').click()
    const cards = page.getByTestId('home-vault-card')
    await expect(cards).toHaveCount(2)
    const chat = await page.getByTestId('chat-pane').boundingBox()
    const home = await page.getByTestId('home-view').boundingBox()
    for (let i = 0; i < 2; i += 1) {
      const box = (await cards.nth(i).boundingBox())!
      expect(box.x).toBeGreaterThanOrEqual(home!.x)
      expect(box.x + box.width).toBeLessThanOrEqual(home!.x + home!.width + 1)
      // 채팅 칸이 옆에 서 있으면 카드 오른쪽 끝이 그 왼쪽 끝 안이다
      if (chat && chat.width > 0) expect(box.x + box.width).toBeLessThanOrEqual(chat.x + 1)
    }
    await expectClean(page, watched)
  })
}

test('탭 안에는 단추가 없다 — 닫기는 탭의 형제다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await page.getByTestId('home-open').click()
  expect(await page.locator('[role="tab"] button').count()).toBe(0)
  await expect(page.getByTestId('doc-tab-close')).toHaveCount(2)
  await expectClean(page, watched)
})
