import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { VAULT_TEMPLATES } from '../../shared/vault-templates'

// doki-vault(crates/doki-vault/tests/create_adopt_history.rs)가 같은 표를 읽는다 — 새 보관함 토픽이 두 판에서 같은지의 기준
const fixture = JSON.parse(
  readFileSync(
    join(__dirname, '../../../crates/doki-vault/tests/fixtures/vault-templates.json'),
    'utf8'
  )
) as { templates: unknown }

describe('보관함 시작 템플릿 표', () => {
  it('id·토픽이 Rust 판과 같다', () => {
    expect(VAULT_TEMPLATES.map(({ id, topics }) => ({ id, topics }))).toEqual(fixture.templates)
  })
})
