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
