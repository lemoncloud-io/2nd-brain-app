import { expect, test, type Page } from '@playwright/test'
import { expectClean, openApp } from './helpers'

// 레일·패널이 좁은 자리에서도 닿는다(2026-12-08 UI 리뷰) — 글자가 잘리지 않고, 가장 좁은 사이드바에서
// 패널 단추가 넘치지 않고, 낮은 창에서 레일 아래 칸까지 닿는다
const RAIL_IDS = ['nav-files', 'nav-tags', 'nav-knowledge', 'nav-settings', 'help-menu']

const clippedLabels = async (page: Page): Promise<string[]> =>
  page.getByTestId('sidebar-rail').evaluate((rail, ids) => {
    const out: string[] = []
    for (const id of ids) {
      const label = rail.querySelector(`[data-testid="${id}"] > span:nth-of-type(2)`)
      if (!(label instanceof HTMLElement)) out.push(id + ': no label')
      else if (
        label.scrollHeight > label.clientHeight + 1 ||
        label.scrollWidth > label.clientWidth + 1
      )
        out.push(id + ': ' + label.textContent)
    }
    return out
  }, RAIL_IDS)

test('레일 글자는 한국어·영어 모두 잘리지 않는다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  expect(await clippedLabels(page)).toEqual([])
  await page.evaluate(() =>
    (
      window as unknown as { api: { setLanguage: (l: string) => Promise<unknown> } }
    ).api.setLanguage('en')
  )
  await expect(page.getByTestId('nav-knowledge')).toContainText('Knowledge')
  expect(await clippedLabels(page)).toEqual([])
  await expectClean(page, watched)
})

// 영어 단추 이름이 더 길다("Connect a team repository") — 두 언어 모두 잰다
const overflowing = async (page: Page): Promise<string[]> =>
  page.getByTestId('sidebar').evaluate((el) => {
    const right = el.getBoundingClientRect().right
    return [...el.querySelectorAll('button')]
      .filter((b) => b.getBoundingClientRect().width > 0)
      .filter(
        (b) => b.getBoundingClientRect().right > right + 0.5 || b.scrollWidth > b.clientWidth + 1
      )
      .map((b) => b.getAttribute('aria-label') ?? b.textContent ?? '')
  })

test('가장 좁은 사이드바에서도 패널 단추가 패널 밖으로 넘치지 않는다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await page.getByTestId('sidebar').getByRole('separator').focus()
  await page.keyboard.press('Home')
  expect(await overflowing(page)).toEqual([])
  await page.evaluate(() =>
    (
      window as unknown as { api: { setLanguage: (l: string) => Promise<unknown> } }
    ).api.setLanguage('en')
  )
  await expect(page.getByTestId('nav-knowledge')).toContainText('Knowledge')
  expect(await overflowing(page)).toEqual([])
  await expectClean(page, watched)
})

// 화면 확대(1280 창 200%)처럼 패널이 못 들어가는 창 — 패널만 접히고 레일은 남아 설정·지식 관리로 갈 수 있다
test('패널이 못 들어가는 좁은 창에서도 레일은 남는다', async ({ page }) => {
  await page.setViewportSize({ width: 640, height: 400 })
  const watched = await openApp(page, 'ready')
  await expect(page.getByTestId('sidebar-panel')).toBeHidden()
  for (const id of RAIL_IDS) await expect(page.getByTestId(id)).toBeAttached()
  await expect(page.getByTestId('nav-files')).toBeInViewport({ ratio: 1 })
  await page.getByTestId('nav-settings').scrollIntoViewIfNeeded()
  await page.getByTestId('nav-settings').click()
  await expect(page.getByTestId('nav-settings')).toHaveAttribute('aria-current', 'page')
  // 레일이 자리를 차지해도 가로 스크롤이 생기지 않는다
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(
    true
  )
  await expectClean(page, watched)
})

// 접은 패널은 파일 칸을 누르면 다시 펴진다(창에 자리가 있을 때)
test('접은 패널은 파일 칸으로 다시 편다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await page.getByTestId('toggle-sidebar').click()
  await expect(page.getByTestId('sidebar-panel')).toBeHidden()
  await expect(page.getByTestId('sidebar-rail')).toBeVisible()
  await page.getByTestId('nav-files').click()
  await expect(page.getByTestId('sidebar-panel')).toBeVisible()
  await expectClean(page, watched)
})

test('낮은 창에서도 레일 맨 아래 칸까지 닿는다', async ({ page }) => {
  await page.setViewportSize({ width: 1040, height: 360 })
  const watched = await openApp(page, 'ready')
  const settings = page.getByTestId('nav-settings')
  await settings.scrollIntoViewIfNeeded()
  await expect(settings).toBeInViewport({ ratio: 1 })
  await expectClean(page, watched)
})
