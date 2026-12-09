import { expect, test } from '@playwright/test'
import { answerPurpose, EMAIL, expectClean, openApp } from './helpers'

test('첫 실행 — AI 프로그램 설치 → 로그인 안내 → 보관함 만들기까지 시작하기가 끝난다', async ({
  page
}) => {
  const watched = await openApp(page, 'fresh')
  await answerPurpose(page, null)

  // 프로그램이 없으면 설치 단추가 지금 할 일이다 — 첫 실행 덮개는 한 화면에 단계 하나다
  // 설정 화면도 같은 연결 칸을 숨겨 둔 채 들고 있다 — 덮개의 지금 단계 안에서만 찾는다
  const screen = page.getByTestId('onboarding-step')
  await expect(screen).toHaveAttribute('data-step', 'engine')
  await expect(screen.getByTestId('engine-connect')).toHaveAttribute('data-state', 'missing')
  await screen.getByTestId('engine-install').click()

  // 설치가 끝나면 로그인 안내로 넘어간다 — 로그인은 브라우저에서 끝나고 화면이 스스로 다시 묻는다
  await screen.getByTestId('engine-login').click()
  // 끝난 단계는 단계 막대에 남고 누가 연결됐는지 말한다
  const step = page.getByTestId('start-step-engine')
  await expect(step).toHaveAttribute('data-state', 'done', { timeout: 10000 })
  await expect(step).toContainText(EMAIL)

  await page.getByTestId('github-later').click()
  await expect(page.getByTestId('start-step-vault')).toHaveAttribute('data-state', 'current')
  await page.getByTestId('vault-starter-create').click()
  await expect(page.getByTestId('start-complete')).toBeVisible()
  await expectClean(page, watched)
})
