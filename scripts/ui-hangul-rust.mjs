// ui-hangul.mjs 의 Rust 쪽 — 문자열·글자 리터럴 안의 한글을 센다(규칙은 ui-hangul.mjs 머리말).
// 파서가 아니라 토큰 걷기다: 주석·문자열·글자·수명(lifetime)을 가려내고, 괄호 깊이로 "다음 문장" 범위를 잡는다.
const HANGUL = /[가-힣ㄱ-ㅎㅏ-ㅣ]/
const IGNORE = /ui-hangul-ignore:\s*\S/
// 시작 토큰이 이것이면 문장이 아니라 항목이라 본문 `{}` 끝까지가 범위다
const ITEM_HEADS = new Set(['fn', 'impl', 'mod', 'trait', 'struct', 'enum', 'macro_rules'])
const OPEN = new Set(['(', '[', '{'])
const CLOSE = new Set([')', ']', '}'])
const STR_PREFIX = new Set(['r', 'b', 'br', 'c', 'cr'])

/** `\u{D55C}` 같은 이스케이프로 쓴 한글도 찾는다 */
const hasHangul = (raw) => {
  if (HANGUL.test(raw)) return true
  for (const m of raw.matchAll(/\\u\{([0-9a-fA-F]{1,6})\}/g)) {
    if (HANGUL.test(String.fromCodePoint(parseInt(m[1], 16)))) return true
  }
  return false
}

/** 소스 → 토큰(식별자·구두점·문자열·글자)과 주석 표시 */
const tokenize = (text) => {
  const tokens = []
  const markers = [] // { line, inner } — `ui-hangul-ignore: 사유` 가 든 주석
  let i = 0
  let line = 0
  const n = text.length
  const countLines = (from, to) => {
    for (let k = from; k < to; k += 1) if (text[k] === '\n') line += 1
  }
  while (i < n) {
    const c = text[i]
    if (c === '\n') {
      line += 1
      i += 1
    } else if (/\s/.test(c)) {
      i += 1
    } else if (c === '/' && text[i + 1] === '/') {
      let end = text.indexOf('\n', i)
      if (end < 0) end = n
      const body = text.slice(i, end)
      if (IGNORE.test(body)) markers.push({ line, inner: body.startsWith('//!') })
      i = end
    } else if (c === '/' && text[i + 1] === '*') {
      // 블록 주석은 중첩된다
      let depth = 1
      let k = i + 2
      while (k < n && depth > 0) {
        if (text[k] === '/' && text[k + 1] === '*') {
          depth += 1
          k += 2
        } else if (text[k] === '*' && text[k + 1] === '/') {
          depth -= 1
          k += 2
        } else k += 1
      }
      if (IGNORE.test(text.slice(i, k))) markers.push({ line, inner: text.startsWith('/*!', i) })
      countLines(i, k)
      i = k
    } else if (c === '"' || /[rbc]/.test(c)) {
      // 문자열 — 접두(r·b·br·c·cr)와 `#` 울타리를 읽는다. 접두가 아닌 식별자는 아래에서 걷는다
      let k = i
      while (k < n && /[a-z]/.test(text[k]) && k - i < 2) k += 1
      const prefix = text.slice(i, k)
      let hashes = 0
      let q = k
      if (prefix.includes('r')) {
        while (text[q] === '#') {
          hashes += 1
          q += 1
        }
      }
      const isString =
        c === '"' ||
        (STR_PREFIX.has(prefix) && text[q] === '"' && (hashes === 0 || prefix.includes('r')))
      if (!isString) {
        // 식별자
        let e = i
        while (e < n && /[A-Za-z0-9_]/.test(text[e])) e += 1
        tokens.push({ type: 'ident', text: text.slice(i, Math.max(e, i + 1)), line })
        i = Math.max(e, i + 1)
        continue
      }
      const start = i
      const startLine = line
      let e = q + 1
      if (prefix.includes('r')) {
        const close = `"${'#'.repeat(hashes)}`
        const found = text.indexOf(close, e)
        e = found < 0 ? n : found + close.length
      } else {
        while (e < n && text[e] !== '"') e += text[e] === '\\' ? 2 : 1
        e += 1
      }
      tokens.push({ type: 'str', text: text.slice(start, e), line: startLine })
      countLines(start, e)
      i = e
    } else if (c === "'") {
      // 글자 리터럴('a', '\n', '가') 아니면 수명·라벨('a)
      const m = /^'(?:\\u\{[0-9a-fA-F]+\}|\\x[0-9a-fA-F]{2}|\\.|[^\\'])'/.exec(
        text.slice(i, i + 14)
      )
      if (m) {
        tokens.push({ type: 'str', text: m[0], line })
        i += m[0].length
      } else {
        i += 1
        while (i < n && /[A-Za-z0-9_]/.test(text[i])) i += 1
      }
    } else if (/[A-Za-z_]/.test(c)) {
      let e = i
      while (e < n && /[A-Za-z0-9_]/.test(text[e])) e += 1
      tokens.push({ type: 'ident', text: text.slice(i, e), line })
      i = e
    } else if (/[가-힣]/.test(c)) {
      // 코드 자리의 한글(식별자 등)은 문자열이 아니다
      i += 1
    } else {
      tokens.push({ type: 'punct', text: c, line })
      i += 1
    }
  }
  return { tokens, markers }
}

/** `#[cfg(test)]`·`#[test]` 가 붙은 항목의 토큰 범위를 건너뛸 자리로 표시한다 */
const markTestItems = (tokens) => {
  const skip = new Array(tokens.length).fill(false)
  const isTestAttr = (idx) => {
    if (tokens[idx]?.text !== '#' || tokens[idx + 1]?.text !== '[') return false
    const a = tokens[idx + 2]?.text
    if (a === 'test') return tokens[idx + 3]?.text === ']'
    return (
      a === 'cfg' &&
      tokens[idx + 3]?.text === '(' &&
      tokens[idx + 4]?.text === 'test' &&
      tokens[idx + 5]?.text === ')'
    )
  }
  for (let idx = 0; idx < tokens.length; idx += 1) {
    if (!isTestAttr(idx)) continue
    // 항목 본문까지: 첫 `{` 가 오면 짝까지, `;` 가 먼저 오면 거기까지
    let k = idx
    let depth = 0
    for (; k < tokens.length; k += 1) {
      const t = tokens[k].text
      if (tokens[k].type !== 'punct') continue
      if (t === '[' || t === '(') depth += 1
      else if (t === ']' || t === ')') depth -= 1
      else if (depth === 0 && t === ';') break
      else if (depth === 0 && t === '{') {
        let braces = 1
        for (k += 1; k < tokens.length && braces > 0; k += 1) {
          if (tokens[k].type !== 'punct') continue
          if (tokens[k].text === '{') braces += 1
          else if (tokens[k].text === '}') braces -= 1
        }
        k -= 1
        break
      }
    }
    for (let m = idx; m <= k && m < tokens.length; m += 1) skip[m] = true
    idx = k
  }
  return skip
}

/** 표시 주석 바로 다음에 시작하는 문장의 토큰 범위 [from, to] */
const statementAfter = (tokens, markerLine) => {
  let from = tokens.findIndex((t) => t.line > markerLine)
  if (from < 0) return null
  // 속성(`#[…]`)은 문장 머리가 아니다 — 뒤의 토큰을 머리로 본다
  let head = from
  while (tokens[head]?.text === '#' && tokens[head + 1]?.text === '[') {
    let depth = 0
    for (head += 1; head < tokens.length; head += 1) {
      if (tokens[head].text === '[') depth += 1
      else if (tokens[head].text === ']' && (depth -= 1) === 0) {
        head += 1
        break
      }
    }
  }
  let k = head
  while (
    ['pub', 'async', 'unsafe', 'const', 'extern', 'default'].includes(tokens[k]?.text) &&
    tokens[k + 1]
  ) {
    // `pub(crate)` 도 건너뛴다
    k += tokens[k].text === 'pub' && tokens[k + 1].text === '(' ? 4 : 1
  }
  const isItem = ITEM_HEADS.has(tokens[k]?.text)
  let depth = 0
  for (let e = from; e < tokens.length; e += 1) {
    const t = tokens[e]
    if (t.type !== 'punct') continue
    if (OPEN.has(t.text)) depth += 1
    else if (CLOSE.has(t.text)) {
      depth -= 1
      if (depth < 0) return [from, e - 1]
      if (depth === 0 && isItem && t.text === '}') return [from, e]
    } else if (depth === 0 && (t.text === ';' || (t.text === ',' && !isItem))) return [from, e]
  }
  return [from, tokens.length - 1]
}

export const scanRust = (text) => {
  const lines = text.split('\n')
  const { tokens, markers } = tokenize(text)
  // 파일 머리 `//! ui-hangul-ignore: 사유` — 파일 전체
  if (!process.env.HANGUL_AUDIT && markers.some((m) => m.inner)) return []
  // `#![cfg(test)]` 로 파일이 통째 테스트인 경우
  if (
    tokens.some(
      (t, k) => t.text === '#' && tokens[k + 1]?.text === '!' && tokens[k + 4]?.text === 'test'
    )
  )
    return []
  const skip = markTestItems(tokens)
  const covered = new Array(tokens.length).fill(false)
  for (const m of markers) {
    // 코드 뒤에 붙은 표시는 그 줄만 덮는다 — 아래 문장까지 번지지 않게
    if (tokens.some((t) => t.line === m.line)) continue
    const range = statementAfter(tokens, m.line)
    if (range) for (let k = range[0]; k <= range[1]; k += 1) covered[k] = true
  }
  const hits = []
  tokens.forEach((t, idx) => {
    if (t.type !== 'str' || skip[idx] || covered[idx] || !hasHangul(t.text)) return
    if (IGNORE.test(lines[t.line] ?? '')) return
    // 줄은 한글이 있는 자리에서 센다 — 여러 줄 문자열은 시작 줄이 아니라 한글이 처음 나오는 줄
    const at = Math.max(t.text.search(HANGUL), 0)
    const line = t.line + (t.text.slice(0, at).match(/\n/g)?.length ?? 0)
    hits.push({ line: line + 1, text: t.text.trim().slice(0, 60) })
  })
  return hits
}
