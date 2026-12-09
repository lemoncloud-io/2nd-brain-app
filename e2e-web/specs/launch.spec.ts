// 보관함 선언 도구 열기 — 입력칸 "열기" 단추(엔진 없음 포함)와 채팅 AI 요청(가짜 백엔드가 launch:event 를 민다)이
// 같은 확인 대화상자를 지나 도구 창으로 열리는지. 선언 없는 보관함은 단추가 뜨지 않는다
import { expect, test, type Page } from '@playwright/test'
import { expectClean, openApp } from './helpers'

interface LaunchFake {
  toolWindows: string[]
  launchAnswers: { requestId: number; allow: boolean }[]
  agentLaunch: (id: string) => Promise<void>
}
/** 렌더러가 보낸 확인 답 */
const answers = (page: Page): Promise<{ requestId: number; allow: boolean }[]> =>
  page.evaluate(() => (window as unknown as { __fake: LaunchFake }).__fake.launchAnswers)

/** 도구 창으로 연 주소 — 가짜 백엔드가 적는다 */
const opened = (page: Page): Promise<string[]> =>
  page.evaluate(() => (window as unknown as { __fake: LaunchFake }).__fake.toolWindows)

const VIEWER_URL = 'http://127.0.0.1:8778/'

test('the composer offers a declared tool and opens it after the run confirmation', async ({
  page
}) => {
  const watched = await openApp(page, 'ready', { query: 'launch' })
  const input = page.getByTestId('chat-input')
  await input.fill('볼트 뷰어 열어줘')
  const offer = page.getByTestId('launch-offer')
  await expect(offer).toBeVisible()
  await page.getByTestId('launch-offer-open').click()
  await expect(page.getByTestId('launch-confirm')).toBeVisible()
  await expect(page.getByTestId('launch-confirm-command')).toContainText('node start.js')
  await page.getByTestId('launch-run').click()
  await expect(page.getByTestId('launch-confirm')).toBeHidden()
  await expect.poll(() => opened(page)).toContain(VIEWER_URL)
  // 실행 단추 하나에 답 하나 — 대화상자가 닫히며 오는 onOpenChange 가 거절을 덧붙이지 않는다
  expect(await answers(page)).toEqual([{ requestId: 1, allow: true }])
  await expect(input).toHaveValue('')
  await expectClean(page, watched)
})

test('without an AI program the composer still opens declared tools', async ({ page }) => {
  const watched = await openApp(page, 'ready', { query: 'launch&engine=missing' })
  await page.getByTestId('chat-input').fill('볼트 뷰어 띄워줘')
  await page.getByTestId('launch-offer-open').click()
  await page.getByTestId('launch-run').click()
  await expect.poll(() => opened(page)).toContain(VIEWER_URL)
  await expectClean(page, watched)
})

test('the tools rail opens a declared tool and an app inside it', async ({ page }) => {
  const watched = await openApp(page, 'ready', { query: 'launch' })
  await page.getByTestId('nav-tools').click()
  await expect(page.getByTestId('tool-knowledge-viewer')).toBeVisible()
  // Doki 가 켤 수 없는 도구는 여는 말을 채팅에 넣는다
  await page.getByTestId('tool-chat-hybrid-app').click()
  await expect(page.getByTestId('chat-input')).toHaveValue('〈앱〉 시작')
  await page.getByTestId('tool-app-knowledge-viewer-issue-desk').click()
  await expect(page.getByTestId('launch-confirm')).toBeVisible()
  await page.getByTestId('launch-run').click()
  await expect.poll(() => opened(page)).toContain(VIEWER_URL + 'apps/issue-desk')
  await expectClean(page, watched)
})

test('a library without declared tools has no tools rail button', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await expect(page.getByTestId('nav-knowledge')).toBeVisible()
  await expect(page.getByTestId('nav-tools')).toHaveCount(0)
  await expectClean(page, watched)
})

test('a request from the chat AI goes through the same confirmation', async ({ page }) => {
  const watched = await openApp(page, 'ready', { query: 'launch' })
  await page.evaluate(() =>
    (window as unknown as { __fake: LaunchFake }).__fake.agentLaunch('knowledge-viewer')
  )
  await expect(page.getByTestId('launch-confirm')).toContainText('AI')
  await page.getByTestId('launch-run').click()
  await expect.poll(() => opened(page)).toContain(VIEWER_URL)
  await expectClean(page, watched)
})

test('a declined run opens nothing', async ({ page }) => {
  const watched = await openApp(page, 'ready', { query: 'launch' })
  await page.getByTestId('chat-input').fill('볼트 뷰어 열어줘')
  await page.getByTestId('launch-offer-open').click()
  await page.getByTestId('launch-cancel').click()
  await expect(page.getByTestId('launch-confirm')).toBeHidden()
  // 가짜 백엔드의 실행은 50ms 뒤 ready — 그 창을 지나서도 아무것도 열리지 않고, 답은 거절 하나뿐이다
  await page.waitForTimeout(300)
  expect(await answers(page)).toEqual([{ requestId: 1, allow: false }])
  expect(await opened(page)).toEqual([])
  await expectClean(page, watched)
})

test('a vault that declares nothing keeps the composer as it was', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await page.getByTestId('chat-input').fill('볼트 뷰어 열어줘')
  await expect(page.getByTestId('chat-input')).toHaveValue('볼트 뷰어 열어줘')
  await expect(page.getByTestId('launch-offer')).toHaveCount(0)
  await expectClean(page, watched)
})
