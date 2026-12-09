import { useCallback, useEffect, useId, useRef, useState } from 'react'
import {
  CLAUDE_MODEL_ALIASES,
  isListedModel,
  listsModels,
  type EngineKind,
  type EngineSettings
} from '../../../shared/engine-settings'
import { SettingsSection } from '../components/layout/settings-section'
import { SettingsRow } from '../components/layout/settings-row'
import { Select } from '../components/ui/select'
import { useSetup } from '../hooks/use-setup'
import { Button } from '../components/ui/button'
import {
  announceEngineSettings,
  onEngineSettingsChanged,
  switchEngine
} from '../lib/engine-settings-sync'
import { toUserError, type UserError } from '../lib/user-error'
import { ErrorNote } from '../components/error-note'
import { getT, useT } from '../lib/i18n'
import { ENGINE_NAME } from '../lib/install-guide'
import { AI_SECTION } from '../lib/reveal-settings'
import { pickableEngines } from '../lib/release-engines'

/** 저장됨 한 줄, 또는 실패 — 문장 + 접은 원문 + (저장 실패면) 같은 값을 다시 보내는 단추 */
type Status = { ok: true; text: string } | { ok: false; error: UserError; retry?: () => void }

// 설정 → AI 설정 — 엔진 CLI 와 모델 하나. 채팅·위키화·AI 점검이 모두 이 모델을 쓴다.
// 위키 초안만 고급의 draftModel 로 따로 둘 수 있다(없으면 이 모델).
// 목록에 없는 이름(새 모델·Codex 모델)은 설정 맨 아래 '고급' 에서 넣는다 — 여기서는 그 이름을 보여 주기만 한다.
const EngineSection = (): React.JSX.Element => {
  const t = useT()
  const [settings, setSettings] = useState<EngineSettings | null>(null)
  const [engine, setEngine] = useState<EngineKind>('claude')
  const [model, setModel] = useState('')
  const [status, setStatus] = useState<Status | null>(null)
  const [busy, setBusy] = useState(false)
  // pi·opencode 모델 목록 — 어느 엔진의 목록인지 같이 둔다(엔진을 바꾸면 새 목록이 올 때까지 읽는 중). AI 프로그램에게 묻는다(몇 초)
  const [listed, setListed] = useState<{
    engine: EngineKind
    models: string[]
    error: UserError | null
  } | null>(null)
  const [reloads, setReloads] = useState(0)
  // "다시 읽기" 로 돈 차례만 CLI 에게 새로 묻는다 — 엔진을 바꿀 때는 캐시를 쓴다
  const seenReloads = useRef(0)
  const modelId = useId()
  // 엔진을 바꿔 저장하면 위의 "AI 연결" 이 가리키는 대상도 바뀐다 — 같이 다시 읽지 않으면 이전 엔진의 상태가 남는다
  const { refresh } = useSetup()

  // 저장된 값을 다시 읽어 화면에 맞춘다 — 다른 칸이 저장했을 때, 내 저장이 실패했을 때
  const load = useCallback((): void => {
    window.api
      .getEngineSettings()
      .then((loaded) => {
        setSettings(loaded)
        setEngine(loaded.engine)
        setModel(loaded.model ?? '')
      })
      .catch((err: unknown) =>
        setStatus({ ok: false, error: toUserError(err, getT().settings.aiReadFailed) })
      )
  }, [])

  useEffect(() => {
    load()
    return onEngineSettingsChanged(load)
  }, [load])

  // 저장된 엔진의 목록만 묻는다 — 고른 직후(저장 전)에 물으면 옛 엔진의 목록이 온다
  const savedEngine = settings?.engine
  useEffect(() => {
    if (!savedEngine || !listsModels(savedEngine)) return
    let live = true
    const fresh = reloads !== seenReloads.current
    seenReloads.current = reloads
    window.api
      .listEngineModels(fresh)
      .then((found) => {
        if (live) setListed({ engine: savedEngine, models: found, error: null })
      })
      .catch((err: unknown) => {
        if (live)
          setListed({
            engine: savedEngine,
            models: [],
            error: toUserError(err, getT().engineMain.modelsFailed)
          })
      })
    return () => {
      live = false
    }
  }, [savedEngine, reloads])
  // 고른 엔진(화면)과 저장된 엔진이 같을 때만 — 엔진을 바꿔 저장하는 동안 옛 엔진의 목록을 새 엔진 칸에 보이지 않게
  const current =
    listed !== null && listed.engine === savedEngine && engine === savedEngine ? listed : null
  const models = current?.models ?? null
  const modelsError = current?.error ?? null
  const reloadModels = (): void => {
    setListed(null)
    setReloads((n) => n + 1)
  }

  // 저장된 이름이 목록에 없으면 고급에서 넣은 것이다 — 목록에 그 이름 하나를 더해 둔다
  const saved = settings?.model
  const custom = saved && !isListedModel(engine, saved) ? saved : null
  const locked = !settings || busy

  const saveModel = (next: string): void =>
    persist(
      () => setModel(next),
      () =>
        window.api
          .setEngineSettings({
            engine,
            model: next || undefined,
            draftModel: settings?.draftModel,
            // 채팅 메뉴에서 고른 생각 깊이는 모델을 바꿔도 남는다(엔진을 바꾸면 switchEngine 이 비운다)
            effort: settings?.effort
          })
          .then(announceEngineSettings)
    )

  // 엔진도 모델도 고르는 즉시 저장한다 — 저장 단추가 따로 있으면 고르고 떠난 사람의 선택이 말없이 사라진다.
  // 고른 값은 먼저 화면에 보이고(다시 읽기를 기다리는 사이 옛 엔진으로 고르지 않게), 저장이 도는 동안은 잠근다.
  // 실패하면 저장된 값으로 되돌린다 — 화면과 settings.json 이 어긋난 채 남지 않게
  // 실패하면 같은 두 일(화면에 보이기·저장)을 다시 하는 단추를 낸다
  const persist = (show: () => void, save: () => Promise<unknown>): void => {
    show()
    setBusy(true)
    setStatus(null)
    save()
      .then(() => {
        setStatus({ ok: true, text: getT().settings.saved })
        refresh()
      })
      .catch((err: unknown) => {
        setStatus({
          ok: false,
          error: toUserError(err, getT().settings.aiSaveFailed),
          retry: () => persist(show, save)
        })
        load()
      })
      .finally(() => setBusy(false))
  }

  return (
    <SettingsSection id={AI_SECTION} title={t.settings.ai.title}>
      <SettingsRow label={t.settings.ai.pick} description={t.settings.ai.help[engine]}>
        <div className="flex flex-wrap gap-2" role="group" aria-label={t.settings.ai.pick}>
          {pickableEngines(engine).map((kind) => (
            <Button
              key={kind}
              size="sm"
              variant={engine === kind ? 'default' : 'outline'}
              aria-pressed={engine === kind}
              data-testid={`engine-kind:${kind}`}
              disabled={locked}
              onClick={() => {
                if (kind === engine) return
                persist(
                  () => {
                    setEngine(kind)
                    setModel('')
                  },
                  () => switchEngine(kind)
                )
              }}
            >
              {ENGINE_NAME[kind]}
            </Button>
          ))}
        </div>
      </SettingsRow>
      {/* Codex 쪽은 고를 칸이 없어 라벨을 걸 대상이 없다 */}
      <SettingsRow
        label={t.settings.ai.model}
        htmlFor={engine !== 'codex' ? modelId : undefined}
        description={t.settings.ai.saveNote}
      >
        {engine === 'claude' ? (
          <Select
            className="w-64"
            id={modelId}
            data-testid="engine-model"
            disabled={locked}
            value={model}
            onChange={(e) => saveModel(e.target.value)}
          >
            <option value="">{t.settings.ai.defaultModel}</option>
            {CLAUDE_MODEL_ALIASES.map((alias) => (
              <option key={alias} value={alias}>
                {alias} — {t.settings.ai.modelHint[alias as keyof typeof t.settings.ai.modelHint]}
              </option>
            ))}
            {custom && <option value={custom}>{t.settings.ai.customModel(custom)}</option>}
          </Select>
        ) : listsModels(engine) ? (
          <Select
            className="w-64"
            id={modelId}
            data-testid="engine-model"
            disabled={locked || models === null}
            value={model}
            onChange={(e) => saveModel(e.target.value)}
          >
            <option value="">{t.settings.ai.defaultModel}</option>
            {(models ?? []).map((name) => (
              <option key={name} value={name}>
                {name.startsWith('ollama/') ? t.settings.ai.localModel(name) : name}
              </option>
            ))}
            {/* 목록에 없는 저장값(고급에서 넣은 이름·지금은 꺼진 ollama 모델) — 고른 값이 말없이 사라지지 않게 */}
            {/* 읽는 중에도 저장된 모델을 보인다 — 기본 모델로 바뀐 것처럼 보이지 않게 */}
            {model && (models === null || modelsError !== null) && (
              <option value={model}>{model}</option>
            )}
            {model && models !== null && modelsError === null && !models.includes(model) && (
              <option value={model}>{t.settings.ai.unlistedModel(model)}</option>
            )}
          </Select>
        ) : (
          <p className="text-callout text-muted-foreground" data-testid="engine-model-note">
            {custom ? t.settings.ai.customModel(custom) : t.settings.ai.codexDefault}
          </p>
        )}
      </SettingsRow>
      {listsModels(engine) && (
        <div
          className="mt-2 flex flex-wrap items-center gap-x-3 gap-y-1"
          data-testid="engine-models-state"
        >
          {models === null ? (
            <p role="status" className="text-caption text-muted-foreground">
              {t.settings.ai.modelsLoading}
            </p>
          ) : modelsError ? (
            <ErrorNote error={modelsError} testId="engine-models-error" />
          ) : (
            models.length === 0 && (
              <p className="text-caption text-muted-foreground" data-testid="engine-models-empty">
                {t.settings.ai.modelsEmpty}
              </p>
            )
          )}
          {models !== null && (
            <Button
              size="sm"
              variant="link"
              className="h-auto px-0"
              data-testid="engine-models-reload"
              onClick={reloadModels}
            >
              {t.settings.ai.reloadModels}
            </Button>
          )}
        </div>
      )}
      {/* 행의 설명은 두 줄까지만 보인다 — 전체 글은 여기 접어 둔다 */}
      <details className="mt-2 text-caption text-muted-foreground" data-testid="engine-details">
        <summary className="focus-ring cursor-pointer rounded-sm">{t.shell.details}</summary>
        <p className="mt-1">{t.settings.ai.help[engine]}</p>
        <p className="mt-1">{t.settings.ai.modelNote}</p>
      </details>
      {status?.ok === true && (
        <p
          data-testid="engine-save-status"
          role="status"
          className="text-caption mt-2 text-muted-foreground"
        >
          {status.text}
        </p>
      )}
      {status?.ok === false && (
        <ErrorNote
          error={status.error}
          testId="engine-save-status"
          className="mt-2"
          action={
            status.retry && {
              label: t.settings.saveAgain,
              testId: 'engine-save-retry',
              disabled: busy,
              onClick: status.retry
            }
          }
        />
      )}
    </SettingsSection>
  )
}

export default EngineSection
