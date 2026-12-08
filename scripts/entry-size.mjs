#!/usr/bin/env node
// 첫 화면이 받는 JS 의 크기 — dist-web/index.html 이 부르는 묶음과 그 묶음이 정적으로 이어 받는 묶음을 더해 상한과 견준다.
// 첫 화면에 안 쓰는 화면·라이브러리가 다시 첫 묶음에 들어오면 여기서 막힌다(쓸 때 받기 = components/lazy-part.tsx).
// 사용: pnpm build:web && node scripts/entry-size.mjs
// ui-hangul-ignore: 빌드 스크립트 주석
import { readFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

/** 바이트. 줄이면 같이 낮추고, 올릴 때는 무엇이 첫 화면에 꼭 필요한지 PR 에 적는다
 * 2026-12-08 745_000 → 746_000: 셸 개정(레일 사이드바·창 머리줄·채팅 토글 점·입력 아래 AI 연결 줄)과 첫 실행 질문 칩 사전 —
 * 모두 첫 화면 그 자체다. 메뉴·대화상자처럼 눌러야 뜨는 것은 lazyPart 로 받는다
 * 2026-12-08 746_000 → 752_000: 채팅 칸(첫 화면)의 답 턴(단계 줄·걸린 시간·행동 카드 설명)과 고른 글 칩·인용
 * 2026-12-08 752_000 → 756_000: main #29(pi·OpenCode 엔진, main 상한 750_000)과 합친 크기 754_727 B — #29 의 ko 사전 몫
 * 2026-12-08 756_000 → 758_000: 채팅 칸 틀(머리 종·탭 아이콘·보관함 상태 알약·입력 아래 줄·답 끝 소리 훅) 757_781 B —
 * 모두 첫 화면 그 자체다. 모델·묻는 방식 메뉴·사용량 카드·"+" 메뉴·소리 대화상자·소리 합성은 lazyPart/import() 로 받는다
 * 2026-12-08 758_000 → 760_000: 같은 틀의 검토 반영 759_399 B — 대화별 답 끝 신호·종 켜짐/꺼짐 모양·못 받은 조각의 다시 불러오기·
 * 사용량 카드 문장(ko/en 사전)
 * 2026-12-08 760_000 → 761_500: 레일 로고·도움말 메뉴 단추 761_225 B — 단추·로고 점·ko 사전 문장·⌘, 명령 한 줄.
 * 메뉴 몸통(항목·단축키 표 대화상자·진단 내보내기)은 lazyPart 로 받는다
 * 2026-12-08 761_500 → 762_000: 같은 메뉴의 검토 반영 761_634 B — 업데이트 확인 결과·문제 알리기 다음 할 일(ko 사전 문장)
 * 2026-12-08 762_000 → 762_500: 설정 대화상자 열림 상태(store)·열기 훅·못 받음 처리 762_268 B — 대화상자 틀·목록·절 몸통은 lazyPart 로 받는다
 * 2026-12-08 762_500 → 764_000: 창 머리줄 홈 단추 763_864 B — 홈 탭 열기·돌아가기(store)·ko 사전(홈·계정 문장)·홈 아이콘.
 * 홈 화면·계정 메뉴 몸통은 lazyPart 로 받는다
 * 2026-12-08 764_000 → 765_500: 문서 머리 "…" 메뉴·문서만 보기 765_337 B — 첫 묶음에 느는 것은 미리보기 상태(store 한 조각·순수 계산 `lib/preview-mode`)·
 * 사이드바 가리기·트리 요청 구독(파일 트리·App)·메뉴 모양 상수 공용 파일(`menu-style`, 트리 메뉴가 쓴다)·ko 사전 문장 몇 줄이다.
 * 메뉴 몸통과 "읽기 / 미리보기" 전환(`views/doc-view` 안)은 쓸 때 받는 묶음에 있다. 트리 메뉴가 예전에 따로 들고 있던 모양 문자열은 그 공용 파일로 옮겨 겹침을 뺐다 */
const LIMIT = 765_500

const dist = join(dirname(fileURLToPath(import.meta.url)), '..', 'dist-web')
const html = readFileSync(join(dist, 'index.html'), 'utf8')
const first = [...html.matchAll(/(?:src|href)="\.\/(assets\/[^"]+\.js)"/g)].map((m) => m[1])
if (first.length === 0) throw new Error('entry-size: index.html names no script')

const sizes = new Map()
const visit = (path) => {
  if (sizes.has(path)) return
  const code = readFileSync(join(dist, path), 'utf8')
  sizes.set(path, Buffer.byteLength(code))
  // 정적 import 만 — import("./x.js") 는 쓸 때 받는 것이다
  for (const m of code.matchAll(/(?:from|import)\s*"\.\/([^"]+\.js)"/g)) visit(`assets/${m[1]}`)
}
first.forEach(visit)

const total = [...sizes.values()].reduce((sum, n) => sum + n, 0)
for (const [path, n] of sizes) console.log(`${n} ${path}`)
console.log(`entry: ${total} B of ${LIMIT} B`)
if (total > LIMIT) process.exitCode = 1
