// 입력칸과 그 위 알림들 — 질문 초안·첨부·압축 확인. 상태는 컨테이너가 들고 props 로만 받는다.
import { useRef, type RefObject } from 'react'
import { ArrowUp, AtSign, Info, Square, X } from 'lucide-react'
import { Button } from '../../components/ui/button'
import { ErrorNote } from '../../components/error-note'
import { lazyPart, type PartFailure } from '../../components/lazy-part'
import { RetryPartButton } from '../../components/retry-part-button'
import { cn } from '../../lib/utils'
import { imageFiles } from '../../lib/chat-images'
import { ImageZoom } from './image-zoom'
import type { ChatSession } from './use-chat-session'
import { ChatBottomLine } from './chat-bottom-line'
import type { useComposerAssist } from './composer-assist'
import {
  AlertDialog,
  AlertDialogAction,
  AlertDialogCancel,
  AlertDialogContent,
  AlertDialogDescription,
  AlertDialogFooter,
  AlertDialogTitle
} from '../../components/ui/alert-dialog'
import { useT } from '../../lib/i18n'
import { DROP_ZONE_ATTR, useDropPaths } from '../../lib/drop-paths'
import type { LaunchItem } from '../../../../shared/ipc-contract'

// "+" 메뉴 몸통은 눌러야 뜬다 — 첫 화면 밖에서 받는다(받는 동안은 빈 자리, 못 받으면 다시 불러오기 단추)
const Nothing = (): null => null
export const ChatAttachMenu = lazyPart<{
  onPickFiles: () => void
  onPickImages: (files: File[]) => void
  onQuickCommand: () => void
}>(
  () => import('./chat-attach-menu').then((m) => m.ChatAttachMenu),
  Nothing,
  // 못 받으면 말없이 사라지지 않게 — 그 자리에 다시 불러오기 단추
  ({ onRetry }: PartFailure) => (
    <RetryPartButton onRetry={onRetry} className="size-8 rounded-full" />
  )
)

/**
 * 압축 미리보기 — 요약 대상(지금까지 주고받은 것)과 되돌릴 수 없는 이유를 확정 전에 보인다.
 * 요약문 자체는 엔진이 돌 때 만들므로 개수 미리보기까지만 둔다.
 */
const CompactPreview = ({
  messages
}: {
  messages: ChatSession['messages']
}): React.JSX.Element | null => {
  const t = useT()
  if (messages.length === 0) return null
  const asked = messages.filter((m) => m.role === 'user').length
  const answered = messages.length - asked
  return (
    <p data-testid="chat-compact-preview" className="text-caption text-muted-foreground">
      {t.chatView.composer.compactPreview(messages.length, asked, answered)}
    </p>
  )
}

export const ChatComposer = ({
  chat,
  assist,
  heavy,
  newConversation,
  pastedUrl,
  onAddUrl,
  onDismissUrl,
  onPasteUrl,
  clipNote,
  onRequestIngest,
  dragOver,
  onDragOver,
  onDropPaths,
  onPickFiles,
  inputRef,
  compactAsk,
  onCompactAsk,
  launchOffer,
  onLaunch
}: {
  chat: ChatSession
  assist: ReturnType<typeof useComposerAssist>
  heavy: boolean
  newConversation: () => void
  pastedUrl: string | null
  onAddUrl: (url: string) => void
  onDismissUrl: () => void
  onPasteUrl: (url: string | null) => void
  clipNote: { text: string; ok: boolean } | null
  onRequestIngest: () => void
  dragOver: boolean
  onDragOver: (over: boolean) => void
  onDropPaths: (paths: string[]) => void
  onPickFiles: () => void
  inputRef: RefObject<HTMLTextAreaElement | null>
  compactAsk: boolean
  onCompactAsk: (open: boolean) => void
  /** 입력이 보관함이 선언한 도구를 여는 말이면 그 도구 — 단추로 AI 없이 연다 */
  launchOffer: LaunchItem | null
  onLaunch: (item: LaunchItem) => void
}): React.JSX.Element => {
  const t = useT()
  const { running } = chat
  // 창에 놓인 파일은 Tauri 놓기 이벤트가 경로로 건넨다 — DOM 놓기는 강조만 끈다
  const dropZone = useRef<HTMLDivElement>(null)
  useDropPaths(dropZone, onDropPaths)

  // 입력칸의 커서 자리에 `@` 를 넣어 문서 고르기를 연다 — 앞이 글자면 메일 주소로 읽히니 띄어쓰기를 먼저 둔다
  const insertAt = (): void => {
    const el = inputRef.current
    const at = el?.selectionStart ?? chat.draft.length
    const before = chat.draft.slice(0, at)
    const lead = before === '' || /\s$/.test(before) ? '' : ' '
    chat.setDraft(`${before}${lead}@${chat.draft.slice(at)}`)
    const caret = before.length + lead.length + 1
    requestAnimationFrame(() => {
      const input = inputRef.current
      if (!input) return
      input.focus()
      input.setSelectionRange(caret, caret)
      assist.trackCaret()
    })
  }
  // `/` 명령은 질문 전체다(`/이름 …`) — 입력칸이 비었을 때만 `/` 를 넣어 목록을 연다
  const quickCommand = (): void => {
    if (chat.draft.trim() !== '') {
      chat.notify(t.chatView.composer.quickCommandsBusy)
      inputRef.current?.focus()
      return
    }
    chat.setDraft('/')
    requestAnimationFrame(() => {
      const input = inputRef.current
      if (!input) return
      input.focus()
      input.setSelectionRange(1, 1)
      assist.trackCaret()
    })
  }
  return (
    <div className="shrink-0 px-3 pb-5">
      <div>
        {chat.notice && (
          <div
            role="status"
            data-testid="chat-notice"
            className="mb-2 flex items-start gap-2 rounded-lg border border-hairline bg-accent px-3 py-2 text-caption text-label"
          >
            <Info aria-hidden className="mt-0.5 size-3.5 shrink-0 text-muted-foreground" />
            <span className="min-w-0 flex-1">{chat.notice.text}</span>
            <button
              type="button"
              aria-label={t.chatView.composer.closeNotice}
              data-testid="chat-notice-close"
              onClick={chat.dismissNotice}
              className="focus-ring shrink-0 rounded text-muted-foreground hover:text-foreground"
            >
              <X className="size-3.5" aria-hidden />
            </button>
          </div>
        )}
        {heavy && !running && (
          <div
            data-testid="chat-too-long"
            className="mb-2 flex flex-wrap items-center gap-2 rounded-lg border border-hairline px-3 py-2 text-caption text-muted-foreground"
          >
            <span className="min-w-0 flex-1">{t.chatView.composer.tooLong}</span>
            <Button
              variant="outline"
              size="sm"
              className="h-6 px-1.5 text-caption"
              data-testid="chat-new-from-long"
              onClick={newConversation}
            >
              {t.chatView.newConversation}
            </Button>
            {/* 압축은 맨 아래 사용량 고리 카드에 늘 있다 — 알림에 같은 단추를 하나 더 두지 않는다 */}
          </div>
        )}
        {pastedUrl && chat.draft.includes(pastedUrl) && (
          <div
            data-testid="chat-url-offer"
            className="mb-2 flex flex-wrap items-center gap-2 text-caption text-label"
          >
            <span className="min-w-0 flex-1">{t.chatView.composer.urlOffer}</span>
            <Button
              variant="outline"
              size="sm"
              className="h-6 px-1.5 text-caption"
              data-testid="chat-url-clip"
              onClick={() => void onAddUrl(pastedUrl)}
            >
              {t.chatView.composer.urlClip}
            </Button>
            <Button
              variant="ghost"
              size="sm"
              className="h-6 px-1.5 text-caption text-muted-foreground"
              onClick={onDismissUrl}
            >
              {t.chatView.composer.urlAsk}
            </Button>
          </div>
        )}
        {launchOffer && !running && (
          <div
            data-testid="launch-offer"
            className="mb-2 flex flex-wrap items-center gap-2 text-caption text-label"
          >
            <span className="min-w-0 flex-1">{t.launch.offer(launchOffer.title)}</span>
            <Button
              variant="outline"
              size="sm"
              className="h-6 px-1.5 text-caption"
              data-testid="launch-offer-open"
              aria-label={t.launch.openLabel(launchOffer.title)}
              onClick={() => onLaunch(launchOffer)}
            >
              {t.launch.open}
            </Button>
          </div>
        )}
        {clipNote && (
          <div
            role="status"
            data-testid="chat-clip-note"
            className={cn(
              'mb-2 flex flex-wrap items-center gap-2 text-caption',
              clipNote.ok ? 'text-primary-ink' : 'text-muted-foreground'
            )}
          >
            <span className="min-w-0 flex-1">{clipNote.text}</span>
            {clipNote.ok && (
              <Button
                variant="outline"
                size="sm"
                className="h-6 px-1.5 text-caption"
                data-testid="chat-clip-ingest"
                onClick={() => {
                  onRequestIngest()
                }}
              >
                {t.chatView.composer.ingest}
              </Button>
            )}
          </div>
        )}
        {chat.error && (
          <div className="mb-2 flex flex-wrap items-center gap-2">
            <ErrorNote error={chat.error} testId="chat-error" />
            {chat.retry && (
              <Button
                variant="outline"
                size="sm"
                className="h-7 px-2 text-caption"
                data-testid="chat-retry"
                onClick={chat.retry}
              >
                {t.chatView.composer.retry}
              </Button>
            )}
          </div>
        )}
        {assist.chips}
        <div
          onDragOver={(e) => {
            e.preventDefault()
            onDragOver(true)
          }}
          onDragLeave={() => onDragOver(false)}
          onDrop={(e) => {
            e.preventDefault()
            onDragOver(false)
          }}
          onMouseDown={(e) => {
            // 단추 줄의 빈 자리를 눌러도 입력칸에 초점이 간다 — 상자 전체가 입력칸처럼 군다
            const target = e.target as HTMLElement
            if (target.closest('button, textarea, input, [role="listbox"]')) return
            e.preventDefault()
            inputRef.current?.focus()
          }}
          ref={dropZone}
          {...{ [DROP_ZONE_ATTR]: '' }}
          data-testid="chat-composer"
          className={cn(
            'relative flex cursor-text flex-col gap-1 rounded-2xl border border-input-border bg-background p-1.5 shadow-raised transition-colors focus-within:border-focus-border',
            dragOver && 'border-dashed border-focus-border bg-accent'
          )}
        >
          {assist.menu}
          <span className="sr-only" aria-live="polite" data-testid="chat-assist-count">
            {assist.assistCount > 0 ? t.chatView.composer.assistCount(assist.assistCount) : ''}
          </span>
          {chat.images.length > 0 && (
            <div className="flex flex-wrap gap-2 px-1.5 pt-1.5" data-testid="chat-images">
              {chat.images.map((image, i) => (
                <div key={image.id} className="group/image relative">
                  <ImageZoom
                    src={image.url}
                    alt={t.chatView.images.pasted(i + 1)}
                    testId="chat-image-open"
                  >
                    <img
                      src={image.url}
                      alt=""
                      data-testid="chat-image"
                      className="size-16 rounded-lg border border-hairline object-cover"
                    />
                  </ImageZoom>
                  <button
                    type="button"
                    aria-label={t.chatView.images.remove(i + 1)}
                    data-testid="chat-image-remove"
                    onClick={() => chat.removeImage(image.id)}
                    className="focus-ring absolute -top-1.5 -right-1.5 inline-flex size-5 items-center justify-center rounded-full border border-hairline bg-elevated text-muted-foreground shadow-raised hover:text-foreground"
                  >
                    <X aria-hidden className="size-3" />
                  </button>
                </div>
              ))}
            </div>
          )}
          <textarea
            ref={inputRef}
            value={chat.draft}
            onChange={(e) => {
              chat.setDraft(e.target.value)
              assist.trackCaret()
            }}
            onPaste={(e) => {
              // 화면 캡처·복사한 그림은 질문에 붙인다 — 글로 붙여 넣을 것이 없으니 기본 동작은 막는다
              const pasted = imageFiles(e.clipboardData.files)
              if (pasted.length > 0) {
                e.preventDefault()
                chat.addImages(pasted)
                return
              }
              const text = e.clipboardData.getData('text/plain').trim()
              onPasteUrl(/^https?:\/\/\S+$/.test(text) ? text : null)
            }}
            onKeyDown={assist.onKeyDown}
            onSelect={assist.trackCaret}
            // 답하는 중 Enter 는 멈추기(■와 같음) — 다음 질문은 써 두고 멈춘 뒤 한 번 더 누르면 보낸다.
            // 승인 카드가 떠 있으면 AI 가 아니라 사람 차례다 — 카드를 가리킨다
            placeholder={
              chat.pendingPermission
                ? t.chatView.composer.placeholderWaiting
                : running
                  ? t.chatView.composer.placeholderRunning
                  : t.chatView.composer.placeholder
            }
            rows={1}
            enterKeyHint="send"
            aria-label={t.chatView.composer.input}
            // 고르기 목록은 controls·activedescendant 로 잇고, 아래 알림 자리가 목록 개수와 화살표
            // 조작법을 말한다. textarea 에는 combobox 역할도 aria-expanded 도 허용되지 않는다(ARIA in HTML · axe aria-allowed-attr)
            aria-controls={assist.assistOpen ? 'chat-assist-list' : undefined}
            aria-activedescendant={assist.assistOpen ? assist.assistActiveId : undefined}
            className="field-sizing-content max-h-48 min-h-10 w-full resize-none bg-transparent px-2 py-1.5 text-body caret-primary outline-none placeholder:text-muted-foreground"
            data-testid="chat-input"
          />
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-0.5">
              {/* 문서 고르기 — 입력칸에 @ 를 넣어 기존 @ 고르기 목록을 연다 */}
              <Button
                variant="ghost"
                size="icon"
                className="size-8 rounded-full text-muted-foreground"
                aria-label={t.chatView.composer.pick}
                title={t.chatView.composer.pickHint}
                data-testid="chat-pick"
                onClick={insertAt}
              >
                <AtSign />
              </Button>
              <ChatAttachMenu
                onPickFiles={onPickFiles}
                onPickImages={chat.addImages}
                onQuickCommand={quickCommand}
              />
            </div>
            {running ? (
              <Button
                size="icon"
                className="size-8 rounded-full"
                aria-label={t.chatView.composer.stop}
                title={t.chatView.composer.stopHint}
                onClick={chat.stop}
                data-testid="chat-stop"
              >
                <Square className="!size-3 fill-current" />
              </Button>
            ) : (
              <Button
                size="icon"
                className="size-8 rounded-full"
                aria-label={t.chatView.composer.send}
                title={t.chatView.composer.sendHint}
                onClick={assist.submit}
                disabled={chat.draft.trim() === ''}
                data-testid="chat-ask"
              >
                <ArrowUp />
              </Button>
            )}
          </div>
        </div>
        {/* 입력 상자 밖 맨 아래 — 엔진·모델 · 묻는 방식 · 사용량 고리(카드에 계정 사용량·대화 줄이기)와 AI 연결 줄 */}
        <ChatBottomLine chat={chat} onCompactAsk={onCompactAsk} />
        <AlertDialog open={compactAsk} onOpenChange={(open) => !open && onCompactAsk(false)}>
          <AlertDialogContent data-testid="chat-compact-dialog">
            <AlertDialogTitle>{t.chatView.composer.compactTitle}</AlertDialogTitle>
            <AlertDialogDescription>{t.chatView.composer.compactDetail}</AlertDialogDescription>
            <CompactPreview messages={chat.messages} />
            <AlertDialogFooter>
              <AlertDialogCancel>{t.chatView.composer.keep}</AlertDialogCancel>
              <AlertDialogAction
                data-testid="chat-compact-confirm"
                onClick={() => {
                  onCompactAsk(false)
                  chat.compact()
                }}
              >
                {t.chatView.composer.compactConfirm}
              </AlertDialogAction>
            </AlertDialogFooter>
          </AlertDialogContent>
        </AlertDialog>
      </div>
    </div>
  )
}
