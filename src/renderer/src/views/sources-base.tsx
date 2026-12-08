// `.base`(Bases) 미리보기 — 뷰마다 탭, 그 아래 표·카드·목록·칸반. 읽기 전용이다.
// 행은 앱이 보관함 md 의 frontmatter 로 다시 계산한 것이다(shared/bases/evaluate.ts). 그리지 못하는 보기(map 등)는
// 같은 행을 표로 보이고, 넘긴 설정·묶음 순서로 뺀 행이 있으면 그 사실을 한 줄씩 말한다 — 다른 앱으로 보내지 않는다.
import { Fragment, useEffect, useState } from 'react'
import type {
  BaseCardImage,
  BaseCell,
  BaseRow,
  BaseTable,
  BaseView
} from '../../../shared/bases/evaluate'
import { vaultUrl } from '../../../shared/vault-file-types'
import { OpenElsewhere } from '../components/open-elsewhere'
import { ErrorNote } from '../components/error-note'
import { toUserError, type UserError } from '../lib/user-error'
import { useWorkbench } from '../store/workbench'
import { cn } from '../lib/utils'
import { getT, useT } from '../lib/i18n'

/** 칸 하나 — 갈 곳이 있으면 눌러서 연다 */
const CellContent = ({ cell }: { cell: BaseCell }): React.JSX.Element => {
  const openFile = useWorkbench((s) => s.openFile)
  const target = cell.rel
  if (target === undefined) return <span className="wrap-anywhere">{cell.text}</span>
  return (
    <button
      type="button"
      className="focus-ring rounded-sm text-left text-primary-ink hover:underline"
      data-testid="base-row-open"
      title={target}
      onClick={() => openFile(target)}
    >
      {cell.text}
    </button>
  )
}

/** 카드 표지 — 보관함 그림·바깥 주소는 그림으로, 색은 칠한 칸으로 */
const Cover = ({
  image,
  fit,
  ratio
}: {
  image: BaseCardImage | undefined
  fit: 'cover' | 'contain'
  ratio: number | undefined
}): React.JSX.Element | null => {
  if (image === undefined) return null
  const style = { aspectRatio: ratio ?? 1 }
  if (image.kind === 'color')
    return (
      <div
        data-testid="base-card-cover"
        aria-hidden
        className="w-full rounded-t-md"
        style={{ ...style, backgroundColor: image.value }}
      />
    )
  return (
    <img
      data-testid="base-card-cover"
      alt=""
      loading="lazy"
      src={image.kind === 'vault' ? vaultUrl(image.value) : image.value}
      className={cn(
        'w-full rounded-t-md bg-muted',
        image.kind === 'url' || fit === 'cover' ? 'object-cover' : 'object-contain'
      )}
      style={style}
    />
  )
}

/** 카드 한 장 — 표지, 첫 칸은 제목, 나머지 칸은 이름: 값 */
const Card = ({ view, row }: { view: BaseView; row: BaseRow }): React.JSX.Element => {
  const [title, ...rest] = row.cells
  return (
    <li
      data-testid="base-card"
      className="flex flex-col overflow-hidden rounded-md border border-hairline bg-background"
    >
      <Cover image={row.image} fit={view.cards?.fit ?? 'cover'} ratio={view.cards?.ratio} />
      <div className="flex flex-col gap-1 p-3 text-callout">
        {title && (
          <div className="font-medium">
            <CellContent cell={title} />
          </div>
        )}
        {rest.map((cell, index) =>
          cell.text === '' ? null : (
            <div key={`${view.columns[index + 1]?.key ?? ''}:${index}`} className="text-caption">
              <span className="text-muted-foreground">{view.columns[index + 1]?.label}</span>{' '}
              <CellContent cell={cell} />
            </div>
          )
        )}
      </div>
    </li>
  )
}

const CardGrid = ({ view, rows }: { view: BaseView; rows: BaseRow[] }): React.JSX.Element => (
  <ul
    className="grid gap-3"
    style={{
      gridTemplateColumns: `repeat(auto-fill, minmax(${view.cards?.size ?? 200}px, 1fr))`
    }}
  >
    {rows.map((row, at) => (
      <Card key={`${row.rel}:${at}`} view={view} row={row} />
    ))}
  </ul>
)

/** 칸반 — groupBy 묶음마다 세로 칸, 그 안에 카드. 묶음은 계산이 세운 순서 그대로다 */
const Kanban = ({ view }: { view: BaseView }): React.JSX.Element => {
  const t = useT()
  const columns: { group: string; rows: BaseRow[] }[] = []
  for (const row of view.rows) {
    const group = row.group ?? ''
    const last = columns.at(-1)
    if (last && last.group === group) last.rows.push(row)
    else columns.push({ group, rows: [row] })
  }
  return (
    <div className="flex gap-3 overflow-x-auto px-4 pb-4" data-testid="base-kanban">
      {columns.map((column, at) => (
        <section
          key={`${column.group}:${at}`}
          data-testid="base-kanban-column"
          className="flex w-64 shrink-0 flex-col gap-2 rounded-md bg-accent/40 p-2"
        >
          <h3 className="px-1 text-caption text-muted-foreground">
            {column.group === '' ? t.sourceView.base.noGroup : column.group} · {column.rows.length}
          </h3>
          <ul className="flex flex-col gap-2">
            {column.rows.map((row, index) => (
              <Card key={`${row.rel}:${index}`} view={view} row={row} />
            ))}
          </ul>
        </section>
      ))}
    </div>
  )
}

/** 목록 — 첫 칸이 줄 머리, 나머지 칸은 뒤에 이어 붙인다 */
const List = ({ view }: { view: BaseView }): React.JSX.Element => (
  <ul className="flex flex-col gap-1 px-4 pb-4 text-callout" data-testid="base-list">
    {view.rows.map((row, at) => {
      const [head, ...rest] = row.cells
      const tail = rest.filter((cell) => cell.text !== '')
      return (
        <li key={`${row.rel}:${at}`} data-testid="base-list-item" className="list-disc ml-5">
          {head && <CellContent cell={head} />}
          {tail.map((cell, index) => (
            <Fragment key={index}>
              <span className="text-muted-foreground"> · </span>
              <CellContent cell={cell} />
            </Fragment>
          ))}
        </li>
      )
    })}
  </ul>
)

const TableView = ({ view }: { view: BaseView }): React.JSX.Element => {
  const t = useT()
  return (
    <table className="w-full border-collapse text-callout" data-testid="base-table">
      <thead>
        <tr className="border-b border-hairline text-left">
          {view.columns.map((column) => (
            <th key={column.key} className="px-4 py-2 font-normal text-muted-foreground">
              {column.label}
            </th>
          ))}
        </tr>
      </thead>
      <tbody>
        {view.rows.map((row, at) => (
          <Fragment key={`${row.rel}:${at}`}>
            {row.group !== undefined && row.group !== view.rows[at - 1]?.group && (
              <tr className="border-b border-hairline">
                <th
                  colSpan={view.columns.length}
                  scope="colgroup"
                  data-testid="base-group"
                  className="bg-accent/40 px-4 py-1 text-left text-caption font-normal text-muted-foreground"
                >
                  {row.group === '' ? t.sourceView.base.noGroup : row.group}
                </th>
              </tr>
            )}
            <tr className="border-b border-hairline last:border-0">
              {row.cells.map((cell, index) => (
                <td
                  key={`${view.columns[index]?.key ?? ''}:${index}`}
                  className="px-4 py-2 align-top"
                >
                  <CellContent cell={cell} />
                </td>
              ))}
            </tr>
          </Fragment>
        ))}
      </tbody>
    </table>
  )
}

const ViewBodyOf = ({ view }: { view: BaseView }): React.JSX.Element => {
  if (view.type === 'cards')
    return (
      <div className="px-4 pb-4" data-testid="base-cards">
        <CardGrid view={view} rows={view.rows} />
      </div>
    )
  if (view.type === 'list') return <List view={view} />
  if (view.type === 'kanban') return <Kanban view={view} />
  return <TableView view={view} />
}

/** 그린 것이 원래 설정과 다른 점 — 표로 대신 보인 보기·넘긴 설정·묶음 순서로 뺀 행 */
const Notes = ({ view }: { view: BaseView }): React.JSX.Element | null => {
  const t = useT()
  const lines: { id: string; text: string }[] = []
  if (view.asTable !== undefined)
    lines.push({ id: 'base-as-table', text: t.sourceView.base.asTable(view.asTable) })
  if (view.ignored && view.ignored.length > 0)
    lines.push({ id: 'base-ignored', text: t.sourceView.base.ignored(view.ignored.join(', ')) })
  if (view.hidden !== undefined)
    lines.push({ id: 'base-hidden', text: t.sourceView.base.hidden(view.hidden) })
  if (lines.length === 0) return null
  return (
    <div className="px-4 pt-3 text-caption text-muted-foreground">
      {lines.map((line) => (
        <p key={line.id} data-testid={line.id}>
          {line.text}
        </p>
      ))}
    </div>
  )
}

export const BasePreview = ({ rel }: { rel: string }): React.JSX.Element => {
  const t = useT()
  const [table, setTable] = useState<BaseTable | null>(null)
  const [error, setError] = useState<UserError | null>(null)
  const [at, setAt] = useState(0)

  // 부르는 쪽이 `key={rel}` 로 준다 — 파일이 바뀌면 통째로 새로 시작한다(빈 표를 지울 필요가 없다)
  useEffect(() => {
    let cancelled = false
    void window.api
      .readBase(rel)
      .then((result) => {
        if (!cancelled) setTable(result)
      })
      .catch((err: unknown) => {
        if (!cancelled) setError(toUserError(err, getT().sourceView.base.failed))
      })
    return () => {
      cancelled = true
    }
  }, [rel])

  if (error) return <ErrorNote error={error} className="p-4" />
  if (table === null)
    return <p className="p-4 text-caption text-muted-foreground">{t.preview.loading}</p>

  const view = table.views[at]

  return (
    <div className="flex min-h-0 flex-col" data-testid="sources-base">
      <div className="flex flex-wrap items-center gap-2 border-b border-hairline px-4 py-2">
        {table.views.map((one, index) => (
          <button
            key={`${one.name}:${index}`}
            type="button"
            data-testid="base-view-tab"
            aria-selected={index === at}
            onClick={() => setAt(index)}
            className={cn(
              'focus-ring rounded-sm px-2 py-0.5 text-callout',
              index === at ? 'bg-accent text-foreground' : 'text-muted-foreground hover:text-label'
            )}
          >
            {one.name}
          </button>
        ))}
        <span className="flex-1" />
        <OpenElsewhere rel={rel} />
      </div>

      {table.error && <p className="px-4 py-3 text-callout text-muted-foreground">{table.error}</p>}
      {table.truncated && (
        <p className="px-4 py-2 text-caption text-muted-foreground" data-testid="base-truncated">
          {t.sourceView.base.truncated(table.truncated.total, table.truncated.seen)}
        </p>
      )}

      {view && view.unsupported !== undefined && (
        <p className="px-4 py-3 text-callout text-muted-foreground" data-testid="base-unsupported">
          {view.unsupported}
        </p>
      )}

      {view && view.unsupported === undefined && (
        <div className="scrollbar-thin min-h-0 overflow-auto">
          <Notes view={view} />
          <p className="px-4 pt-3 pb-2 text-caption text-muted-foreground" data-testid="base-count">
            {t.sourceView.base.count(view.rows.length)}
          </p>
          <ViewBodyOf view={view} />
          {view.rows.length === 0 && (
            <p className="px-4 py-3 text-callout text-muted-foreground">
              {t.sourceView.base.empty}
            </p>
          )}
        </div>
      )}
    </div>
  )
}
