// 웹 e2e 공용 — 앱을 가짜 백엔드 세계 하나로 열고, 화면 이동은 전부 여기 함수로 한다(셸 구조가 바뀌면 여기만 고친다).
import { expect, type Locator, type Page } from '@playwright/test'

/** e2e-web/app/fake-backend.ts 의 WorldName — 앱 코드는 DOM 타입이라 node 쪽 spec 이 import 하지 않는다 */
export type WorldName = 'fresh' | 'ready'

/** fake-backend.ts 의 FakeControl 중 spec 이 읽는 몫 */
interface FakeView {
  unknown: string[]
  badArgs: string[]
  reported: string[]
}

export const EMAIL = 'e2e@example.com'

/**
 * 아직 옮기지 않은 AppApi 메서드(src/renderer/src/lib/tauri-api/index.ts notPorted) 중 이 spec 들의 화면이 부르는 것 —
 * 진짜 Tauri 판도 같은 거절을 받는다. 목록 밖 이름이 거절되면 실패다: 핵심 흐름이 옮기지 않은 메서드에 걸린 것이다.
 * 메서드를 옮기면 여기서 지운다
 */
const KNOWN_NOT_PORTED = new Set([
  'onWebOpenRequest',
  'onWebShortcut',
  'onWebState',
  'webSetBounds'
])

/** 오류 문장 속 not-ported 메서드 이름들 */
const notPortedNames = (text: string): string[] =>
  [...text.matchAll(/not-ported: (\w+)/g)].map((m) => m[1]!)

/** 알려진 not-ported 거절만 담은 오류인가 — 다른 문장이 섞였거나 모르는 이름이면 아니다 */
const onlyKnownNotPorted = (text: string): boolean => {
  const names = notPortedNames(text)
  return names.length > 0 && names.every((n) => KNOWN_NOT_PORTED.has(n))
}

/** 페이지 오류·콘솔 오류를 모은다 — 알려진 not-ported 거절은 따로 센다 */
export interface Watched {
  errors: string[]
  notPorted: string[]
}

/**
 * firstRun: 소개 투어를 본 기록 없이 연다 — 첫 준비 뒤 투어 자동 열기를 보는 spec 만 쓴다.
 * holdIngest: 가짜 위키화가 글 조각을 보낸 뒤 `__fake.releaseIngest()` 까지 멈춘다 — 도는 중 화면을 보는 spec 만 쓴다
 */
export const openApp = async (
  page: Page,
  world: WorldName,
  {
    firstRun = false,
    holdIngest = false,
    query = ''
  }: { firstRun?: boolean; holdIngest?: boolean; query?: string } = {}
): Promise<Watched> => {
  const watched: Watched = { errors: [], notPorted: [] }
  const take = (text: string): void => {
    if (onlyKnownNotPorted(text)) watched.notPorted.push(text)
    else watched.errors.push(text)
  }
  page.on('pageerror', (e) => take(String(e)))
  page.on('console', (m) => {
    if (m.type() !== 'error') return
    // 볼트 파일 주소(vault://)와 파비콘은 브라우저 개발 서버에 없다 — 그 밖의 자원(번들·청크) 404 는 오류다
    if (m.text().startsWith('Failed to load resource') && /vault|favicon/.test(m.location().url))
      return
    take(m.text())
  })
  await page.goto(
    '/?world=' +
      world +
      (firstRun ? '&firstRun' : '') +
      (holdIngest ? '&holdIngest' : '') +
      (query ? '&' + query : '')
  )
  // 첫 열기는 개발 서버가 모듈을 처음 변환하는 몫까지 기다린다 — CI 러너(작업자 2)에서 5초를 넘긴다
  await expect(page.getByTestId('chat-pane')).toBeAttached({ timeout: 30000 })
  return watched
}

/** 가짜 백엔드가 모르는 명령·어긋난 인자·렌더러가 보고한 오류·페이지 오류가 없다 */
export const expectClean = async (page: Page, watched: Watched): Promise<void> => {
  const fake = await page.evaluate(() => (window as unknown as { __fake: FakeView }).__fake)
  expect(fake.unknown, 'fake backend: unknown commands').toEqual([])
  expect(fake.badArgs, 'fake backend: arguments the bindings did not send').toEqual([])
  const reported = fake.reported.filter((r) => !onlyKnownNotPorted(r))
  expect(reported, 'renderer error reports').toEqual([])
  expect(watched.errors, 'page errors').toEqual([])
}

/** 지식 관리 한 페이지 안의 구역 */
const KNOWLEDGE_SECTION: Record<string, string> = {
  sources: 'sources',
  search: 'search',
  graph: 'graph',
  lint: 'lint',
  review: 'review'
}

/** 오른쪽 채팅 칸의 탭을 고른다 — 접혀 있으면 먼저 편다 */
export const openChatTab = async (page: Page, tab: string): Promise<void> => {
  const pane = page.getByTestId('chat-pane')
  await pane.waitFor({ state: 'attached' })
  if ((await pane.isVisible()) === false) await page.getByTestId('toggle-chat').click()
  await page.getByTestId('chat-tab-' + tab).click()
}

/** 중앙·옆 칸으로 이동한다 — 채팅·위키화는 옆 칸 탭, 자료·검색·그래프·점검·승인은 지식 관리의 구역, 설정은 대화상자 */
export const goTo = async (page: Page, viewId: string): Promise<void> => {
  if (viewId === 'chat' || viewId === 'ingest') {
    await openChatTab(page, viewId)
    return
  }
  const section = KNOWLEDGE_SECTION[viewId]
  if (section) {
    await page.getByTestId('nav-knowledge').click()
    await expect(page.getByTestId('knowledge-view')).toBeVisible()
    await page.getByTestId('knowledge-tab-' + section).click()
    return
  }
  // 사용 안내는 레일 칸이 아니라 레일 맨 아래 도움말 메뉴의 첫 항목이다
  if (viewId === 'guide') {
    await page.getByTestId('help-menu').click()
    await page.getByRole('menu').getByTestId('help-menu-guide').click()
    return
  }
  // 설정은 중앙 화면이 아니라 셸 위 대화상자다 — 레일에서 연다. 닫을 때까지 뒤 화면은 눌리지 않는다
  if (viewId === 'settings') {
    await page.getByTestId('nav-settings').click()
    await expect(page.getByTestId('settings-dialog')).toBeVisible()
    return
  }
  await page.getByTestId('nav-' + viewId).click()
}

/** 첫 실행 시작하기의 첫 질문 — 답을 적거나(answer) 나중에 적기로 넘긴다(null) */
export const answerPurpose = async (page: Page, answer: string | null): Promise<void> => {
  if (answer === null) {
    await page.getByTestId('purpose-skip').click()
  } else {
    await page.getByTestId('purpose-answer').fill(answer)
    await page.getByTestId('purpose-save').click()
  }
  await expect(page.getByTestId('start-step-purpose')).toHaveAttribute('data-state', 'done')
}

/** 파일 트리에서 그 파일을 드러낸다 — 감싼 폴더를 위에서부터 편다 */
export const revealInTree = async (page: Page, rel: string): Promise<Locator> => {
  const parts = rel.split('/').slice(0, -1)
  for (let i = 1; i <= parts.length; i += 1) {
    const dir = page.getByTestId('tree-dir:' + parts.slice(0, i).join('/'))
    // 앱은 처음 연 문서를 감싼 폴더를 스스로 편다 — 접혔다고 읽은 뒤 그게 먼저 일어나면 누른 것이 도로 접는다.
    // 펴진 채로 남을 때까지 다시 본다
    await expect(async () => {
      if ((await dir.getAttribute('aria-expanded')) !== 'true') await dir.click()
      await expect(dir).toHaveAttribute('aria-expanded', 'true', { timeout: 1000 })
    }).toPass()
  }
  return page.getByTestId('tree-file:' + rel)
}

/** 파일 트리에서 문서를 연다 */
export const openDoc = async (page: Page, rel: string): Promise<void> =>
  (await revealInTree(page, rel)).click()
