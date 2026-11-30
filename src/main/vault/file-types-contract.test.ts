import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { extOf, fileKind, isStreamed, isTextFile, mimeOf } from '../../shared/vault-file-types'

// doki-vault(crates/doki-vault/tests/open_read_write.rs)가 같은 표를 읽는다 — 두 구현이 같은 답을 내는지의 기준
type Row = [string, string, string, string | null, boolean, boolean]
const rows = (
  JSON.parse(
    readFileSync(
      join(__dirname, '../../../crates/doki-vault/tests/fixtures/file-types.json'),
      'utf8'
    )
  ) as { rows: Row[] }
).rows

describe('보관함 파일 종류 표', () => {
  it.each(rows)('%s', (name, ext, kind, mime, text, streamed) => {
    expect([extOf(name), fileKind(name), mimeOf(name), isTextFile(name), isStreamed(name)]).toEqual(
      [ext, kind, mime, text, streamed]
    )
  })
})
