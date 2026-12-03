import { expect, test } from '@playwright/test'
import { answerPurpose, EMAIL, expectClean, openApp } from './helpers'

test('첫 실행 — AI 프로그램 설치 → 로그인 안내 → 보관함 만들기까지 시작하기가 끝난다', async ({
  page
}) => {
  const watched = await openApp(page, 'fresh')
  await answerPurpose(page, null)

  // 프로그램이 없으면 설치 단추가 지금 할 일이다
  // 설정 화면도 같은 연결 칸을 숨겨 둔 채 들고 있다 — 시작하기의 엔진 단계 안에서만 찾는다
  const step = page.getByTestId('start-step-engine')
  await expect(step.getByTestId('engine-connect')).toHaveAttribute('data-state', 'missing')
  await step.getByTestId('engine-install').click()

  // 설치가 끝나면 로그인 안내로 넘어간다 — 로그인은 브라우저에서 끝나고 화면이 스스로 다시 묻는다
  await step.getByTestId('engine-login').click()
  await expect(step).toHaveAttribute('data-state', 'done', { timeout: 10000 })
  await expect(step).toContainText(EMAIL)

  await page.getByTestId('github-later').click()
  await expect(page.getByTestId('start-step-vault')).toHaveAttribute('data-state', 'current')
  await page.getByTestId('vault-starter-create').click()
  await expect(page.getByTestId('start-complete')).toBeVisible()
  await expectClean(page, watched)
})
