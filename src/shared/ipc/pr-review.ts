// PR 리뷰 보기 — 팀 저장소의 열린 확인 요청(PR)과 한 요청의 바뀐 줄을 앱 GitHub 로그인으로 읽는다(Tauri 판 새 기능).
// 채널이 없다: Electron 판 preload 는 "이 판에서는 못 본다" 로 답한다. 모양은 Rust doki-github review.rs 와 같다.

export interface PrSummary {
  number: number
  title: string
  author: string
  head: string
  base: string
  url: string
  updatedAt: string
  draft: boolean
}

export type PrLineKind = 'add' | 'del' | 'context' | 'note'

export interface PrDiffLine {
  kind: PrLineKind
  old: number | null
  new: number | null
  text: string
}

export interface PrHunk {
  header: string
  lines: PrDiffLine[]
}

export interface PrFile {
  /** 저장소 안 경로 — 보여 주기만 한다(로컬 파일로 열지 않는다) */
  path: string
  previousPath: string | null
  status: 'added' | 'modified' | 'removed' | 'renamed'
  additions: number
  deletions: number
  /** shown = 다 실음 · cut = 상한에서 자름 · too-large = GitHub 이 줄을 주지 않음 */
  patch: 'shown' | 'cut' | 'too-large'
  hunks: PrHunk[]
}

export interface PrFiles {
  pull: PrSummary
  files: PrFile[]
  changedFiles: number
  truncated: boolean
}

/** 못 읽었으면 화면 문장(reason) — needLogin 이면 GitHub 로그인이 먼저다 */
export type PrRefused = { ok: false; reason: string; needLogin: boolean }
export type PrReviewList = { ok: true; repo: string; pulls: PrSummary[] } | PrRefused
export type PrReviewFiles = { ok: true; files: PrFiles } | PrRefused

export interface AppApiPrReview {
  listPullRequests(): Promise<PrReviewList>
  pullRequestFiles(number: number): Promise<PrReviewFiles>
}
