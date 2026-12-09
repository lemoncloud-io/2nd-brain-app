// 단축키 표(도움말 메뉴의 대화상자) 줄 만들기 — 명령 표를 읽어 같은 이름끼리 묶는다
/**
 * 단축키 표 한 줄 — 같은 이름의 명령(새 탭 ⌥⌘T / ⌘N)은 한 줄에 키 둘로 묶는다.
 * 키가 없는 명령(팔레트에서만 부르는 것)은 뺀다. 순서는 명령 표 순서다
 */
export const shortcutRows = (
  commands: readonly { label: string; keys?: string }[]
): { label: string; keys: string[] }[] => {
  const rows = new Map<string, string[]>()
  for (const c of commands) {
    if (c.keys === undefined) continue
    rows.set(c.label, [...(rows.get(c.label) ?? []), c.keys])
  }
  return [...rows].map(([label, keys]) => ({ label, keys }))
}
