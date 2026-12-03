import { expect, test } from '@playwright/test'
import { expectClean, goTo, openApp, revealInTree } from './helpers'

test('위키화 → 승인 — 초안 둘 중 하나를 거절하고 확정하면 하나만 위키에 들어간다', async ({
  page
}) => {
  const watched = await openApp(page, 'ready')
  await goTo(page, 'ingest')
  await page.getByTestId('ingest-start').click()
  await expect(page.getByTestId('ingest-outcome')).toContainText('위키 초안을 마쳤어요')

  await goTo(page, 'review')
  await expect(page.getByTestId('review-approve-wiki/new-page.md')).toBeVisible()
  await page.getByTestId('review-reject-wiki/drop-page.md').click()
  await expect(page.getByTestId('review-approve-wiki/drop-page.md')).toHaveAttribute(
    'aria-pressed',
    'false'
  )

  await page.getByTestId('review-finalize').click()
  await expect(page.getByTestId('review-confirm')).toContainText('1개는 이번에 넣지 않아요')
  await page.getByTestId('review-confirm-merge').click()
  await expect(page.getByTestId('review-result')).toContainText('1개 페이지가 위키에 들어갔어요')
  await expect(page.getByTestId('review-result')).toContainText(
    '이번에 넣지 않은 페이지: drop-page'
  )

  // 들어간 페이지는 파일 트리에 보이고, 거절한 페이지는 없다
  await expect(await revealInTree(page, 'wiki/new-page.md')).toBeVisible()
  await expect(page.getByTestId('tree-file:wiki/drop-page.md')).toHaveCount(0)
  await expectClean(page, watched)
})
