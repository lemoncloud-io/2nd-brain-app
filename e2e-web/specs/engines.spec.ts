import { expect, test } from '@playwright/test'
import { answerPurpose, expectClean, goTo, openApp } from './helpers'

type Calls = { __fake: { calls: { cmd: string; args: unknown }[] } }

// pi·opencode 엔진 — 설정에서 고르면 모델 목록(이 컴퓨터의 ollama 모델 표시)이 뜨고, 엔진을 바꾸면 모델은 기본으로 돌아간다.
// 로그인이 없으면 브라우저 로그인 대신 터미널에서 붙여 넣을 한 줄과 로컬 모델 안내를 보인다
test('설정에서 pi·OpenCode를 고르면 그 엔진의 모델 목록에서 고를 수 있고, 바꾸면 기본 모델로 돌아간다', async ({
  page
}) => {
  const watched = await openApp(page, 'ready')
  await goTo(page, 'settings')
  const section = page.locator('#ai-settings')
  await section.getByTestId('engine-kind:pi').click()
  const select = section.getByTestId('engine-model')
  await expect(select.locator('option')).toHaveText([
    /기본 모델/,
    'zai/glm-5.3',
    'ollama/qwen3:4b · 이 컴퓨터'
  ])
  await select.selectOption('ollama/qwen3:4b')
  await expect(section.getByTestId('engine-save-status')).toHaveText('저장됨')
  const saved = await page.evaluate(() =>
    (window as unknown as Calls).__fake.calls.filter((c) => c.cmd === 'engineSetSettings')
  )
  expect(saved.at(-1)?.args).toMatchObject({ settings: { engine: 'pi', model: 'ollama/qwen3:4b' } })

  // 다시 읽기는 CLI 에게 새로 묻는다(터미널에서 로그인한 뒤) — 캐시를 건너뛴다
  await section.getByTestId('engine-models-reload').click()
  await expect(select.locator('option')).toHaveCount(3)
  const listed = await page.evaluate(() =>
    (window as unknown as Calls).__fake.calls.filter((c) => c.cmd === 'engineListModels')
  )
  expect(listed.map((c) => c.args)).toEqual([{ fresh: false }, { fresh: true }])

  // 모델 이름은 엔진을 건너가지 못한다 — OpenCode 로 바꾸면 기본 모델, 목록은 OpenCode 것
  await section.getByTestId('engine-kind:opencode').click()
  await expect(select).toHaveValue('')
  await expect(select.locator('option')).toHaveText([
    /기본 모델/,
    'opencode/big-pickle',
    'ollama/qwen3:4b · 이 컴퓨터'
  ])
  expect(
    await page.evaluate(() =>
      (window as unknown as Calls).__fake.calls
        .filter((c) => c.cmd === 'engineSetSettings')
        .map((c) => c.args)
    )
  ).toContainEqual({
    settings: { engine: 'opencode', model: null, draftModel: null, effort: null }
  })
  await expectClean(page, watched)
})

test('pi에 쓸 모델이 없으면 터미널에서 로그인할 한 줄과 로컬 모델 안내를 보인다', async ({
  page
}) => {
  const watched = await openApp(page, 'ready', { query: 'engineKind=pi&engineAuth=out' })
  await goTo(page, 'settings')
  const connect = page.locator('#settings-ai-connect').getByTestId('engine-connect')
  await expect(connect).toHaveAttribute('data-state', 'logged-out')
  await expect(connect.getByTestId('engine-login-command')).toContainText('pi')
  await expect(connect).toContainText('/login')
  await expect(connect.getByTestId('engine-local-hint')).toContainText('ollama')
  // 브라우저 로그인 단추는 없다 — pi 는 앱이 로그인 창을 띄우지 않는다
  await expect(connect.getByTestId('engine-login')).toHaveCount(0)
  // 채팅 칸도 브라우저가 아니라 터미널·ollama 를 안내한다
  await expect(page.getByTestId('chat-pane')).toContainText('ollama')
  await expectClean(page, watched)
})
test('시작하기에서 pi를 고르면 설치 단추 대신 붙여 넣을 한 줄을 보인다', async ({ page }) => {
  const watched = await openApp(page, 'fresh')
  await answerPurpose(page, null)
  // 첫 실행 덮개는 지금 단계 몸통 하나만 그린다(start.spec 과 같이)
  const step = page.getByTestId('onboarding-step')
  await expect(step).toHaveAttribute('data-step', 'engine')
  await expect(step.getByTestId('engine-connect')).toHaveAttribute('data-state', 'missing')
  // 네 엔진 중 지금 것(Claude)을 뺀 셋을 고를 수 있다
  await expect(step.getByTestId('engine-switch:codex')).toBeVisible()
  await expect(step.getByTestId('engine-switch:opencode')).toBeVisible()
  await step.getByTestId('engine-switch:pi').click()
  await expect(step.getByTestId('engine-install-command')).toContainText('npm install -g')
  // 앱이 설치하지 않는 엔진 — 늘 실패할 설치 단추를 두지 않는다
  await expect(step.getByTestId('engine-install')).toHaveCount(0)
  await expectClean(page, watched)
})
