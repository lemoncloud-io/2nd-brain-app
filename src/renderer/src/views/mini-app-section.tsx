// 지식 관리 "미니앱" 구역(플랜 s22) — 보관함에 담긴 미니앱 목록과 열기. 열면 따로 창이 뜬다.
// 고장 난 앱은 까닭 한 줄 + 접어 둔 원문(폴더 이름·읽기 오류)으로 남고, 다른 앱은 그대로 열린다.
import { useCallback, useEffect, useRef, useState } from 'react'
import type { MiniAppEntry } from '../../../shared/ipc-contract'
import { AppWindow } from 'lucide-react'
import { Button } from '../components/ui/button'
import { EmptyState, ViewBody, ViewHeader } from '../components/layout/view'
import { useWorkbench } from '../store/workbench'
import { errorLine } from '../lib/user-error'
import { getT, useT } from '../lib/i18n'
import { problemText } from '../lib/mini-app-text'

/** 접어 둔 원문 — 폴더 이름과 읽기 오류 */
const problemDetail = (entry: Extract<MiniAppEntry, { kind: 'broken' }>): string => {
  const { problem } = entry
  const extra =
    problem.kind === 'not-json'
      ? problem.detail
      : problem.kind === 'id-mismatch'
        ? problem.id
        : problem.kind === 'unsupported-permission'
          ? problem.name
          : ''
  return ['.doki/apps/' + entry.folder, problem.kind, extra].filter(Boolean).join(' · ') // ui-hangul-ignore: 원문
}

export const MiniAppSection = (): React.JSX.Element => {
  const t = useT()
  const [apps, setApps] = useState<MiniAppEntry[] | null>(null)
  const [error, setError] = useState<string | null>(null)
  const [opening, setOpening] = useState<string | null>(null)
  const showing = useWorkbench((s) => s.view === 'knowledge' && s.knowledgeSection === 'apps')

  // 마지막으로 보낸 읽기만 반영한다 — 보관함 전환·연달아 새로 불러오기에서 늦게 온 옛 목록이 새 목록을 덮지 않게
  const asked = useRef(0)
  const refresh = useCallback((): void => {
    const ticket = ++asked.current
    window.api
      .listMiniApps()
      .then((next) => {
        if (ticket !== asked.current) return
        setApps(next)
        setError(null)
      })
      .catch((err: unknown) => {
        if (ticket !== asked.current) return
        setError(errorLine(err, getT().miniApp.loadFailed))
      })
  }, [])

  // 숨긴 채 마운트돼 있다 — 구역에 들어올 때와 보관함을 바꿀 때(빈 rels) 다시 읽는다
  useEffect(() => {
    if (showing) refresh()
  }, [showing, refresh])
  useEffect(
    () =>
      window.api.onWikiChanged((rels) => {
        if (rels.length === 0) refresh()
      }),
    [refresh]
  )

  const open = (id: string): void => {
    setOpening(id)
    setError(null)
    window.api
      .openMiniApp(id)
      .catch((err: unknown) => setError(errorLine(err, getT().miniApp.openFailed)))
      .finally(() => setOpening(null))
  }

  const ready = (apps ?? []).filter((a) => a.kind === 'ready')
  const broken = (apps ?? []).filter((a) => a.kind === 'broken')

  // 머리·빈 상태는 다른 지식 관리 탭(점검·승인)과 같은 꼴이다 — 이 탭만 h2 머리라 화면 제목이 없었다(2026-12-07)
  return (
    <>
      <ViewHeader title={t.miniApp.title} description={t.miniApp.description}>
        <Button variant="outline" size="sm" onClick={refresh} data-testid="mini-app-reload">
          {t.miniApp.reload}
        </Button>
      </ViewHeader>
      <ViewBody>
        <div className="flex flex-col gap-4" data-testid="mini-app-section">
          {error !== null && (
            <p role="alert" className="text-caption text-destructive" data-testid="mini-app-error">
              {error}
            </p>
          )}

          {apps === null && error === null && (
            <p className="text-caption text-muted-foreground">{t.miniApp.loading}</p>
          )}

          {apps !== null && apps.length === 0 && (
            <div data-testid="mini-app-empty">
              <EmptyState
                icon={AppWindow}
                title={t.miniApp.empty}
                description={t.miniApp.emptyHint}
              />
            </div>
          )}

          {ready.length > 0 && (
            <ul className="flex flex-col gap-2" data-testid="mini-app-list">
              {ready.map((app) => (
                <li
                  key={app.id}
                  className="flex items-center gap-3 rounded-md border border-hairline px-4 py-3"
                  data-testid={`mini-app-${app.id}`}
                >
                  <span className="min-w-0 flex-1 truncate font-medium">{app.title}</span>
                  <Button
                    size="sm"
                    onClick={() => open(app.id)}
                    disabled={opening === app.id}
                    aria-label={t.miniApp.openLabel(app.title)}
                    data-testid={`mini-app-open-${app.id}`}
                  >
                    {opening === app.id ? t.miniApp.opening : t.miniApp.open}
                  </Button>
                </li>
              ))}
            </ul>
          )}

          {broken.length > 0 && (
            <section className="flex flex-col gap-2" data-testid="mini-app-broken">
              <h3 className="text-caption font-medium">{t.miniApp.broken}</h3>
              <p className="text-caption text-muted-foreground">{t.miniApp.brokenHint}</p>
              <ul className="flex flex-col gap-2">
                {broken.map((app) => (
                  <li
                    key={app.folder}
                    className="rounded-md border border-hairline px-4 py-3 text-caption"
                    data-testid={`mini-app-broken-${app.folder}`}
                  >
                    <p>{problemText(app.problem)}</p>
                    <details className="text-muted-foreground">
                      <summary className="cursor-pointer">{t.miniApp.details}</summary>
                      <code className="break-all">{problemDetail(app)}</code>
                    </details>
                  </li>
                ))}
              </ul>
            </section>
          )}
        </div>
      </ViewBody>
    </>
  )
}
