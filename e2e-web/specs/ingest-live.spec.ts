import { expect, test } from '@playwright/test'
import { expectClean, goTo, openApp } from './helpers'

type FakeHooks = {
  __fake: { emit: (event: string, payload: unknown) => Promise<void>; releaseIngest: () => void }
}

test('위키 초안 — 지금 단계를 누르면 자료별 형편과 AI가 쓰는 글이 실시간으로 보인다', async ({
  page
}) => {
  const watched = await openApp(page, 'ready', { holdIngest: true })
  await goTo(page, 'ingest')
  await page.getByTestId('ingest-start').click()

  // 평소엔 접혀 있다 — 사람 말 단계만 보인다
  const toggle = page.getByTestId('ingest-process-toggle')
  await expect(toggle).toHaveAttribute('aria-expanded', 'false')
  await expect(page.getByTestId('ingest-process')).toHaveCount(0)
  await toggle.click()
  await expect(toggle).toHaveAttribute('aria-expanded', 'true')

  const source = page.getByTestId('ingest-source').first()
  await expect(source).toHaveAttribute('data-state', 'writing')
  await expect(source).toContainText('AI가 쓰는 중')

  // 글 조각이 오는 대로 늘어난다
  const live = page.getByTestId('ingest-live')
  await expect(live).toContainText('# New page')
  await page.evaluate(() =>
    (window as unknown as FakeHooks).__fake.emit('ingest:event', {
      type: 'text-delta',
      text: '두 번째 조각'
    })
  )
  await expect(live).toContainText('# New page')
  await expect(live).toContainText('두 번째 조각')

  await page.evaluate(() => (window as unknown as FakeHooks).__fake.releaseIngest())
  await expect(page.getByTestId('ingest-outcome')).toContainText('위키 초안을 마쳤어요')
  // 끝나면 글 상자는 내려가고, 자료는 만든 페이지 제목과 함께 마침으로 남는다
  await expect(page.getByTestId('ingest-live')).toHaveCount(0)
  await expect(source).toHaveAttribute('data-state', 'done')
  await expect(source).toContainText('New page')
  await expectClean(page, watched)
})
