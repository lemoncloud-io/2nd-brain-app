// 채팅 입력이 보관함이 선언한 도구를 여는 말인지 — 맞으면 입력칸 위에 "열기" 단추를 낸다(AI 를 거치지 않는다).
// 여는 말(ask)과 같거나, "<도구 이름> [좀] <여는 동사><부탁 어미>" · "open <도구 이름>" 꼴의 짧은 말일 때만.
// 이름과 동사가 같이 나와도 질문(어떻게 열어·왜 안 켜져·실행 로그)은 AI 에 그대로 간다.
import type { LaunchItem } from './ipc/launch'

// ui-hangul-ignore: 입력 매칭 규칙(사용자가 치는 말의 꼴) — 화면 문구가 아니다
const KO_TAIL =
  /^(좀|한번|빨리)?(열어|띄워|보여|켜|실행해|열기)(줘|줘요|줄래|줄래요|주세요|봐|봐줘|요)?$/
const EN = /^(please)?(open|launch|show|start|run)(the)?(.+?)(please)?$/

const norm = (text: string): string =>
  text
    .normalize('NFC')
    .toLowerCase()
    .replace(/[\s\p{P}\p{S}]+/gu, '')

export const matchLauncher = (draft: string, items: LaunchItem[]): LaunchItem | null => {
  const said = norm(draft)
  if (said === '') return null
  const runnable = items.filter((item) => item.runnable)
  const asked = runnable.find((item) => item.ask !== null && norm(item.ask) === said)
  if (asked) return asked
  const english = EN.exec(said)?.[4]
  return (
    runnable.find((item) => {
      const name = norm(item.title)
      if (name.length < 2) return false
      if (english === name) return true
      return said.startsWith(name) && KO_TAIL.test(said.slice(name.length))
    }) ?? null
  )
}
