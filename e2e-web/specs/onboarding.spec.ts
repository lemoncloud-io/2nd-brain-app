import { expect, test } from '@playwright/test'
import { expectClean, openApp } from './helpers'

// 첫 실행 온보딩(Onlook 레퍼런스) — 창 전체를 덮는 좌우 반반: 왼쪽은 질문 하나, 오른쪽은 앱 모습 그림
test('첫 실행은 질문 하나만 보이는 좌우 반반 화면으로 시작한다', async ({ page }) => {
  await openApp(page, 'fresh')
  const shell = page.getByTestId('onboarding')
  await expect(shell).toBeVisible()
  // 셸(사이드바·문서·채팅)을 가리는 창 전체 덮개다
  const box = (await shell.boundingBox())!
  const viewport = page.viewportSize()!
  expect(box).toEqual({ x: 0, y: 0, width: viewport.width, height: viewport.height })
  await expect(shell.getByTestId('onboarding-mockup')).toBeVisible()
  // 한 화면에 질문 하나 — 단계 목록이 아니다
  await expect(shell.locator('h1')).toHaveCount(1)
})
// 한 화면에 단계 하나 — 끝낸 단계로 돌아가 답을 고칠 길(뒤로)과 지금 단계로 돌아오는 길(계속)이 있다
test('뒤로로 끝낸 질문에 돌아가 답을 보고, 계속으로 지금 단계로 돌아온다', async ({ page }) => {
  const watched = await openApp(page, 'fresh')
  const screen = page.getByTestId('onboarding-step')
  await expect(screen).toHaveAttribute('data-step', 'purpose')
  await expect(page.getByTestId('onboarding-back')).toHaveCount(0)
  // 칩을 고르면 답 칸이 채워진다
  await page.getByTestId('purpose-chip-0').click()
  await expect(page.getByTestId('purpose-chip-0')).toHaveAttribute('aria-pressed', 'true')
  const answer = await page.getByTestId('purpose-answer').inputValue()
  expect(answer).not.toBe('')
  await page.getByTestId('purpose-save').click()
  await expect(screen).toHaveAttribute('data-step', 'engine')

  await page.getByTestId('onboarding-back').click()
  await expect(screen).toHaveAttribute('data-step', 'purpose')
  await expect(page.getByTestId('purpose-answer')).toHaveValue(answer)
  await page.getByTestId('onboarding-next').click()
  await expect(screen).toHaveAttribute('data-step', 'engine')
  await expect(page.getByTestId('onboarding-next')).toHaveCount(0)
  await expectClean(page, watched)
})

// 덮개는 첫 실행에서 준비가 안 끝났을 때만 — 끝낸 사람이 설정에서 시작하기를 다시 열면 셸 안의 화면이다
test('준비를 끝낸 사람이 설정에서 시작하기를 다시 열면 덮개 없이 셸 안에서 본다', async ({
  page
}) => {
  const watched = await openApp(page, 'ready')
  await expect(page.getByTestId('onboarding')).toHaveCount(0)
  await page.getByTestId('nav-settings').click()
  await page.getByTestId('reopen-start').click()
  await expect(page.getByTestId('start-setup-done')).toBeVisible()
  await expect(page.getByTestId('onboarding')).toHaveCount(0)
  await expect(page.getByTestId('sidebar-rail')).toBeVisible()
  await page.getByTestId('back-to-settings').click()
  await expect(page.getByTestId('reopen-start')).toBeVisible()
  await expectClean(page, watched)
})

// 덮개 뒤 셸은 키보드·포인터에서 빠진다 — 가려진 레일 설정으로 첫 실행이 중간에 끊기면 안 된다
test('덮개가 열린 동안 Tab 과 클릭은 덮개 안에만 닿는다', async ({ page }) => {
  const watched = await openApp(page, 'fresh')
  const shell = page.getByTestId('onboarding')
  await expect(shell).toBeVisible()
  for (let i = 0; i < 25; i += 1) {
    await page.keyboard.press('Tab')
    expect(
      await page.evaluate(() =>
        Boolean(document.activeElement?.closest('[data-testid="onboarding"]'))
      )
    ).toBe(true)
  }
  // 레일이 있던 자리를 눌러도 덮개 위다
  const hit = await page.evaluate(() =>
    Boolean(document.elementFromPoint(30, 200)?.closest('[data-testid="onboarding"]'))
  )
  expect(hit).toBe(true)
  await page.keyboard.press('Escape')
  await expect(shell).toBeVisible()
  await expectClean(page, watched)
})
