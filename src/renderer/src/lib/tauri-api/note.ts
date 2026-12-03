// 노트 쓰기 어댑터 — 변경 카드 되돌리기·고친 곳 검토·고친 곳 하나 되돌리기·"바뀐 곳"(플랜 s17).
// Rust 는 막은 것·거절 이유를 종류로 주고, 화면 문장은 여기서 사전(noteRun.*)으로 만든다(Electron 판 main 이 내던 문장과 같은 키)
import type {
  AppApi,
  ChangeSet,
  ChangeSince,
  ChatMessage,
  DocChangesResult,
  HunkReview
} from '../../../../shared/ipc-contract'
import { changedMidway } from '../../../../shared/ipc-contract'
import {
  commands,
  type Blocked,
  type ChangeSet_Serialize as RustChangeSet,
  type ChangesUnavailable,
  type ChatMessage_Serialize as RustChatMessage,
  type HunkReview as RustHunkReview,
  type NoteRefusal
} from '../../../../shared/ipc/bindings'
import { getT } from '../i18n'
import { vaultErrorText } from './vault'

/** 변경 카드의 막은 것 한 줄 → 화면 문장 */
export const blockedText = (b: Blocked): string => {
  const t = getT().noteRun
  switch (b.kind) {
    case 'new-folder':
      return t.blocked.newFolder(b.rel)
    case 'new-file':
      return t.blocked.newFile(b.rel)
    case 'failed':
      return t.blocked.failed(b.rel)
    case 'restored':
      return t.blocked.restored(b.rel)
    case 'pending':
      return t.blocked.pending(b.rel)
    case 'denied':
      return t.blocked.denied(b.rel)
    case 'outside':
      return t.blocked.outside(b.path)
    case 'denied-try':
      return t.blocked.deniedTry(b.rel)
    case 'not-committed':
      return t.blocked.notCommitted
    case 'undo-not-committed':
      return t.blocked.undoNotCommitted
    case 'unchecked':
      return t.unchecked
    case 'undo-partial':
      return t.undoPartial
    // 옛 판 대화 파일이 문장으로 남긴 줄
    case 'legacy':
      return b.text
  }
}

/** 노트를 쓰지 않고 읽기만 한 이유 — Rust `ReadonlyReason`(채팅 알림 `readonly-*` 로 온다) */
export type ReadonlyReason =
  'generic' | 'wiki-busy' | 'note-busy' | 'stuck' | 'no-git' | 'read-failed' | 'save-failed'

/** 노트를 쓰지 않고 읽기만 한 이유 → 답 앞 알림 한 줄 */
export const readonlyText = (reason: ReadonlyReason): string => {
  const t = getT()
  switch (reason) {
    case 'generic':
      return t.noteRun.readOnly(t.vaultMain.readOnlyFolder)
    case 'wiki-busy':
      return t.noteRun.wikiBusy
    case 'note-busy':
      return t.noteRun.noteBusy
    case 'stuck':
      return t.noteRun.stuck
    case 'no-git':
      return t.noteRun.noGit
    case 'read-failed':
      return t.noteRun.readFailed
    case 'save-failed':
      return t.noteRun.saveFailed
  }
}

/** 되돌리기·고친 곳 검토가 안 된 이유 → 화면 문장 */
export const refusalText = (reason: NoteRefusal): string => {
  const t = getT().noteRun
  switch (reason) {
    case 'gone':
      return t.undoGone
    case 'busy':
      return t.undoBusy
    case 'pending':
      return t.undoPending
    case 'stuck':
      return t.undoStuck
    case 'failed':
      return t.undoFailed
    case 'done':
      return t.reviewDone
    case 'edited':
      return t.reviewEdited
    case 'no-base':
      return t.reviewNoBase
    case 'moved':
      return t.reviewMoved
  }
}

const unavailableText = (reason: ChangesUnavailable): string => {
  const t = getT().noteRun.changes
  switch (reason) {
    case 'not-found':
      return t.notFound
    case 'gone':
      return t.gone
    case 'failed':
      return t.failed
    case 'too-big':
      return t.tooBig
    case 'no-base-today':
      return t.noBaseToday
    case 'no-base-yesterday':
      return t.noBaseYesterday
    case 'changed-midway':
      return changedMidway()
  }
}

/** Rust 변경 카드 → 화면 모양(막은 것은 문장) */
export const toChangeSet = (c: RustChangeSet): ChangeSet => {
  const card: ChangeSet = {
    id: c.id,
    files: c.files.map((f) =>
      f.state == null ? { ...f, state: undefined } : { ...f, state: f.state }
    ),
    blocked: c.blocked.map(blockedText)
  }
  if (c.interrupted != null) card.interrupted = c.interrupted
  if (c.undone != null) card.undone = c.undone
  if (c.pruned != null) card.pruned = c.pruned
  return card
}

/** 저장된 대화의 말 — 변경 카드만 바꾼다 */
export const toChatMessage = (m: RustChatMessage): ChatMessage => {
  const message: ChatMessage = { role: m.role, text: m.text, refs: m.refs }
  if (m.thinking != null) message.thinking = m.thinking
  if (m.changes != null) message.changes = toChangeSet(m.changes)
  if (m.images != null) message.images = m.images
  return message
}

const toReview = (r: RustHunkReview): HunkReview =>
  r.status === 'ready' ? { hunks: r.hunks, hash: r.hash } : { unavailable: refusalText(r.reason) }

const toSince = (since: ChangeSince): Parameters<typeof commands.chatDocChanges>[1] =>
  typeof since === 'string' ? { kind: since } : { kind: 'change', id: since.change }

export const noteApi = {
  undoNoteChange: async (conversationId, changeId) => {
    try {
      const outcome = await commands.chatUndoChanges(conversationId, changeId)
      return outcome.status === 'done'
        ? { ok: true as const, changes: toChangeSet(outcome.changes) }
        : { ok: false as const, reason: refusalText(outcome.reason) }
    } catch (error) {
      return { ok: false as const, reason: vaultErrorText(error) }
    }
  },
  changeReview: async (conversationId, changeId, rel) => {
    try {
      return toReview(await commands.chatReviewChange(conversationId, changeId, rel))
    } catch (error) {
      return { unavailable: vaultErrorText(error) }
    }
  },
  rejectChangeHunk: async (conversationId, changeId, rel, index, hash) => {
    try {
      const outcome = await commands.chatRejectHunk(conversationId, changeId, rel, index, hash)
      return outcome.status === 'done'
        ? {
            ok: true as const,
            changes: toChangeSet(outcome.changes),
            review: toReview(outcome.review)
          }
        : { ok: false as const, reason: refusalText(outcome.reason) }
    } catch (error) {
      return { ok: false as const, reason: vaultErrorText(error) }
    }
  },
  docChanges: async (rel, since): Promise<DocChangesResult> => {
    try {
      const result = await commands.chatDocChanges(rel, toSince(since))
      return result.status === 'ready'
        ? { added: result.added, removed: result.removed, hash: result.hash }
        : { unavailable: unavailableText(result.reason) }
    } catch (error) {
      console.error('could not read changed ranges', rel, error)
      return { unavailable: getT().chatService.changesFailed }
    }
  }
} satisfies Pick<AppApi, 'undoNoteChange' | 'changeReview' | 'rejectChangeHunk' | 'docChanges'>
