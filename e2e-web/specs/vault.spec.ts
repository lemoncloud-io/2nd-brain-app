import { expect, test } from '@playwright/test'
import { expectClean, openApp, openDoc } from './helpers'

test('보관함 — 파일 트리에서 위키 페이지를 열면 읽기 화면에 본문이 보인다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await openDoc(page, 'wiki/keep-page.md')
  await expect(page.getByTestId('wiki-reader')).toContainText('웹 e2e 가 여는 위키 페이지')
  await expectClean(page, watched)
})
