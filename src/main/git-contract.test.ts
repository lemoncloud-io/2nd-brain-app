import { readFileSync } from 'node:fs'
import { join } from 'node:path'
import { describe, expect, it } from 'vitest'
import { classifyGitFailure, lastStderrLine } from './git-failure'
import { isGithubHttps } from './git'

// doki-git(crates/doki-git/tests/git_contract.rs)이 같은 표를 읽는다 — 두 구현이 같은 입력에 같은 답을 내는지의 기준
type Cases = {
  classify: [string, string][]
  githubHttps: [string, boolean][]
  lastLine: [string, string][]
}
const cases = JSON.parse(
  readFileSync(join(__dirname, '../../crates/doki-git/tests/fixtures/contract-cases.json'), 'utf8')
) as Cases

describe('doki-git 계약 표', () => {
  it.each(cases.classify)('classify %j', (stderr, kind) => {
    expect(classifyGitFailure(stderr)).toBe(kind)
  })
  it.each(cases.githubHttps)('github https %j', (url, expected) => {
    expect(isGithubHttps(url)).toBe(expected)
  })
  it.each(cases.lastLine)('last line %j', (stderr, expected) => {
    expect(lastStderrLine(stderr)).toBe(expected)
  })
})
