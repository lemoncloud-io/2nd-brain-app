/**
 * `.base`(Bases) 파일을 보기마다 행으로 바꾼다 — 읽기 전용.
 * YAML 을 읽어 뷰마다 필터를 걸고 칸을 고르고 줄을 세운다. 보기 종류는 table·cards·list·kanban 을 그리고,
 * 그 밖(map 등)은 같은 행을 표로 낸다. 모르는 함수처럼 행을 바꿀 수 있는 것을 만나면 그 뷰를
 * `unsupported` 로 돌린다 — 조건을 빼고 센 행은 사람을 속인다. 행을 바꾸지 않는 모르는 보기 설정은 넘기고
 * `ignored` 로 알린다.
 * 문법 출처: obsidian.md/help/bases/syntax (2026-09-20 확인).
 */
import { parse as parseYaml } from 'yaml'
import { evaluateExpr, isLink, truthy, Unsupported, type BaseNote, type ExprContext } from './expr'
import { currentT } from '../i18n'

export type { BaseNote }

export interface BaseColumn {
  /** 식 그대로 — `file.name`·`status`·`formula.project` */
  key: string
  /** 사람이 볼 칸 이름 — `properties.<키>.displayName` 이 있으면 그것 */
  label: string
}

/** 칸 하나 — 글자와, 갈 곳이 있으면 그 문서의 경로 */
export interface BaseCell {
  text: string
  /** 눌러서 열 문서. 없으면 그냥 글자다 */
  rel?: string
}

/** 카드 표지 — 보관함 그림(경로·이름), 바깥 주소, 색(#rrggbb) */
export interface BaseCardImage {
  kind: 'vault' | 'url' | 'color'
  value: string
}

export interface BaseRow {
  rel: string
  /** 칸 순서대로 그린 값 */
  cells: BaseCell[]
  /** `groupBy` 로 묶였을 때 이 줄이 든 묶음 이름 */
  group?: string
  /** cards·kanban 보기의 표지 — `image` 설정이 가리키는 값 */
  image?: BaseCardImage
}

/** 이 앱이 그리는 보기 모양 */
export type BaseViewType = 'table' | 'cards' | 'list' | 'kanban'

export interface BaseView {
  name: string
  type: BaseViewType
  columns: BaseColumn[]
  rows: BaseRow[]
  /** 그리지 못하는 보기 종류(map 등) — 같은 행을 표로 냈다 */
  asTable?: string
  /** 카드 모양 — 너비(px)·표지 맞춤·표지 비율(너비/높이) */
  cards?: { size?: number; fit: 'cover' | 'contain'; ratio?: number }
  /** 행을 바꾸지 않아 넘긴 보기 설정 키 — 모르는 키, groupBy 없는 groupOrder, 읽지 못한 image */
  ignored?: string[]
  /** groupOrder 에 없는 묶음이라 뺀 행 수 */
  hidden?: number
  /** 계산 못 한 이유 — 있으면 행 대신 이것을 보여 준다 */
  unsupported?: string
}

export interface BaseTable {
  views: BaseView[]
  /** 파일 자체를 읽지 못했다 */
  error?: string
  /** 보관함이 너무 커서 앞에서부터 잘라 봤다 — 화면이 사실대로 말하려면 둘 다 필요하다 */
  truncated?: { seen: number; total: number }
}

type Filters = string | { and?: unknown[]; or?: unknown[]; not?: unknown[] }

/** and/or/not 트리를 판정한다 — 모르는 모양이면 Unsupported */
const matches = (filters: unknown, note: BaseNote, context: ExprContext): boolean => {
  if (filters === undefined || filters === null) return true
  if (typeof filters === 'string') return truthy(evaluateExpr(filters, note, context))
  if (Array.isArray(filters)) return filters.every((one) => matches(one, note, context))
  if (typeof filters !== 'object') throw new Unsupported(currentT().bases.filterShape)

  const node = filters as Filters & Record<string, unknown>
  const keys = Object.keys(node)
  const unknown = keys.filter((key) => key !== 'and' && key !== 'or' && key !== 'not')
  if (unknown.length > 0) throw new Unsupported(currentT().bases.unknownFilter(unknown.join(', ')))
  for (const key of keys) {
    const list = node[key]
    if (!Array.isArray(list)) throw new Unsupported(currentT().bases.needsList(key))
    if (key === 'and' && !list.every((one) => matches(one, note, context))) return false
    if (key === 'or' && !list.some((one) => matches(one, note, context))) return false
    if (key === 'not' && list.some((one) => matches(one, note, context))) return false
  }
  return true
}

/** 칸 하나를 사람이 읽을 글자로 — 배열은 쉼표, 위키링크는 글자만, 날짜는 날짜만 */
export const cellText = (value: unknown): string => {
  if (value === null || value === undefined) return ''
  if (value instanceof Date) return value.toISOString().slice(0, 10)
  if (isLink(value)) return value.text
  if (Array.isArray(value)) return value.map(cellText).join(', ')
  if (typeof value === 'object') return JSON.stringify(value)
  return String(value).replace(/\[\[([^[\]|]+)(?:\|([^[\]]+))?\]\]/g, (_m, target, alias) =>
    String(alias ?? target)
  )
}

/** `properties` 는 `next_action` 을 `note.next_action` 으로 적는다 — 둘 다 찾아 본다 */
const labelOf = (key: string, properties: Record<string, unknown>): string => {
  const config = properties[key] ?? properties[`note.${key}`]
  const display =
    config && typeof config === 'object' ? (config as { displayName?: unknown }).displayName : null
  if (typeof display === 'string' && display !== '') return display
  return key === 'file.name'
    ? currentT().bases.nameColumn
    : key.replace(/^(note|file|formula)\./, '')
}

/**
 * 표에서 `file.name` 칸은 확장자를 뺀 이름으로 보인다 — Obsidian 표와 같은 모양이다.
 * `link()` 이 만든 값과 `file.name` 은 갈 곳을 들고 있어 눌러서 열 수 있다.
 */
const cellOf = (key: string, note: BaseNote, context: ExprContext): BaseCell => {
  if (key === 'file.name') return { text: note.basename, rel: note.rel }
  const value = evaluateExpr(key, note, context)
  return isLink(value) ? { text: value.text, rel: value.rel } : { text: cellText(value) }
}

/**
 * 이 앱이 읽는 뷰 키. 행을 바꾸는 키(filters·sort·groupBy·groupOrder·limit)는 모두 안다 — Bases 문서
 * (obsidian.md/help/bases/syntax, 2026-12-08)에 적힌 보기 키 기준이고, 문서에 없는 키가 행을 바꾸는지는 확인하지 못했다 —
 * 그래서 이 밖의 키는 모양만 바꾸는 설정이라 넘기고 `ignored` 로 알린다.
 * `columnSize`·`rowHeight` 는 칸 너비·줄 높이라 알리지도 않는다(칸 너비를 한 번 끌면 파일에 적힌다).
 * 카드 키(image·imageFit·imageAspectRatio·cardSize)는 Bases 화면의 카드 설정 이름을 따랐다 — 원문으로는 확인하지 못했다
 */
const VIEW_KEYS = new Set([
  'type',
  'name',
  'order',
  'limit',
  'filters',
  'sort',
  'groupBy',
  'groupOrder',
  'columnSize',
  'rowHeight',
  'image',
  'imageFit',
  'imageAspectRatio',
  'cardSize'
])

const DRAWN: ReadonlySet<string> = new Set<BaseViewType>(['table', 'cards', 'list', 'kanban'])

const IMAGE_FILE = /\.(png|jpe?g|gif|webp|svg|avif|bmp)$/i

/** 카드 표지 값 → 그릴 것. 위키링크·마크다운 그림·경로는 보관함 그림, http(s) 는 바깥 주소, #색은 색 */
const imageOf = (value: unknown): BaseCardImage | undefined => {
  if (Array.isArray(value)) return imageOf(value[0])
  if (isLink(value)) return { kind: 'vault', value: value.rel }
  if (typeof value !== 'string') return undefined
  const text = value.trim()
  if (/^#[0-9a-f]{3,8}$/i.test(text)) return { kind: 'color', value: text }
  if (/^https?:\/\//i.test(text)) return { kind: 'url', value: text }
  const wiki = /^!?\[\[([^\]|#]+)/.exec(text)
  if (wiki) return { kind: 'vault', value: wiki[1]!.trim() }
  const markdown = /^!\[[^\]]*\]\(([^)\s]+)\)/.exec(text)
  if (markdown) {
    // 깨진 %(`a%zz.png`)는 decodeURI 가 던진다 — 표지 하나 때문에 표 전체가 사라지면 안 되니 원문 그대로 쓴다
    let target = markdown[1]!
    try {
      target = decodeURI(target)
    } catch {
      // 원문 그대로
    }
    return imageOf(target)
  }
  return IMAGE_FILE.test(text) ? { kind: 'vault', value: text } : undefined
}

/** 표지 식 하나를 못 풀어도 행은 그린다 — 꾸밈 설정 하나가 보기 전체를 지우면 안 된다 */
const coverOf = (key: string, note: BaseNote, context: ExprContext): BaseCardImage | undefined => {
  try {
    return imageOf(evaluateExpr(key, note, context))
  } catch (error) {
    if (error instanceof Unsupported) return undefined
    throw error
  }
}

const positive = (value: unknown): number | undefined =>
  typeof value === 'number' && Number.isFinite(value) && value > 0 ? value : undefined

/**
 * `groupOrder:` — 보일 묶음과 그 순서. 목록에 없는 묶음은 숨고, 빈 목록은 모두 숨기며, null 은 값이 없는 묶음이다
 * (obsidian.md/help/bases/syntax "only groups whose values are listed are shown, in that order", 2026-12-08 확인)
 */
const groupOrderOf = (raw: unknown): string[] | null => {
  if (raw === undefined || raw === null) return null
  if (!Array.isArray(raw)) throw new Unsupported(currentT().bases.needsList('groupOrder'))
  return raw.map((one) => (one === null ? '' : cellText(one)))
}

const asRecord = (value: unknown): Record<string, unknown> =>
  value && typeof value === 'object' && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {}

interface SortKey {
  property: string
  descending: boolean
}

/** `direction` 은 ASC·DESC 만 쓴다 — 다른 글자는 뜻을 모르니 뷰를 멈춘다 */
const directionOf = (value: unknown, where: string): boolean => {
  if (value === undefined || value === null) return false
  const text = String(value).toUpperCase()
  if (text === 'ASC') return false
  if (text === 'DESC') return true
  throw new Unsupported(currentT().bases.unknownDirection(where, String(value)))
}

/** `sort:` 를 읽는다 — `- property: x` + `direction` 만 안다 */
const sortKeysOf = (raw: unknown): SortKey[] => {
  if (raw === undefined || raw === null) return []
  if (!Array.isArray(raw)) throw new Unsupported(currentT().bases.needsList('sort'))
  return raw.map((one) => {
    if (typeof one === 'string') return { property: one, descending: false }
    const node = asRecord(one)
    const extra = Object.keys(node).filter((key) => key !== 'property' && key !== 'direction')
    if (extra.length > 0)
      throw new Unsupported(currentT().bases.unknownSetting('sort', extra.join(', ')))
    const property = node['property']
    if (typeof property !== 'string') throw new Unsupported(currentT().bases.needsProperty('sort'))
    return { property, descending: directionOf(node['direction'], 'sort') }
  })
}

/** `groupBy:` 를 읽는다 — 묶을 속성 하나 */
const groupKeyOf = (raw: unknown): SortKey | null => {
  if (raw === undefined || raw === null) return null
  if (typeof raw === 'string') return { property: raw, descending: false }
  const node = asRecord(raw)
  const extra = Object.keys(node).filter((key) => key !== 'property' && key !== 'direction')
  if (extra.length > 0)
    throw new Unsupported(currentT().bases.unknownSetting('groupBy', extra.join(', ')))
  const property = node['property']
  if (typeof property !== 'string') throw new Unsupported(currentT().bases.needsProperty('groupBy'))
  return { property, descending: directionOf(node['direction'], 'groupBy') }
}

/** 줄 세우기에 쓸 수·글자 — 날짜는 밀리초, 링크는 글자. 나머지는 견줄 수 없다 */
const sortable = (value: unknown): number | string | null => {
  if (value === null || value === undefined) return null
  if (value instanceof Date) return value.getTime()
  if (isLink(value)) return value.text
  if (typeof value === 'number' || typeof value === 'string') return value
  return null
}

/** 빈 값은 늘 뒤로 — 방향을 뒤집어도 빈 줄이 위로 올라오지 않는다 */
const rank = (left: unknown, right: unknown, descending: boolean): number => {
  const l = sortable(left)
  const r = sortable(right)
  if (l === null && r === null) return 0
  if (l === null) return 1
  if (r === null) return -1
  const same =
    typeof l === 'number' && typeof r === 'number'
      ? l - r
      : String(l).localeCompare(String(r), 'ko')
  return descending ? -same : same
}

/**
 * `.base` 원문과 보관함 노트로 뷰별 표를 만든다.
 * `notes` 는 이미 경로순이다 — `sort` 가 없으면 그 순서를 그대로 쓴다.
 */
export const evaluateBase = (text: string, notes: BaseNote[]): BaseTable => {
  let doc: Record<string, unknown>
  try {
    doc = asRecord(parseYaml(text))
  } catch (error) {
    return { views: [], error: currentT().bases.unreadable((error as Error).message) }
  }

  const properties = asRecord(doc['properties'])
  const rawFormulas = asRecord(doc['formulas'])
  const formulas: Record<string, string> = {}
  for (const [name, source] of Object.entries(rawFormulas)) {
    if (typeof source === 'string') formulas[name] = source
  }
  const context: ExprContext = { formulas }

  const rawViews = Array.isArray(doc['views']) ? doc['views'] : []
  if (rawViews.length === 0) return { views: [], error: currentT().bases.noTables }

  const views: BaseView[] = rawViews.map((raw, index) => {
    const view = asRecord(raw)
    const name =
      typeof view['name'] === 'string' ? view['name'] : currentT().bases.tableN(index + 1)
    const order = Array.isArray(view['order'])
      ? view['order'].filter((key): key is string => typeof key === 'string')
      : []
    const columns: BaseColumn[] = (order.length > 0 ? order : ['file.name']).map((key) => ({
      key,
      label: labelOf(key, properties)
    }))

    const rawType = view['type']
    const type: BaseViewType =
      typeof rawType === 'string' && DRAWN.has(rawType) ? (rawType as BaseViewType) : 'table'
    const shape: Pick<BaseView, 'type' | 'asTable' | 'cards' | 'ignored'> = { type }
    if (rawType !== undefined && rawType !== null && rawType !== type)
      shape.asTable = String(rawType)
    if (type === 'cards' || type === 'kanban') {
      shape.cards = {
        fit: view['imageFit'] === 'contain' ? 'contain' : 'cover',
        ...(positive(view['cardSize']) === undefined ? {} : { size: positive(view['cardSize']) }),
        ...(positive(view['imageAspectRatio']) === undefined
          ? {}
          : { ratio: positive(view['imageAspectRatio']) })
      }
    }
    const ignored = Object.keys(view).filter((key) => !VIEW_KEYS.has(key))
    // 묶음이 없으면 묶음 순서는 뜻이 없다 — 조용히 넘기지 않고 알린다
    if (view['groupOrder'] != null && view['groupBy'] == null) ignored.push('groupOrder')
    const imageKey = shape.cards && typeof view['image'] === 'string' ? view['image'] : null
    if (shape.cards && view['image'] != null && imageKey === null) ignored.push('image')
    if (ignored.length > 0) shape.ignored = ignored

    try {
      const sortKeys = sortKeysOf(view['sort'])
      const groupKey = groupKeyOf(view['groupBy'])
      const groupOrder = groupKey === null ? null : groupOrderOf(view['groupOrder'])
      const kept = notes.filter(
        (note) => matches(doc['filters'], note, context) && matches(view['filters'], note, context)
      )

      // 정렬 값은 노트마다 한 번만 센다 — 비교마다 다시 풀면 수식이 행 수의 제곱만큼 돈다
      const keyed = kept.map((note) => ({
        note,
        group: groupKey === null ? null : evaluateExpr(groupKey.property, note, context),
        sorts: sortKeys.map((key) => evaluateExpr(key.property, note, context))
      }))
      if (groupKey !== null || sortKeys.length > 0) {
        keyed.sort((a, b) => {
          if (groupKey !== null) {
            const byGroup = rank(a.group, b.group, groupKey.descending)
            if (byGroup !== 0) return byGroup
          }
          for (let i = 0; i < sortKeys.length; i += 1) {
            const by = rank(a.sorts[i], b.sorts[i], sortKeys[i]!.descending)
            if (by !== 0) return by
          }
          return 0
        })
      }

      // groupOrder 가 있으면 그 목록의 묶음만, 그 순서로 — 같은 묶음 안은 위에서 센 순서 그대로다
      const grouped =
        groupOrder === null
          ? keyed
          : keyed
              .filter((one) => groupOrder.includes(cellText(one.group)))
              .sort(
                (a, b) =>
                  groupOrder.indexOf(cellText(a.group)) - groupOrder.indexOf(cellText(b.group))
              )

      // 음수·소수 limit 은 slice 의미를 뒤집는다 — 유한한 수만 0 이상 정수로 읽는다
      const rawLimit = view['limit']
      const limit =
        typeof rawLimit === 'number' && Number.isFinite(rawLimit)
          ? Math.max(0, Math.floor(rawLimit))
          : grouped.length
      const hidden = keyed.length - grouped.length
      const rows = grouped.slice(0, limit).map(({ note, group }) => {
        const image = imageKey === null ? undefined : coverOf(imageKey, note, context)
        return {
          rel: note.rel,
          cells: columns.map((column) => cellOf(column.key, note, context)),
          ...(groupKey === null ? {} : { group: cellText(group) }),
          ...(image === undefined ? {} : { image })
        }
      })
      return { name, ...shape, ...(hidden > 0 ? { hidden } : {}), columns, rows }
    } catch (error) {
      if (error instanceof Unsupported) {
        return {
          name,
          ...shape,
          columns,
          rows: [],
          unsupported: currentT().bases.cantCompute(error.message)
        }
      }
      throw error
    }
  })

  return { views }
}
