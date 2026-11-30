// 자료 넣기 대조표 — Rust 판(`crates/doki-clip/tests/clip_service.rs`)이 같은 입력으로 같은 보관 경로·글을 내는지 본다:
// frontmatter 값 쓰기(yamlScalar)·이름 조각(slugOf)·파일 넣기(글·md·문서·거절)·주소 넣기(가짜 서버). 시각은 고정한다.
// 이 테스트가 TS 의 답을 기대값 파일과 비교하고, DOKI_PARITY_WRITE=1 이면 기대값 파일을 다시 쓴다
// ui-hangul-ignore: 대조 입력(보관함에 남는 글)
import { createServer, type Server } from 'node:http'
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, join } from 'node:path'
import { afterAll, beforeAll, describe, expect, it, vi } from 'vitest'
import { addFile, addUrl, slugOf, type AddResult } from './clip-service'
import { yamlScalar } from './clip-text'
import { mainT } from '../i18n'

const EXPECTED = join(__dirname, '../../../crates/doki-clip/tests/fixtures/clip-parity.json')
const CORPUS = join(__dirname, '../../../test/fixtures/corpus')
export const CLIP_AT = '2026-11-30T12:34:56.789Z'

const YAML = [
  'plain title',
  '',
  '  spaced  ',
  'line\nbreak\r\nagain',
  'true',
  'False',
  'null',
  '~',
  '123',
  '1.5',
  '-7',
  '0x1F',
  '1e3',
  'yes',
  'no',
  'a: b',
  'a:b',
  'ends with colon:',
  'tag #hash',
  'tag#hash',
  '# heading',
  '- item',
  '-item',
  '? q',
  ':x',
  '[link]',
  '{x}',
  '&anchor',
  '*star',
  '!bang',
  '|pipe',
  '>gt',
  "'single'",
  '"double"',
  '%pct',
  '@at',
  '`tick',
  'back\\slash',
  'quote " inside',
  "it's",
  'tab\there',
  '한글 제목',
  'https://example.com/a?b=c#d',
  'C:\\path',
  'emoji 🚀',
  '---',
  '...'
]

const SLUGS: Array<[string, string]> = [
  ['Back Pressure', 'note'],
  ['  --hello--  ', 'note'],
  ['한글 제목: 부제!', 'document'],
  ['🚀🚀', 'clipping'],
  ['', 'sheet'],
  ['a_b.c/d\\e', 'note'],
  ['Ünïcödé 名前 ١٢٣', 'note'],
  ['tab\tand\nnewline', 'note']
]

/** 거절 문장 → 사전 키 — Rust 는 종류로 같은 키를 낸다 */
const reasonKey = (reason: string): string => {
  const t = mainT().clipMain
  for (const [key, value] of Object.entries(t)) {
    if (typeof value === 'string' && value === reason) return key
  }
  if (reason.startsWith(t.httpFailed(0).split('(')[0])) return 'httpFailed'
  if (reason.startsWith(t.notText('').split('(')[0])) return 'notText'
  if (reason.startsWith(t.unreachable)) return 'unreachable'
  if (reason === t.damaged(t.wordUnreadable)) return 'damaged:word'
  if (reason === t.damaged(t.pptUnreadable)) return 'damaged:ppt'
  if (reason === t.damaged(t.hwpUnreadable)) return 'damaged:hwp'
  if (
    reason ===
    t.unsupported(t.noExtension, '').split(' — ')[0] + reason.slice(reason.indexOf(' — '))
  )
    return 'unsupported:'
  const ext = /^(\.\w+) /.exec(reason)?.[1]
  if (ext !== undefined) return `unsupported:${ext}`
  return `?${reason}`
}

type Snap = { name: string; content: string } | { refused: string }

const snapOf = (vault: string, result: AddResult): Snap => {
  if (!result.ok) return { refused: reasonKey(result.reason) }
  return { name: result.path.slice(vault.length + 1), content: readFileSync(result.path, 'utf8') }
}

/** 파일 넣기 입력 — 코퍼스 문서와 이름·내용이 까다로운 글 */
const INLINE: Array<[string, string]> = [
  ['Meeting notes: Q3 #1.txt', 'first line\nsecond line\n'],
  ['true.txt', 'yes\n'],
  ['123.txt', 'number title\n'],
  ['empty.txt', ''],
  ['dup.txt', 'one\n'],
  ['plain.md', '# Plain\n\nbody\n'],
  ['노트.markdown', '# 노트\n'],
  ['.hidden.md', 'hidden\n'],
  ['old.xls', 'x'],
  ['old.DOC', 'x'],
  ['image.png', 'x'],
  ['noext', 'x'],
  ['broken.docx', 'not a zip'],
  ['broken.pdf', 'not a pdf'],
  ['broken.hwp', 'not cfb'],
  ['broken.xlsx', 'not a zip']
]

const PAGES: Record<string, { status: number; type: string; body: string; location?: string }> = {
  '/article': { status: 200, type: 'text/html; charset=utf-8', body: '' },
  '/plain': { status: 200, type: 'text/plain', body: '그냥 글\n둘째 줄\n' },
  '/notes.md': { status: 200, type: 'text/markdown', body: '# 메모\n\n- 하나\n' },
  '/image': { status: 200, type: 'image/png', body: 'png' },
  '/none': { status: 200, type: '', body: 'x' },
  '/missing': { status: 404, type: 'text/html', body: 'nope' },
  '/moved': { status: 302, type: 'text/plain', body: '', location: '/plain' }
}

let server: Server
let base = ''

beforeAll(async () => {
  PAGES['/article'].body = readFileSync(join(CORPUS, 'garden.html'), 'utf8')
  server = createServer((req, res): void => {
    const path = (req.url ?? '/').split('?')[0]
    const loop = /^\/loop(\d+)$/.exec(path)
    if (loop) {
      res.writeHead(302, { location: `/loop${Number(loop[1]) + 1}` })
      res.end()
      return
    }
    const page = PAGES[path]
    if (!page) {
      res.writeHead(404)
      res.end()
      return
    }
    const headers: Record<string, string> = {}
    if (page.type) headers['content-type'] = page.type
    if (page.location) headers.location = page.location
    res.writeHead(page.status, headers)
    res.end(page.body)
  })
  await new Promise<void>((done) => server.listen(0, '127.0.0.1', done))
  const address = server.address()
  base = typeof address === 'object' && address !== null ? `http://127.0.0.1:${address.port}` : ''
})

afterAll(() => {
  server.close()
})

const snapshot = async (): Promise<unknown> => {
  vi.useFakeTimers({ toFake: ['Date'] })
  vi.setSystemTime(new Date(CLIP_AT))
  const root = mkdtempSync(join(tmpdir(), 'clip-parity-'))
  try {
    const inputs = join(root, 'inputs')
    mkdirSync(inputs)
    const files: Array<{ input: string; result: Snap }> = []
    const vault = join(root, 'vault')
    mkdirSync(vault)
    for (const name of [
      'report.docx',
      'deck.pptx',
      'budget.xlsx',
      'weekly.hwpx',
      'minutes.hwp',
      'plan-ko.pdf',
      'sample.pdf'
    ]) {
      copyFileSync(join(CORPUS, name), join(inputs, name))
      const result = await addFile(vault, join(inputs, name))
      const snap = snapOf(vault, result)
      // 문서 본문은 코퍼스 대조(corpus.rs)가 본다 — 여기서는 이름과 frontmatter 만
      if ('content' in snap) snap.content = snap.content.split('\n---\n')[0]
      files.push({ input: `corpus/${name}`, result: snap })
    }
    for (const [name, body] of INLINE) {
      writeFileSync(join(inputs, name), body)
      files.push({ input: name, result: snapOf(vault, await addFile(vault, join(inputs, name))) })
    }
    // 같은 이름을 한 번 더 — 뒤에 -1 이 붙는다
    files.push({
      input: 'dup.txt',
      result: snapOf(vault, await addFile(vault, join(inputs, 'dup.txt')))
    })
    files.push({
      input: 'gone.txt',
      result: snapOf(vault, await addFile(vault, join(inputs, 'gone.txt')))
    })

    const urls: Array<{ path: string; result: Snap }> = []
    for (const path of [
      '/article',
      '/plain',
      '/notes.md',
      '/image',
      '/none',
      '/missing',
      '/moved',
      '/loop0'
    ]) {
      const snap = snapOf(vault, await addUrl(vault, `${base}${path}`))
      urls.push({ path, result: snap })
    }
    urls.push({
      path: 'ftp://example.com/x',
      result: snapOf(vault, await addUrl(vault, 'ftp://example.com/x'))
    })
    urls.push({ path: 'not a url', result: snapOf(vault, await addUrl(vault, 'not a url')) })
    // 주소에는 서버 포트가 들어간다 — 대조에서는 자리표로
    const portless = (snap: Snap): Snap =>
      'content' in snap
        ? { ...snap, content: snap.content.split(base).join('http://SERVER') }
        : snap
    return {
      at: CLIP_AT,
      yaml: YAML.map((input) => [input, yamlScalar(input)]),
      slug: SLUGS.map(([title, fallback]) => [title, fallback, slugOf(title, fallback)]),
      files,
      urls: urls.map(({ path, result }) => ({ path, result: portless(result) }))
    }
  } finally {
    vi.useRealTimers()
    rmSync(root, { recursive: true, force: true })
  }
}

describe('자료 넣기 대조표', () => {
  it('TS 답이 기대값 파일과 같다', async () => {
    const actual = await snapshot()
    if (process.env.DOKI_PARITY_WRITE === '1') {
      mkdirSync(join(EXPECTED, '..'), { recursive: true })
      writeFileSync(EXPECTED, `${JSON.stringify(actual, null, 2)}\n`)
    }
    expect(actual).toEqual(JSON.parse(readFileSync(EXPECTED, 'utf8')))
  }, 60_000)
})

export const _forLint = basename
