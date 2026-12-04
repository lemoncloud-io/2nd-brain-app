import { expect, test } from '@playwright/test'
import { expectClean, goTo, openApp } from './helpers'

test('준비가 끝난 앱은 사이드바·문서 자리·채팅 칸으로 열리고 지식 관리 구역을 오간다', async ({
  page
}) => {
  const watched = await openApp(page, 'ready')
  await expect(page.getByTestId('nav-knowledge')).toBeVisible()
  await expect(page.getByTestId('chat-pane')).toBeVisible()
  // 준비가 끝났으니 사이드바에 시작하기가 없다
  await expect(page.getByTestId('nav-start')).toHaveCount(0)

  for (const section of ['sources', 'search', 'graph', 'lint', 'review']) {
    await goTo(page, section)
    await expect(page.getByTestId('knowledge-tab-' + section)).toHaveAttribute(
      'aria-selected',
      'true'
    )
  }
  await expectClean(page, watched)
})

test('첫 화면은 안 쓰는 화면의 묶음을 받지 않고, 그 화면을 열 때 받는다', async ({ page }) => {
  const asked: string[] = []
  page.on('request', (request) => asked.push(new URL(request.url()).pathname))
  const watched = await openApp(page, 'ready')
  await expect(page.getByTestId('nav-knowledge')).toBeVisible()
  await page.waitForLoadState('networkidle')
  const heavy =
    /graph-canvas-3d|knowledge-view|settings-view|pdf-preview|chat-markdown\.tsx|i18n\/en\//
  expect(asked.filter((path) => heavy.test(path))).toEqual([])

  await goTo(page, 'graph')
  await expect.poll(() => asked.some((path) => path.includes('graph-canvas-3d'))).toBe(true)
  await expectClean(page, watched)
})
