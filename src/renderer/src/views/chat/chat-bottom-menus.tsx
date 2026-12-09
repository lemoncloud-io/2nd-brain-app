// 채팅 맨 아래 줄의 단추 셋 — 엔진·모델·생각 깊이(누르면 메뉴) · 묻는 방식(누르면 메뉴) · 대화 사용량 고리(올리면 카드).
// 메뉴·카드 몸통은 눌러야 뜨는 것이라 이 파일 통째로 lazyPart 로 받는다(chat-bottom-line.tsx) — 첫 화면 묶음 밖.
// 새 IPC 는 없다: 모델·생각 깊이는 getEngineSettings·setEngineSettings·listEngineModels, 묻는 방식은 setChatDefaults(설정과 같은 길),
// 사용량은 세션이 알려 온 값과 getAccountUsage.
import { useCallback, useEffect, useRef, useState } from 'react'
import { DropdownMenu, Popover } from 'radix-ui'
import { Check, FoldVertical, RotateCw, ShieldAlert } from 'lucide-react'
import {
  CLAUDE_MODEL_ALIASES,
  EFFORT_LEVELS,
  listsModels,
  type EngineKind,
  type EngineSettings
} from '../../../../shared/engine-settings'
import { CHAT_PERMISSION_MODES, type ChatPermissionMode } from '../../../../shared/chat-permission'
import { useSetup } from '../../hooks/use-setup'
import { announceChatDefaults } from '../../lib/chat-defaults-sync'
import { announceEngineSettings, onEngineSettingsChanged } from '../../lib/engine-settings-sync'
import { ENGINE_NAME } from '../../lib/install-guide'
import { shortModel } from '../../lib/model-label'
import { AI_SECTION, CHAT_SECTION, revealSettingsSection } from '../../lib/reveal-settings'
import { HIGH_USED } from '../../lib/usage-text'
import { cn } from '../../lib/utils'
import { getT, useT } from '../../lib/i18n'
import { useWorkbench } from '../../store/workbench'
import { ITEM, LABEL, SEPARATOR } from '../../components/layout/menu-style'
import type { ChatSession } from './use-chat-session'
import { useAccountParts } from './use-account-parts'

const MENU =
  'z-50 max-h-80 min-w-52 overflow-y-auto rounded-md border border-hairline bg-elevated p-1 shadow-overlay'
const TRIGGER =
  'focus-ring flex h-6 min-w-0 items-center gap-1 rounded-sm px-1.5 text-micro transition-colors'

/** 고르는 한 줄 — 오른쪽 끝에 고른 표시(체크) */
const RadioRow = ({
  children,
  className,
  ...item
}: {
  value: string
  children: React.ReactNode
  className?: string
  'data-testid'?: string
  title?: string
}): React.JSX.Element => (
  <DropdownMenu.RadioItem className={cn(ITEM, className)} {...item}>
    {children}
    <DropdownMenu.ItemIndicator>
      <Check aria-hidden className="size-3.5" />
    </DropdownMenu.ItemIndicator>
  </DropdownMenu.RadioItem>
)

/** 이 엔진에서 고를 수 있는 모델 이름 — Claude 는 별칭, pi·opencode 는 CLI 에게 묻는다, Codex 는 목록이 없다 */
const useModelChoices = (
  engine: EngineKind | null,
  open: boolean
): { names: string[]; state: 'ready' | 'loading' | 'failed' } => {
  // names 가 null 이면 그 엔진의 목록을 못 읽은 것이다 — 읽는 중과 다른 문구
  const [listed, setListed] = useState<{ engine: EngineKind; names: string[] | null } | null>(null)
  useEffect(() => {
    if (!open || engine === null || !listsModels(engine)) return
    let live = true
    Promise.resolve()
      .then(() => window.api.listEngineModels(false))
      .then((names) => {
        if (live) setListed({ engine, names })
      })
      .catch(() => {
        if (live) setListed({ engine, names: null })
      })
    return () => {
      live = false
    }
  }, [engine, open])
  if (engine === null) return { names: [], state: 'ready' }
  if (engine === 'claude') return { names: CLAUDE_MODEL_ALIASES, state: 'ready' }
  if (!listsModels(engine)) return { names: [], state: 'ready' }
  // 엔진을 바꾼 직후에는 옛 엔진의 목록이 아직 남아 있다 — 같은 엔진의 것만 쓴다
  if (listed === null || listed.engine !== engine) return { names: [], state: 'loading' }
  return listed.names === null
    ? { names: [], state: 'failed' }
    : { names: listed.names, state: 'ready' }
}

const ModelMenu = ({
  onError
}: {
  onError: (text: string | null) => void
}): React.JSX.Element | null => {
  const t = useT()
  const [settings, setSettings] = useState<EngineSettings | null>(null)
  const [open, setOpen] = useState(false)

  useEffect(() => {
    const load = (): void => {
      // 읽기 자체가 던져도(명령이 없는 자리) 단추만 비운다 — 입력칸까지 같이 죽지 않게
      Promise.resolve()
        .then(() => window.api.getEngineSettings())
        .then(setSettings)
        // 못 읽으면 단추를 비워 둔다 — 틀린 AI 이름을 보이는 것보다 낫다
        .catch(() => setSettings(null))
    }
    load()
    return onEngineSettingsChanged(load)
  }, [])

  const choices = useModelChoices(settings?.engine ?? null, open)
  if (settings === null) return null
  const current = settings.model ?? null
  const effort = settings.effort ?? null
  const ai = [
    ENGINE_NAME[settings.engine],
    settings.model ?? t.chatView.bottom.defaultModel,
    ...(effort ? [t.chatView.bottom.effortName(effort)] : [])
  ].join(' · ')
  // 저장된 이름이 목록에 없으면(고급에서 직접 넣은 것) 그 이름 하나를 목록에 더해 고른 채로 둔다
  const names =
    current !== null && !choices.names.includes(current)
      ? [...choices.names, current]
      : choices.names

  // 엔진 설정을 새로 읽어 고른 칸 하나만 바꾼다 — 그사이 설정에서 바뀐 엔진·초안 모델을 덮지 않는다
  const save = (patch: Partial<EngineSettings>, failed: () => string): void => {
    onError(null)
    Promise.resolve()
      .then(() => window.api.getEngineSettings())
      .then((saved) => window.api.setEngineSettings({ ...saved, ...patch }))
      .then(announceEngineSettings)
      .catch(() => onError(failed()))
  }
  const choose = (value: string): void => {
    const next = value === '' ? undefined : value
    if ((next ?? null) === current) return
    save({ model: next }, () => getT().chatView.bottom.modelSaveFailed)
  }
  const chooseEffort = (value: string): void => {
    const next = value === '' ? undefined : value
    if ((next ?? null) === effort) return
    save({ effort: next }, () => getT().chatView.bottom.effortSaveFailed)
  }

  return (
    <DropdownMenu.Root open={open} onOpenChange={setOpen}>
      <DropdownMenu.Trigger asChild>
        <button
          type="button"
          data-testid="chat-model"
          aria-label={t.chatView.bottom.model(ai)}
          title={t.chatView.bottom.model(ai)}
          className={cn(TRIGGER, 'text-muted-foreground hover:text-foreground')}
        >
          <span className="truncate">{ai}</span>
        </button>
      </DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <DropdownMenu.Content align="start" side="top" sideOffset={6} className={MENU}>
          <DropdownMenu.Label className={LABEL}>{t.chatView.bottom.modelMenu}</DropdownMenu.Label>
          <DropdownMenu.RadioGroup value={current ?? ''} onValueChange={choose}>
            <RadioRow value="">
              <span className="min-w-0 flex-1 truncate">{t.chatView.bottom.defaultModel}</span>
            </RadioRow>
            {names.map((name) => (
              <RadioRow key={name} value={name}>
                <span className="min-w-0 flex-1 truncate">{name}</span>
              </RadioRow>
            ))}
          </DropdownMenu.RadioGroup>
          {choices.state === 'loading' && (
            <p className="px-2 py-1.5 text-caption text-muted-foreground">
              {t.chatView.bottom.modelsLoading}
            </p>
          )}
          {choices.state === 'failed' && (
            <p className="px-2 py-1.5 text-caption text-muted-foreground">
              {t.chatView.bottom.modelsFailed}
            </p>
          )}
          <DropdownMenu.Separator className={SEPARATOR} />
          <DropdownMenu.Label className={LABEL}>{t.chatView.bottom.effortMenu}</DropdownMenu.Label>
          <DropdownMenu.RadioGroup value={effort ?? ''} onValueChange={chooseEffort}>
            <RadioRow value="" data-testid="chat-effort-default">
              <span className="min-w-0 flex-1 truncate">{t.chatView.bottom.defaultEffort}</span>
            </RadioRow>
            {EFFORT_LEVELS[settings.engine].map((level) => (
              <RadioRow
                key={level}
                value={level}
                data-testid={`chat-effort-${level}`}
                title={level}
              >
                <span className="min-w-0 flex-1 truncate">
                  {t.chatView.bottom.effortName(level)}
                </span>
              </RadioRow>
            ))}
          </DropdownMenu.RadioGroup>
          <DropdownMenu.Separator className={SEPARATOR} />
          <DropdownMenu.Item
            data-testid="chat-model-settings"
            className={ITEM}
            onSelect={() => {
              revealSettingsSection(AI_SECTION)
            }}
          >
            {t.chatView.bottom.changeAi}
          </DropdownMenu.Item>
        </DropdownMenu.Content>
      </DropdownMenu.Portal>
    </DropdownMenu.Root>
  )
}

const ModeMenu = ({
  chat,
  onError
}: {
  chat: ChatSession
  onError: (text: string | null) => void
}): React.JSX.Element => {
  const t = useT()
  const mode = chat.permissionMode
  const risky = mode === 'all'
  const label = t.tools.mode[mode].label

  const choose = (next: ChatPermissionMode): void => {
    if (next === mode) return
    onError(null)
    // 화면을 먼저 옮기고 저장이 실패하면 되돌린다 — 누른 값이 안 붙으면 단추가 고장 난 것처럼 보인다
    chat.setPermissionMode(next)
    Promise.resolve()
      // 설정의 채팅 묶음(chat-defaults-section)과 같은 길 — 이 칸의 값만 보낸다
      .then(() => window.api.setChatDefaults({ permissionMode: next }))
      .then(announceChatDefaults)
      .catch(() => {
        chat.setPermissionMode(mode)
        onError(getT().chatView.bottom.modeSaveFailed)
      })
  }

  return (
    <DropdownMenu.Root>
      <DropdownMenu.Trigger asChild>
        <button
          type="button"
          data-testid="chat-mode"
          data-risky={risky}
          aria-label={t.chatView.bottom.mode(label)}
          title={t.tools.mode[mode].hint}
          className={cn(
            TRIGGER,
            'shrink-0',
            risky
              ? 'font-medium text-warning-foreground hover:bg-accent'
              : 'text-muted-foreground hover:text-foreground'
          )}
        >
          {risky && <ShieldAlert aria-hidden className="size-3 shrink-0" />}
          <span>{label}</span>
        </button>
      </DropdownMenu.Trigger>
      <DropdownMenu.Portal>
        <DropdownMenu.Content align="end" side="top" sideOffset={6} className={MENU}>
          <DropdownMenu.Label className={LABEL}>{t.chatView.bottom.modeMenu}</DropdownMenu.Label>
          <DropdownMenu.RadioGroup
            value={mode}
            onValueChange={(value) => {
              const picked = CHAT_PERMISSION_MODES.find((m) => m === value)
              if (picked) choose(picked)
            }}
          >
            {CHAT_PERMISSION_MODES.map((m) => (
              <RadioRow
                key={m}
                value={m}
                data-testid={`chat-mode-${m}`}
                title={t.tools.mode[m].hint}
                className={m === 'all' ? 'text-warning-foreground' : undefined}
              >
                {m === 'all' && <ShieldAlert aria-hidden className="size-3.5 shrink-0" />}
                <span className="min-w-0 flex-1">{t.tools.mode[m].label}</span>
              </RadioRow>
            ))}
          </DropdownMenu.RadioGroup>
          <DropdownMenu.Separator className={SEPARATOR} />
          {/* 예전 한 줄은 누르면 설정의 채팅 묶음으로 갔다 — 그 길을 남긴다 */}
          <DropdownMenu.Item
            data-testid="chat-mode-settings"
            className={ITEM}
            onSelect={() => {
              revealSettingsSection(CHAT_SECTION)
            }}
          >
            {t.chatView.bottom.moreInSettings}
          </DropdownMenu.Item>
        </DropdownMenu.Content>
      </DropdownMenu.Portal>
    </DropdownMenu.Root>
  )
}

/** 대화가 이만큼(%) 넘게 차면 막대·고리 색이 바뀐다 */
const FILL_WARN = 75

/** 대화가 얼마나 찼나 — 숫자를 읽기 전에 눈으로 먼저 안다. 넘칠 때가 가까우면 색이 바뀐다 */
const Fill = ({ percent }: { percent: number }): React.JSX.Element => (
  <span aria-hidden className="bg-border block h-1 w-full overflow-hidden rounded-full">
    <span
      className={`block h-full rounded-full ${percent > FILL_WARN ? 'bg-changed' : 'bg-muted-foreground/50'}`}
      // 1% 도 보이게 — 빈 막대는 "모른다" 로 읽힌다
      style={{ width: `${Math.min(100, Math.max(6, percent))}%` }}
    />
  </span>
)

/** 사용량 칸의 이름 — usageParts 는 코드 값('5h'·'7d'·모델별 한도 이름)을 주고, 화면 문장은 여기서 사전으로 */
const limitLabel = (label: string): string => {
  const bottom = getT().chatView.bottom
  return label === '5h'
    ? bottom.limit5h
    : label === '7d'
      ? bottom.limit7d
      : bottom.limitScoped(label)
}

const RING_R = 6.5
const RING_LENGTH = 2 * Math.PI * RING_R

/** 작은 원 — 찬 만큼 호가 그려진다. 값을 모르면 호 없이 빈 원만(0% 로 그리지 않는다) */
const RingMark = ({ percent }: { percent: number | null }): React.JSX.Element => (
  <svg aria-hidden viewBox="0 0 16 16" className="size-4 shrink-0 -rotate-90">
    <circle cx="8" cy="8" r={RING_R} fill="none" strokeWidth="2" className="stroke-border" />
    {percent !== null && (
      <circle
        cx="8"
        cy="8"
        r={RING_R}
        fill="none"
        strokeWidth="2"
        strokeLinecap="round"
        strokeDasharray={`${(Math.min(100, Math.max(0, percent)) / 100) * RING_LENGTH} ${RING_LENGTH}`}
        className={percent > FILL_WARN ? 'stroke-changed' : 'stroke-muted-foreground'}
      />
    )}
  </svg>
)

/**
 * 사용량 고리 — 대화가 찬 정도를 작은 원으로. 올리거나 초점을 받으면 카드가 뜬다: 찬 정도 · 계정 사용량 · 다시 읽기 · 대화 줄이기.
 * 카드는 눌러서도 열린다(Enter) — 마우스를 올리는 것만으로는 키보드·터치가 대화 줄이기에 못 닿는다.
 * 보일 값이 하나도 없으면 고리를 그리지 않는다.
 */
export const ContextRing = ({
  chat,
  onCompactAsk
}: {
  chat: ChatSession
  onCompactAsk: (open: boolean) => void
}): React.JSX.Element | null => {
  const t = useT()
  const showMeters = useWorkbench((s) => s.uiPrefs.showChatMeters)
  const { engineKind } = useSetup()
  const { usage, messages, running, compacting } = chat
  const percent = usage?.contextPercent ?? null
  // 계정 여유는 claude 계정의 것이다 — claude 로 도는 동안에만 묻는다(codex 대화에는 남의 한도다)
  const { parts: account, reread, rereading } = useAccountParts(engineKind === 'claude', percent)

  const [open, setOpen] = useState(false)
  // 눌러서 연 것만 카드 안으로 초점을 옮긴다 — 올려서·초점으로 연 카드가 입력 중인 글쓰기 초점을 빼앗지 않게
  const takeFocus = useRef(false)
  /** 초점이 카드 안으로 옮겨 갔다 — 닫을 때만 고리로 되돌린다. 올려서 연 카드는 초점을 건드린 적이 없으니 돌려줄 것도 없다 */
  const focusedIn = useRef(false)
  /** 닫으며 초점이 고리로 돌아오는 중 — 그 초점이 카드를 다시 열면 Esc 로 닫을 수 없다 */
  const returning = useRef(false)
  const card = useRef<HTMLDivElement>(null)
  const timer = useRef<number | undefined>(undefined)
  const later = useCallback((next: boolean, delay: number): void => {
    window.clearTimeout(timer.current)
    timer.current = window.setTimeout(() => setOpen(next), delay)
  }, [])
  const hold = useCallback((): void => window.clearTimeout(timer.current), [])
  useEffect(() => () => window.clearTimeout(timer.current), [])

  const hasAnything = percent !== null || account.length > 0 || messages.length > 0
  if (!hasAnything) return null

  const label = percent === null ? t.chatView.bottom.ringOnly : t.chatView.bottom.ring(percent)
  return (
    <Popover.Root open={open} onOpenChange={setOpen}>
      <Popover.Trigger asChild>
        <button
          type="button"
          data-testid="chat-context-ring"
          data-percent={percent ?? undefined}
          aria-label={label}
          className={cn(
            TRIGGER,
            'shrink-0 text-muted-foreground tabular-nums hover:text-foreground'
          )}
          onPointerEnter={() => later(true, 120)}
          onPointerLeave={() => later(false, 160)}
          onFocus={() => {
            if (returning.current) {
              returning.current = false
              return
            }
            hold()
            setOpen(true)
          }}
          onClick={(e) => {
            // 열린 채 한 번 더 누르면 닫히는 기본 동작 대신 — 눌러서 열 때는 카드 안으로 초점이 간다
            e.preventDefault()
            hold()
            if (open) {
              // 이미 열려 있다(올려서·초점으로) — 카드 안 첫 단추로 초점을 옮긴다
              focusedIn.current = true
              card.current?.querySelector<HTMLElement>('button:not(:disabled)')?.focus()
              return
            }
            takeFocus.current = true
            setOpen(true)
          }}
        >
          <RingMark percent={percent} />
          {showMeters && percent !== null && <span>{percent}%</span>}
        </button>
      </Popover.Trigger>
      <Popover.Portal>
        <Popover.Content
          ref={card}
          aria-label={t.chatView.bottom.card}
          data-testid="chat-context-card"
          side="top"
          align="end"
          sideOffset={8}
          className="z-50 grid w-64 gap-3 rounded-md border border-hairline bg-elevated p-3 text-caption text-foreground shadow-overlay"
          onPointerEnter={hold}
          onPointerLeave={() => later(false, 160)}
          onOpenAutoFocus={(e) => {
            if (!takeFocus.current) e.preventDefault()
            else focusedIn.current = true
            takeFocus.current = false
          }}
          onCloseAutoFocus={(e) => {
            // 카드 안으로 초점을 옮긴 경우에만 고리로 되돌린다 — 그 밖에는 입력 중이던 자리를 가로채지 않는다
            if (!focusedIn.current) e.preventDefault()
            else returning.current = true
            focusedIn.current = false
          }}
        >
          {percent === null && (
            <p data-testid="chat-context-unknown" className="text-muted-foreground">
              {t.chatView.bottom.contextUnknown}
            </p>
          )}
          {percent !== null && (
            <div className="grid gap-1">
              <p className="text-muted-foreground">{t.chatView.bottom.contextTitle}</p>
              <p title={t.chatView.memoryHint} data-testid="chat-context-percent">
                {t.chatView.memory(percent)}
              </p>
              <Fill percent={percent} />
              {showMeters && usage?.model != null && (
                <p title={usage.model} className="truncate text-muted-foreground">
                  {t.chatView.bottom.modelNow(shortModel(usage.model))}
                </p>
              )}
            </div>
          )}
          {engineKind === 'claude' && (
            <div className="grid gap-1">
              <div className="flex items-center justify-between gap-2">
                <p className="text-muted-foreground" title={t.chatView.usageHint}>
                  {t.chatView.bottom.accountTitle}
                </p>
                {/* 여유는 대화와 무관하게 흐른다 — 턴이 끝나기를 기다리지 않고 지금 다시 볼 수 있다 */}
                <button
                  type="button"
                  aria-label={t.chatView.usageReread}
                  title={t.chatView.usageReread}
                  data-testid="account-usage-reread"
                  disabled={rereading}
                  onClick={reread}
                  className="focus-ring shrink-0 rounded-sm p-1 text-muted-foreground transition-colors hover:text-foreground disabled:opacity-50"
                >
                  <RotateCw className={`size-3 ${rereading ? 'animate-spin' : ''}`} aria-hidden />
                </button>
              </div>
              {account.map((part) => (
                <p key={part.label} className="tabular-nums" data-testid="account-usage-part">
                  {limitLabel(part.label)}{' '}
                  <span className={part.used >= HIGH_USED ? 'font-medium text-changed' : undefined}>
                    {part.used}%
                  </span>
                  {part.when !== null && ` · ${t.chatView.bottom.refills(part.when)}`}
                </p>
              ))}
            </div>
          )}
          {/* 길어진 뒤에야 찾을 수 있으면 늦다 — 카드에 늘 있고, 못 쓸 때는 잠근다 */}
          <button
            type="button"
            title={t.chatView.composer.compactHint}
            data-testid="chat-compact"
            disabled={running || compacting || messages.length === 0}
            onClick={() => {
              // 이어서 확인 대화상자가 초점을 가져간다 — 카드가 닫히며 고리로 되돌리지 않는다
              focusedIn.current = false
              setOpen(false)
              onCompactAsk(true)
            }}
            className="focus-ring flex h-8 items-center gap-1.5 rounded-sm px-2 text-callout text-foreground transition-colors hover:bg-accent disabled:opacity-40"
          >
            <FoldVertical className="size-3.5" aria-hidden />
            {t.chatView.composer.compact}
          </button>
        </Popover.Content>
      </Popover.Portal>
    </Popover.Root>
  )
}

/** 맨 아래 줄 오른쪽 단추들 — lazyPart 가 한 덩어리로 받는다 */
export const ChatBottomMenus = ({
  chat,
  onCompactAsk
}: {
  chat: ChatSession
  onCompactAsk: (open: boolean) => void
}): React.JSX.Element => {
  // 모델·묻는 방식을 못 바꿨을 때 — 단추 줄 아래 한 줄로 알린다
  const [error, setError] = useState<string | null>(null)
  return (
    <div className="flex min-w-0 flex-1 flex-col">
      <div className="flex min-w-0 items-center gap-1">
        <ModelMenu onError={setError} />
        <div className="ml-auto flex shrink-0 items-center gap-0.5">
          <ModeMenu chat={chat} onError={setError} />
          <ContextRing chat={chat} onCompactAsk={onCompactAsk} />
        </div>
      </div>
      {error !== null && (
        <p
          role="alert"
          data-testid="chat-bottom-error"
          className="w-full px-1.5 text-micro text-destructive"
        >
          {error}
        </p>
      )}
    </div>
  )
}
