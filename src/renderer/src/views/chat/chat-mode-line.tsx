// 입력칸 아래 한 줄 — 지금 쓰는 AI·모델과 묻는 방식. 설정에 있는 값을 보여 주기만 한다(바꾸는 곳은 설정).
// 설정에서 바꾼 것이 채팅에 붙었는지 여기서 본다. "전부 바로"는 묻지 않고 실행하니 질문하는 자리에서 눈에 띄게 둔다.
import { useEffect, useState } from 'react'
import { ShieldAlert } from 'lucide-react'
import type { ChatPermissionMode } from '../../../../shared/chat-permission'
import type { EngineKind } from '../../../../shared/engine-settings'
import { ENGINE_NAME } from '../../lib/install-guide'
import { onEngineSettingsChanged } from '../../lib/engine-settings-sync'
import { CHAT_SECTION, revealSettingsSection } from '../../lib/reveal-settings'
import { useWorkbench } from '../../store/workbench'
import { cn } from '../../lib/utils'
import { useT } from '../../lib/i18n'

type Engine = { engine: EngineKind; model: string | null }

export const ChatModeLine = ({
  permissionMode
}: {
  permissionMode: ChatPermissionMode
}): React.JSX.Element | null => {
  const t = useT()
  const setView = useWorkbench((s) => s.setView)
  const [engine, setEngine] = useState<Engine | null>(null)

  useEffect(() => {
    const load = (): void => {
      // 읽기 자체가 던져도(명령이 없는 자리) 줄만 비운다 — 입력칸까지 같이 죽지 않게
      Promise.resolve()
        .then(() => window.api.getEngineSettings())
        .then((loaded) => setEngine({ engine: loaded.engine, model: loaded.model ?? null }))
        // 못 읽으면 줄을 비워 둔다 — 틀린 AI 이름을 보이는 것보다 낫다
        .catch(() => setEngine(null))
    }
    load()
    return onEngineSettingsChanged(load)
  }, [])

  if (engine === null) return null
  const risky = permissionMode === 'all'
  const mode = t.tools.mode[permissionMode]
  const ai = engine.model
    ? `${ENGINE_NAME[engine.engine]} · ${engine.model}`
    : ENGINE_NAME[engine.engine]
  return (
    <button
      type="button"
      data-testid="chat-mode-line"
      data-risky={risky}
      title={`${mode.hint} — ${t.chatView.modeLine.open}`}
      aria-label={t.chatView.modeLine.label(ai, mode.label)}
      onClick={() => {
        setView('settings')
        revealSettingsSection(CHAT_SECTION)
      }}
      className={cn(
        'focus-ring flex h-6 max-w-full min-w-0 items-center gap-1 rounded-sm px-1.5 text-micro transition-colors',
        risky
          ? 'font-medium text-warning-foreground hover:bg-accent'
          : 'text-muted-foreground hover:text-foreground'
      )}
    >
      {risky && <ShieldAlert aria-hidden className="size-3 shrink-0" />}
      <span className="truncate">
        {ai} · {mode.label}
      </span>
    </button>
  )
}
