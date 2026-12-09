// "미니앱" 화면(사이드바 지식 관리 아래, 미니앱이 있는 보관함에만) — 보관함이 선언한 로컬 도구(볼트 뷰어 등)와 그 안의 앱 목록.
// 열기는 채팅 입력칸 "열기" 와 같은 길(openLauncher → 확인 → 실행 → 웹 탭)이고 확인·진행·실패 화면은 launch-host 가 맡는다.
// Doki 가 켤 수 없는 도구는 여는 말을 채팅에 넣는다. 목록은 useLaunchEvents 가 보관함·파일이 바뀔 때 다시 읽는다
import { useState } from 'react'
import { Shapes } from 'lucide-react'
import type { LaunchItem } from '../../../shared/ipc-contract'
import { Button } from '../components/ui/button'
import { EmptyState, ViewBody, ViewHeader } from '../components/layout/view'
import { useWorkbench } from '../store/workbench'
import { errorLine } from '../lib/user-error'
import { getT, useT } from '../lib/i18n'
import { useChat } from './chat/chat-context'
import { useLaunchers } from './launch/use-launchers'

type Open = (item: LaunchItem, path?: string) => void

/** 도구 한 줄의 단추 — Doki 가 켜면 "열기", 못 켜면 여는 말을 채팅으로 */
const ToolAction = ({ item, open }: { item: LaunchItem; open: Open }): React.JSX.Element | null => {
  const t = useT()
  const askChat = useWorkbench((s) => s.askChat)
  const { setDraft } = useChat()
  if (item.runnable)
    return (
      <Button
        size="sm"
        onClick={() => open(item)}
        aria-label={t.launch.openLabel(item.title)}
        data-testid={`tool-open-${item.id}`}
      >
        {t.launch.open}
      </Button>
    )
  const ask = item.ask
  if (ask === null) return null
  return (
    <Button
      size="sm"
      variant="outline"
      onClick={() => {
        setDraft(ask)
        askChat()
      }}
      title={t.launch.view.viaChatHint}
      data-testid={`tool-chat-${item.id}`}
    >
      {t.launch.view.viaChat}
    </Button>
  )
}

/** 도구 안의 앱 — 도구를 띄운 뒤 `/apps/<id>` 로 간다 */
const ToolApps = ({ item, open }: { item: LaunchItem; open: Open }): React.JSX.Element | null => {
  const t = useT()
  if (!item.runnable || item.apps.length === 0) return null
  return (
    <section className="flex flex-col gap-1.5 border-t border-hairline pt-3">
      <h3 className="text-caption text-muted-foreground">{t.launch.view.appsIn(item.title)}</h3>
      <ul className="flex flex-wrap gap-2" data-testid={`tool-apps-${item.id}`}>
        {item.apps.map((app) => (
          <li key={app.id}>
            <Button
              size="sm"
              variant="outline"
              onClick={() => open(item, `/apps/${app.id}`)}
              aria-label={t.launch.openLabel(app.title)}
              data-testid={`tool-app-${item.id}-${app.id}`}
            >
              {app.title}
            </Button>
          </li>
        ))}
      </ul>
    </section>
  )
}

export const ToolsView = (): React.JSX.Element => {
  const t = useT()
  const items = useLaunchers((s) => s.items)
  const load = useLaunchers((s) => s.load)
  const [error, setError] = useState<string | null>(null)

  const open: Open = (item, path) => {
    setError(null)
    window.api
      .openLauncher(item.id, path)
      .catch((err: unknown) => setError(errorLine(err, getT().launch.failed(item.title))))
  }

  return (
    <>
      <ViewHeader title={t.launch.view.title} description={t.launch.view.description}>
        <Button variant="outline" size="sm" onClick={load} data-testid="tools-reload">
          {t.launch.view.reload}
        </Button>
      </ViewHeader>
      <ViewBody>
        <div className="flex flex-col gap-4" data-testid="tools-section">
          {error !== null && (
            <p role="alert" className="text-caption text-destructive" data-testid="tools-error">
              {error}
            </p>
          )}
          {items.length === 0 ? (
            <div data-testid="tools-empty">
              <EmptyState
                icon={Shapes}
                title={t.launch.view.empty}
                description={t.launch.view.emptyHint}
              />
            </div>
          ) : (
            <ul className="flex flex-col gap-2" data-testid="tools-list">
              {items.map((item) => (
                <li
                  key={item.id}
                  className="flex flex-col gap-3 rounded-md border border-hairline px-4 py-3"
                  data-testid={`tool-${item.id}`}
                >
                  <div className="flex items-center gap-3">
                    <div className="min-w-0 flex-1">
                      <p className="truncate font-medium">{item.title}</p>
                      {item.description !== '' && (
                        <p className="text-caption text-muted-foreground">{item.description}</p>
                      )}
                    </div>
                    <ToolAction item={item} open={open} />
                  </div>
                  <ToolApps item={item} open={open} />
                </li>
              ))}
            </ul>
          )}
        </div>
      </ViewBody>
    </>
  )
}
