// 화면에 오류를 내는 단일 통로. 어댑터가 던진 Error·Rust 명령이 거절한 CommandError({code, detail}) 에는
// 사용자가 할 일이 없는 문구(스택·errno·경로)가 섞여 있다. 여기서 "무엇이 안 됐나 + 무엇을 하나"
// 한 문장으로 바꾸고, 원문은 접어 둔 채 들고 간다 — 원문을 지우면 사용자가 도움을 청할 때 줄 게 없다.

import {
  classifyEngineFailure,
  describeEngineFailure,
  DETAIL_MARK
} from '../../../shared/engine-failure'
import { noteEngineFailure } from './engine-limit'
import { getLanguage, getT } from './i18n'

const LEADING_ERROR = /^Error:\s*/
const HANGUL = /[\u{AC00}-\u{D7A3}]/u

/** 원문이 화면 언어로 쓰였나 — 한국어 화면에 영어 OS·Rust 원문을 붙이면 사용자는 읽지 못한다 */
const inScreenLanguage = (text: string): boolean => HANGUL.test(text) === (getLanguage() === 'ko')

export interface UserError {
  /** 사용자가 읽을 한 문장 */
  text: string
  /** "자세히" 뒤에 둘 원문. 문장과 같으면 null */
  detail: string | null
}

/** 어댑터가 감싸지 않고 넘긴 Rust 명령 거절 — `{ code, detail }`(src-tauri error.rs) */
const commandError = (error: unknown): { code: string; detail: string } | null => {
  if (typeof error !== 'object' || error === null || error instanceof Error) return null
  const { code, detail } = error as { code?: unknown; detail?: unknown }
  if (typeof code !== 'string') return null
  return { code, detail: typeof detail === 'string' ? detail : '' }
}

const raw = (error: unknown): string => {
  const text = error instanceof Error ? error.message : String(error)
  return text.replace(LEADING_ERROR, '').trim()
}

/**
 * 거절의 원문만 — 결과(`{ ok: false, reason }`)에 담아 두고 문장은 그리는 쪽이 toUserError 로 한 번만 만든다.
 * 여기서 문장을 만들어 담으면 그리는 쪽이 한 번 더 감싸 "못 했다 — 못 했다 — …" 가 된다
 */
export const errorDetail = (error: unknown): string => {
  const rejected = commandError(error)
  return rejected ? rejected.detail.trim() || rejected.code : raw(error)
}

/**
 * main 이 칸막이(DETAIL_MARK)로 "사용자 문장 + 원문" 을 실어 보낸 것 — 앞은 그대로 쓰고 뒤는 접는다.
 * 칸막이가 없으면 아무 일도 하지 않는다: 줄바꿈으로 가르면 스택의 첫 줄이 문장으로 오해된다.
 */
const split = (detail: string): { text: string; detail: string | null } | null => {
  const at = detail.indexOf(DETAIL_MARK)
  if (at === -1) return null
  const head = detail.slice(0, at).trim()
  const rest = detail.slice(at + DETAIL_MARK.length).trim()
  if (head === '') return null
  return { text: head, detail: rest === head ? null : rest || null }
}

/** 원문에서 알아볼 수 있는 원인 → 사용자가 할 일. 못 알아보면 null */
const cause = (detail: string): string | null => {
  // AI 실패(한도·너무 긴 내용·혼잡)는 판정이 한 곳에 있다 — 파일 오류보다 먼저 본다
  const kind = classifyEngineFailure(detail)
  if (kind !== 'unknown' && kind !== 'offline') return describeEngineFailure(detail)
  if (/ENOENT|no such file or directory/i.test(detail)) {
    return getT().errors.notFound
  }
  if (/EACCES|EPERM|permission denied|operation not permitted/i.test(detail)) {
    return getT().errors.noPermission
  }
  if (/ENOSPC|no space left/i.test(detail)) return getT().errors.diskFull
  if (/EBUSY|resource busy|locked/i.test(detail)) {
    return getT().errors.busy
  }
  if (/ENOTFOUND|ECONNREFUSED|ETIMEDOUT|network|fetch failed/i.test(detail)) {
    return getT().errors.offline
  }
  return null
}

const build = (error: unknown, what: string, foldForeign: boolean): UserError => {
  // Rust 원문(영어 경로·OS 오류)은 문장에 붙이지 않는다 — 문장은 호출부, 원문은 "자세히"
  const rejected = commandError(error)
  if (rejected) {
    const folded = rejected.detail.trim() || rejected.code
    noteEngineFailure(folded)
    const known = cause(folded)
    return { text: known ? `${what} — ${known}` : what, detail: folded }
  }
  const detail = raw(error)
  // 한도는 화면 하나의 사건이 아니라 계정의 상태다 — 지나가는 길에 앱이 기억해 둔다
  noteEngineFailure(detail)
  const layered = split(detail)
  if (layered) return layered
  const known = cause(detail)
  if (known) return { text: `${what} — ${known}`, detail: detail || null }
  // 이미 사용자 말로 쓴 짧은 문구면 그게 가장 정확하다
  if (
    detail &&
    detail.length <= 80 &&
    !/[{}]|\bat \w+ \(/.test(detail) &&
    (!foldForeign || inScreenLanguage(detail))
  ) {
    return { text: `${what} — ${detail}`, detail: null }
  }
  return { text: what, detail: detail || null }
}

/** 어댑터가 칸막이로 "문장 + 원문" 을 실어 보낸 문구 — 앞은 문장, 뒤는 접는다. 칸막이가 없으면 통째로 문장이다 */
export const fromMessage = (message: string): UserError =>
  split(message) ?? { text: message, detail: null }

/**
 * `what` 은 안 된 일을 사용자 말로 적은 것("승인 목록을 읽지 못했다").
 * 아는 원인이면 할 일을 덧붙이고, 모르면 원문을 접어 둔 채 `what` 만 보여 준다.
 * 화면 언어가 아닌 짧은 원문도 접는다 — 그리는 쪽은 detail 을 "자세히"(ErrorNote)로 보인다.
 */
export const toUserError = (error: unknown, what: string): UserError => build(error, what, true)

/**
 * 문장 한 줄만 그리는 자리용 — 원문을 접어 둘 곳이 없으니 짧은 원문은 언어와 상관없이 문장 뒤에 붙인다.
 * 원문을 지우면 사용자가 도움을 청할 때 줄 게 없다
 */
export const errorLine = (error: unknown, what: string): string => build(error, what, false).text
