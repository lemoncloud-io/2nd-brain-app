// AI 연결 상태 한 벌 — 입력칸 아래 연결 줄과 접힌 채팅 토글의 점이 같이 읽는다.
// 시작하기·설정과 같은 준비 상태(useSetup)를 읽는다 — 따로 읽어 두면 시작하기에서 연결해도
// 보관함을 만들 때까지 "설치 안 됨" 으로 남았다(2026-12-07 처음 쓰는 사람)
import { useSetup } from '../../hooks/use-setup'
import { useT } from '../../lib/i18n'
import { ENGINE_NAME } from '../../lib/install-guide'

export type EngineHealth = { tone: 'idle' | 'ok' | 'warn'; name: string; text: string }

export const useEngineHealth = (): EngineHealth => {
  const t = useT()
  const engine = useSetup().engineStatus ?? null
  const name = ENGINE_NAME[engine?.engine ?? 'claude']
  if (engine === null) return { tone: 'idle', name, text: t.shell.checking }
  if ('missing' in engine.cli) return { tone: 'warn', name, text: t.shell.engineMissing }
  return engine.auth.loggedIn
    ? { tone: 'ok', name, text: t.shell.engineConnected(engine.auth.email ?? null) }
    : {
        tone: 'warn',
        name,
        text: engine.auth.unknown ? t.shell.engineUnknown : t.shell.engineLoggedOut
      }
}
