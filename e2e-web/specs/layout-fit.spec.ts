// 좁은 폭·화면 제목·바로가기 — 2026-12-07 UX·UI 리뷰에서 잘리거나 빠졌던 자리를 실제 화면 폭에서 잰다.
// 앱 창 최소 폭은 1040 이지만 200%·300% 확대에서는 CSS 폭이 640·320 이 된다(.impeccable/ui-backlog.md 2026-12-07).
import { expect, test, type Page } from '@playwright/test'
import { goTo, openApp, openDoc } from './helpers'

/** 상자 오른쪽 끝이 화면 안이다 — 옆으로 밀어야 보이는 것이 없다 */
const rightEdge = async (page: Page, testId: string): Promise<number> =>
  page.getByTestId(testId).evaluate((el) => el.getBoundingClientRect().right)

test.describe('좁은 폭에서 잘리는 것이 없다', () => {
  // UX 리뷰 #14·UI 리뷰 #6 — 1280 에서도 주제 무리가 옆으로 밀려 있었다
  for (const width of [1280, 640, 320]) {
    test(`그래프 도구줄 — ${width}px 에서 주제 무리·다시 그리기가 보인다`, async ({ page }) => {
      await openApp(page, 'ready')
      await goTo(page, 'graph')
      await expect(page.getByTestId('graph-refresh')).toBeAttached()
      await page.setViewportSize({ width, height: 860 })
      const bar = page.getByTestId('graph-toolbar')
      await expect(async () => {
        const { right, scroll, client } = await bar.evaluate((el) => ({
          right: el.getBoundingClientRect().right,
          scroll: el.scrollWidth,
          client: el.clientWidth
        }))
        expect(scroll).toBeLessThanOrEqual(client)
        expect(await rightEdge(page, 'graph-community')).toBeLessThanOrEqual(right)
        expect(await rightEdge(page, 'graph-refresh')).toBeLessThanOrEqual(right)
        // 줄을 바꾼 만큼 캔버스가 줄 뿐 화면 밖으로 밀리거나 0 이 되지 않는다
        const canvas = await page
          .getByTestId('graph-view')
          .evaluate((el) => el.getBoundingClientRect().toJSON() as DOMRect)
        expect(canvas.height).toBeGreaterThan(200)
        expect(canvas.bottom).toBeLessThanOrEqual(860)
      }).toPass()
    })
  }

  // UI 리뷰 #7 — 320 에서 확인 요청·미니앱 탭이 화면 밖이었다
  test('지식 관리 탭줄 — 320px 에서 모든 탭이 화면 안이다', async ({ page }) => {
    await openApp(page, 'ready')
    await goTo(page, 'sources')
    await page.setViewportSize({ width: 320, height: 860 })
    // 팀 저장소가 없는 보관함은 확인 요청 탭을 숨긴다 — 보이는 탭을 모두 잰다
    const tabs = page.getByTestId('knowledge-view').getByRole('tab')
    await expect(async () => {
      const rights = await tabs.evaluateAll((els) =>
        els.map((el) => el.getBoundingClientRect().right)
      )
      expect(rights.length).toBeGreaterThanOrEqual(6)
      for (const right of rights) expect(right).toBeLessThanOrEqual(320)
    }).toPass()
  })

  // UI 리뷰 #9 — 320 에서 설정 부제가 말줄임으로 잘렸다
  // 설정 대화상자 머리는 한 줄이다 — 좁거나 낮은 창에서 설명 문장은 눈에서 빠지고 본문이 자리를 얻는다
  for (const size of [
    { width: 320, height: 860 },
    { width: 840, height: 640 },
    { width: 640, height: 400 }
  ]) {
    test(`설정 머리 — ${size.width}x${size.height} 에서 한 줄이다`, async ({ page }) => {
      await page.setViewportSize(size)
      await openApp(page, 'ready')
      await goTo(page, 'settings')
      const dialog = page.getByTestId('settings-dialog')
      const header = dialog.locator('header')
      const { height } = (await header.boundingBox())!
      expect(height).toBeLessThanOrEqual(56)
      // 본문이 대화상자 높이의 절반 가까이는 남는다
      const body = (await dialog.locator('#settings-ai-connect').boundingBox())!
      expect(body.y).toBeLessThan((await dialog.boundingBox())!.y + size.height * 0.6)
    })
  }
})

test.describe('설정 바로가기', () => {
  // UX 리뷰 #17 — 10개 절이 한 장에 이어지고 목차가 없었다
  test('바로가기에서 화면을 누르면 그 절로 간다', async ({ page }) => {
    await openApp(page, 'ready')
    await goTo(page, 'settings')
    const toc = page.getByTestId('settings-nav')
    await expect(toc.getByRole('link')).not.toHaveCount(0)
    await toc.getByRole('link', { name: '화면', exact: true }).click()
    await expect(page.locator('#settings-appearance-title')).toBeInViewport()
  })
})

test.describe('화면 제목', () => {
  // UI 리뷰 #2 — 문서 편집·확인 요청·미니앱에 화면 제목(h1)이 없었다
  test('문서를 고치는 동안에도 화면 제목이 하나 있다', async ({ page }) => {
    await openApp(page, 'ready')
    await openDoc(page, 'wiki/keep-page.md')
    await page.getByTestId('wiki-edit').click()
    await expect(page.locator('h1').filter({ visible: true })).toHaveCount(1)
  })

  // 확인 요청 탭은 팀 저장소가 있을 때만 보인다(가짜 백엔드에는 없다) — 그 h1 은 pr-review-section.dom.test.tsx 가 본다
  for (const tab of ['apps']) {
    test(`지식 관리 ${tab} 탭에도 화면 제목이 하나 있다`, async ({ page }) => {
      await openApp(page, 'ready')
      await goTo(page, 'sources')
      await page.getByTestId('knowledge-tab-' + tab).click()
      await expect(
        page.locator('#knowledge-panel-' + tab + ' h1').filter({ visible: true })
      ).toHaveCount(1)
    })
  }
})
