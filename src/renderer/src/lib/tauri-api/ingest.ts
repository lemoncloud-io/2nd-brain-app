// 위키화 도메인 어댑터 — 시작·취소·마지막 실행 기록·진행 이벤트·진행 표시(플랜 s13).
// Rust 는 실패를 종류로 주고, 화면 문장은 여기서 사전으로 만든다(Electron 판 main 이 내던 문장과 같은 키)
import type { AppApi, IngestOutcome } from '../../../../shared/ipc-contract'
import { APP_EVENTS } from './events'
import {
  commands,
  type EditLock,
  type EngineEvent as RustEngineEvent,
  type IngestFailure,
  type IngestStartOutcome
} from '../../../../shared/ipc/bindings'
import { getT } from '../i18n'
import { subscribe } from './core'
import { toEngineEvent } from './engine'
import { syncFailureText } from './sync'
import { vaultErrorText } from './vault'

export const busyText = (holder: EditLock): string => {
  const t = getT().vaultMain
  if (holder === 'ingest') return t.busyIngest
  if (holder === 'finalize') return t.busyFinalize
  return t.busyNote
}

/** 되감겼으면 `next`, 못 되감아 작업 브랜치가 남았으면 승인에서 정리하라는 말 */
const tail = (rewound: boolean, next: string): string =>
  rewound ? next : getT().ingestMain.stranded

/** 위키화가 안 된 이유 → 화면 문장 */
export const ingestFailureText = (f: IngestFailure): string => {
  const t = getT()
  const draft = t.engineMain.draft
  switch (f.kind) {
    case 'no-vault':
      return t.common.noVault
    case 'read-only-folder':
      return t.vaultMain.readOnlyFolder
    case 'busy':
      return busyText(f.holder)
    case 'cli':
      return vaultErrorText({ code: f.code, detail: f.detail })
    case 'no-default-branch':
      return t.mainErrors.noDefaultBranch
    case 'draft-pending':
      return t.mainErrors.draftPending(t.mainErrors.thenDraft)
    case 'team-pending':
      return t.mainErrors.teamPending(t.mainErrors.thenDraft)
    case 'nothing-queued':
      return draft.nothingQueued
    case 'save-before-failed':
      return t.ingestMain.saveBeforeFailed
    case 'prepare-stopped':
      return t.ingestMain.prepareStopped
    case 'wiki-moved':
      return draft.wikiMoved(f.defaultBranch)
    case 'not-collected':
      return draft.notCollected
    case 'no-pages':
      return draft.noPages
    case 'leftover':
      return draft.leftover(f.names.join(', '))
    case 'none-written':
      return `${t.ingestMain.noneWritten(f.count)}${tail(f.rewound, t.ingestMain.againTail)}`
    case 'all-overlap':
      return `${t.ingestMain.allOverlap}${tail(f.rewound, '')}`
    case 'error':
      return f.stranded ? `${f.detail}${t.ingestMain.stranded}` : f.detail
  }
}

/** Rust 결과 → AppApi 모양 — 취소·실패·위키화 전 팀 받기 실패는 옛 판처럼 문장 하나 */
export const toIngestOutcome = (o: IngestStartOutcome): IngestOutcome => {
  switch (o.status) {
    case 'succeeded':
      return { status: 'succeeded', branch: o.branch }
    case 'failed':
      return { status: 'failed', reason: ingestFailureText(o.reason) }
    case 'canceled': {
      const t = getT().ingestMain
      return { status: 'canceled', reason: `${t.canceled}${tail(o.rewound, t.canceledTail)}` }
    }
    case 'sync-needed':
      return { status: 'sync-needed', reason: syncFailureText(o.reason) }
  }
}

export const ingestApi = {
  startIngest: async (opts) =>
    toIngestOutcome(await commands.ingestStart(opts?.skipSync === true ? true : null)),
  cancelIngest: () => commands.ingestCancel(),
  // f64 는 바인딩에서 number | null(NaN 자리)이다 — 시각은 늘 있는 값이다
  getIngestQueue: async () =>
    (await commands.ingestQueue()).map((item) => ({ ...item, updatedAt: item.updatedAt ?? 0 })),
  onIngestEvent: (listener) =>
    subscribe<RustEngineEvent>(APP_EVENTS.ingestEvent, (e) => listener(toEngineEvent(e))),
  onActivityChanged: (listener) => subscribe<boolean>(APP_EVENTS.activityChanged, listener)
} satisfies Pick<
  AppApi,
  'startIngest' | 'cancelIngest' | 'getIngestQueue' | 'onIngestEvent' | 'onActivityChanged'
>
