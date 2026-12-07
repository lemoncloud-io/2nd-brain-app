// 지식 관리 "확인 요청" 구역(플랜 s23) — 팀 저장소의 열린 확인 요청 목록, 하나를 누르면 바뀐 파일과 줄.
// 로그인 전·이어지지 않은 보관함은 기다리지 않고 바로 까닭 한 줄. 파일이 많으면 앞의 OPEN_FILES 개만 펼친다.
import { useCallback, useEffect, useRef, useState } from 'react'
import type { PrFiles, PrReviewList } from '../../../../shared/ipc-contract'
import { GitPullRequest } from 'lucide-react'
import { Button } from '../../components/ui/button'
import { EmptyState, ViewBody, ViewHeader } from '../../components/layout/view'
import { useWorkbench } from '../../store/workbench'
import { fromMessage, toUserError, type UserError } from '../../lib/user-error'
import { ErrorNote } from '../../components/error-note'
import { getT, useT } from '../../lib/i18n'
import { DiffView } from './diff-view'
import { OPEN_FILES } from './diff-lines'

type Shown =
  | { kind: 'loading' }
  | { kind: 'error'; error: UserError; number: number }
  | { kind: 'files'; files: PrFiles }

export const PrReviewSection = (): React.JSX.Element => {
  const t = useT()
  const [list, setList] = useState<PrReviewList | null>(null)
  const [listError, setListError] = useState<UserError | null>(null)
  const [shown, setShown] = useState<Shown | null>(null)
  const showing = useWorkbench((s) => s.view === 'knowledge' && s.knowledgeSection === 'requests')
  // 늦게 온 옛 답이 새 답을 덮지 않게 — 목록과 파일은 따로 센다(목록으로 돌아가면 그 파일 답은 버린다)
  const listAsked = useRef(0)
  const fileAsked = useRef(0)

  // 답이 온 뒤에만 상태를 바꾼다 — 구역에 들어올 때(이펙트)도 부른다
  const refresh = useCallback((): void => {
    const ticket = ++listAsked.current
    window.api
      .listPullRequests()
      .then((next) => {
        if (ticket !== listAsked.current) return
        setList(next)
        setListError(null)
      })
      .catch((err: unknown) => {
        if (ticket === listAsked.current) setListError(toUserError(err, getT().prReview.failed))
      })
  }, [])

  useEffect(() => {
    if (showing) refresh()
  }, [showing, refresh])

  /** 새로 불러오기 — 지금 보던 것을 비우고 다시 읽는다 */
  const reload = (): void => {
    setList(null)
    setListError(null)
    fileAsked.current++
    setShown(null)
    refresh()
  }

  const back = (): void => {
    fileAsked.current++
    setShown(null)
  }

  const open = (number: number): void => {
    const ticket = ++fileAsked.current
    setShown({ kind: 'loading' })
    window.api
      .pullRequestFiles(number)
      .then((reply) => {
        if (ticket !== fileAsked.current) return
        setShown(
          reply.ok
            ? { kind: 'files', files: reply.files }
            : { kind: 'error', error: fromMessage(reply.reason), number }
        )
      })
      .catch((err: unknown) => {
        if (ticket === fileAsked.current)
          setShown({ kind: 'error', error: toUserError(err, getT().prReview.failed), number })
      })
  }

  // 머리·빈 상태는 다른 지식 관리 탭(점검·승인)과 같은 꼴이다 — 이 탭만 h2 머리라 화면 제목이 없었다(2026-12-07)
  return (
    <>
      <ViewHeader title={t.prReview.title} description={t.prReview.description}>
        <Button variant="outline" size="sm" onClick={reload} data-testid="pr-review-reload">
          {t.prReview.reload}
        </Button>
      </ViewHeader>
      <ViewBody>
        <div className="flex flex-col gap-4" data-testid="pr-review-section">
          {shown !== null ? (
            <div className="flex flex-col gap-3">
              <div>
                <Button variant="ghost" size="sm" onClick={back} data-testid="pr-review-back">
                  {t.prReview.back}
                </Button>
              </div>
              {shown.kind === 'loading' && (
                <p role="status" className="text-caption text-muted-foreground">
                  {t.prReview.loadingFiles}
                </p>
              )}
              {shown.kind === 'error' && (
                <ErrorNote
                  error={shown.error}
                  testId="pr-review-error"
                  action={{
                    label: t.prReview.reload,
                    testId: 'pr-review-retry',
                    onClick: () => open(shown.number)
                  }}
                />
              )}
              {shown.kind === 'files' && <PullView files={shown.files} />}
            </div>
          ) : listError !== null ? (
            <ErrorNote
              error={listError}
              testId="pr-review-error"
              action={{ label: t.prReview.reload, testId: 'pr-review-retry', onClick: reload }}
            />
          ) : list === null ? (
            <p
              role="status"
              className="text-caption text-muted-foreground"
              data-testid="pr-review-loading"
            >
              {t.prReview.loading}
            </p>
          ) : !list.ok ? (
            <p
              role="alert"
              className="text-caption text-muted-foreground"
              data-testid="pr-review-refused"
            >
              {list.needLogin ? t.prReview.login : list.reason}
            </p>
          ) : list.pulls.length === 0 ? (
            <div data-testid="pr-review-empty">
              <EmptyState
                icon={GitPullRequest}
                title={t.prReview.empty}
                description={t.prReview.emptyHint}
              />
            </div>
          ) : (
            <ul className="flex flex-col gap-2" data-testid="pr-review-list">
              {list.pulls.map((pull) => (
                <li key={pull.number}>
                  <button
                    type="button"
                    onClick={() => open(pull.number)}
                    data-testid={`pr-review-open-${pull.number}`}
                    className="focus-ring flex w-full flex-col items-start gap-0.5 rounded-md border border-hairline px-4 py-3 text-left hover:bg-accent"
                  >
                    <span className="font-medium">
                      #{pull.number} {pull.title}
                      {pull.draft && (
                        <span className="ml-2 text-caption text-muted-foreground">
                          {t.prReview.draft}
                        </span>
                      )}
                    </span>
                    <span className="text-caption text-muted-foreground">
                      {t.prReview.byline(pull.author, pull.head, pull.base)}
                    </span>
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>
      </ViewBody>
    </>
  )
}

const PullView = ({ files }: { files: PrFiles }): React.JSX.Element => {
  const t = useT()
  const { pull } = files
  return (
    <div className="flex flex-col gap-3" data-testid="pr-review-pull">
      <div>
        <h2 className="font-medium">
          #{pull.number} {pull.title}
        </h2>
        <p className="text-caption text-muted-foreground">
          {t.prReview.byline(pull.author, pull.head, pull.base)} ·{' '}
          {/* 앱 밖 브라우저로 여는 길(openExternal)이 아직 없다 — 주소를 글로 두어 복사해 연다 */}
          <span
            className="select-all font-mono"
            title={t.prReview.openOnGithub}
            data-testid="pr-review-url"
          >
            {pull.url}
          </span>
        </p>
        <p className="text-caption text-muted-foreground">
          {t.prReview.files(files.changedFiles || files.files.length)}
        </p>
      </div>
      {files.truncated && (
        <p className="text-caption text-muted-foreground" data-testid="pr-review-truncated">
          {t.prReview.truncated}
        </p>
      )}
      {files.files.map((file, at) => (
        <DiffView key={`${file.path}:${at}`} file={file} initiallyOpen={at < OPEN_FILES} />
      ))}
    </div>
  )
}
