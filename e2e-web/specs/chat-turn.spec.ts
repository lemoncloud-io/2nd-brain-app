import { expect, test } from '@playwright/test'
import { expectClean, goTo, openApp, openDoc } from './helpers'

// 채팅 칸 내부(Onlook 레퍼런스) — 도구 실행은 접힌 한 줄, 턴마다 걸린 시간, 문서에서 고른 부분은 입력칸 위 칩
test('답 한 턴에 실행 단계 접힘 줄과 걸린 시간이 보인다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await goTo(page, 'chat')
  await page.getByTestId('chat-input').fill('keep 페이지가 뭐야')
  await page.getByTestId('chat-ask').click()
  await expect(page.getByTestId('chat-message-assistant')).toContainText(
    '웹 e2e 가 여는 위키 페이지'
  )
  // 도구 하나를 쓴 턴 — 접힌 한 줄로 단계 수를 말한다
  await expect(page.getByTestId('chat-steps')).toContainText('1단계 실행')
  await expect(page.getByTestId('chat-steps')).not.toHaveAttribute('open', '')
  await expect(page.getByTestId('chat-turn-elapsed')).toHaveText(/\d/)
  await expectClean(page, watched)
})

test('문서에서 고른 글을 채팅에 실으면 입력칸 위에 칩으로 선다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await openDoc(page, 'wiki/keep-page.md')
  const body = page.getByTestId('wiki-reader')
  await body.locator('p').first().selectText()
  await page.getByTestId('ask-selection').click()
  await expect(page.getByTestId('chat-chip-selection')).toBeVisible()
  // 보내면 칩은 입력칸에서 걷히고 보낸 말풍선 위에 같은 칩이 남는다
  await page.getByTestId('chat-input').fill('이게 무슨 뜻이야')
  await page.getByTestId('chat-ask').click()
  const sent = page.getByTestId('chat-message-user').last()
  await expect(sent.getByTestId('chat-message-chip-selection')).toBeVisible()
  await expect(sent).toContainText('이게 무슨 뜻이야')
  await expect(page.getByTestId('chat-chip-selection')).toHaveCount(0)
  await expectClean(page, watched)
})

// 다음 행동은 제목·설명이 있는 카드 — 누르면 예전 단추와 같은 곳(자료 넣기 = 지식 관리의 자료 탭)으로 간다
test('다음 행동 카드는 제목과 설명이 있고 누르면 지금과 같은 곳으로 간다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await goTo(page, 'chat')
  await page.getByTestId('chat-input').fill('자료 넣고 싶어')
  await page.getByTestId('chat-ask').click()
  const card = page.getByTestId('chat-action-clip')
  await expect(card).toContainText('자료 넣기')
  await expect(card).toContainText('보관함에 넣어요')
  await card.click()
  await expect(page.getByTestId('knowledge-tab-sources')).toHaveAttribute('aria-selected', 'true')
  await expectClean(page, watched)
})

// 걸린 시간은 지난 답에도 늘 보이고, 다음 행동 카드는 마지막 답에만 있다
test('두 턴째에는 앞 답의 걸린 시간은 남고 카드는 마지막 답에만 있다', async ({ page }) => {
  const watched = await openApp(page, 'ready')
  await goTo(page, 'chat')
  for (const question of ['자료 넣고 싶어', '자료 넣고 싶어 또']) {
    await page.getByTestId('chat-input').fill(question)
    await page.getByTestId('chat-ask').click()
    await expect(page.getByTestId('chat-message-assistant')).toHaveCount(
      question.endsWith('또') ? 2 : 1
    )
  }
  const answers = page.getByTestId('chat-message-assistant')
  await expect(answers.first().getByTestId('chat-turn-elapsed')).toBeVisible()
  await expect(answers.first().getByTestId('chat-actions')).toHaveCount(0)
  await expect(answers.last().getByTestId('chat-action-clip')).toBeVisible()
  await expectClean(page, watched)
})
