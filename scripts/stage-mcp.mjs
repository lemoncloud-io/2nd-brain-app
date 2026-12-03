#!/usr/bin/env node
// 보관함 MCP 서버(doki-mcp)를 릴리스 빌드해 Tauri externalBin 자리(src-tauri/binaries/doki-mcp-<target triple>)에 둔다.
// tauri build --config src-tauri/tauri.release.conf.json 이 이 파일을 앱 실행 파일 옆에 싣는다 — 앱은 그 자리에서 찾는다(lib.rs bundled_mcp_server).
// 개발 빌드·cargo test 는 이 설정을 쓰지 않는다(externalBin 파일이 없으면 tauri-build 가 멈춘다) — release.yml 만 부른다.
// 사용: node scripts/stage-mcp.mjs
// ui-hangul-ignore: 빌드 스크립트 주석
import { execFileSync } from 'node:child_process'
import { copyFileSync, mkdirSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const repo = join(dirname(fileURLToPath(import.meta.url)), '..')
const triple = execFileSync('rustc', ['-vV'], { encoding: 'utf8' }).match(/^host: (.+)$/m)?.[1]
if (!triple) throw new Error('stage-mcp: rustc -vV has no host triple')
const exe = process.platform === 'win32' ? '.exe' : ''

execFileSync('cargo', ['build', '--release', '--locked', '-p', 'doki-mcp'], {
  cwd: repo,
  stdio: 'inherit'
})
const { target_directory: targetDir } = JSON.parse(
  execFileSync('cargo', ['metadata', '--format-version', '1', '--no-deps'], {
    cwd: repo,
    encoding: 'utf8'
  })
)
const from = join(targetDir, 'release', `doki-mcp${exe}`)
const to = join(repo, 'src-tauri', 'binaries', `doki-mcp-${triple}${exe}`)
mkdirSync(dirname(to), { recursive: true })
copyFileSync(from, to)
console.log(`stage-mcp: ${to}`)
