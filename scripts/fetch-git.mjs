#!/usr/bin/env node
// 번들 git(dugite-native)을 받아 src-tauri/resources/git/<target>/ 에 푼다 — 리소스는 커밋하지 않는다(.gitignore).
// 버전·체크섬은 Electron 판이 쓰는 dugite(node_modules/dugite/script/embedded-git.json)와 같은 릴리스로 고정한다.
// 사용: node scripts/fetch-git.mjs            # 이 PC 의 타깃만
//       node scripts/fetch-git.mjs --all      # darwin-arm64 · win32-x64 둘 다(스파이크 실측·CI 크로스 확인용)
// ui-hangul-ignore: 빌드 스크립트 주석
import { createHash } from 'node:crypto'
import { execFileSync } from 'node:child_process'
import { existsSync, mkdirSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const RELEASE = 'v2.53.0-4'
const TARGETS = {
  'darwin-arm64': {
    name: 'dugite-native-v2.53.0-4098283-macOS-arm64.tar.gz',
    sha256: 'f9dc64635a5b62fbd7ad95db73268bbb8912255ac516d65d37bf7af22fcb8ffe'
  },
  'win32-x64': {
    name: 'dugite-native-v2.53.0-4098283-windows-x64.tar.gz',
    sha256: '7b76bc5c32c0d7c5984efdc2a8a32697cf1e8a43bc55176fbf9869c0ee995130'
  }
}

// Git Credential Manager(.NET, 약 110MB)는 싣지 않는다 — 앱은 토큰을 env 헤더로 넘기고 credential.helper 를 비운다.
// Electron 판 electron-builder.yml files 의 제외 목록과 같다(mac 은 libexec/git-core, Windows 는 mingw64 아래).
const EXCLUDE = {
  'darwin-arm64': (root) => {
    const core = join(root, 'libexec', 'git-core')
    for (const name of readdirSync(core)) {
      if (name.startsWith('git-credential-manager') || /\.(dll|dylib|json)$/.test(name)) {
        rmSync(join(core, name), { recursive: true, force: true })
      }
    }
  },
  'win32-x64': (root) => {
    for (const dir of [
      join(root, 'mingw64', 'bin'),
      join(root, 'mingw64', 'libexec', 'git-core')
    ]) {
      if (!existsSync(dir)) continue
      for (const name of readdirSync(dir)) {
        if (name.startsWith('git-credential-manager'))
          rmSync(join(dir, name), { recursive: true, force: true })
      }
    }
  }
}

const hostTarget = () => {
  if (process.platform === 'darwin' && process.arch === 'arm64') return 'darwin-arm64'
  if (process.platform === 'win32' && process.arch === 'x64') return 'win32-x64'
  throw new Error(`unsupported host: ${process.platform}-${process.arch}`)
}

const repo = join(dirname(fileURLToPath(import.meta.url)), '..')
const outRoot = join(repo, 'src-tauri', 'resources', 'git')

const fetchTarget = async (target) => {
  const { name, sha256 } = TARGETS[target]
  const url = `https://github.com/desktop/dugite-native/releases/download/${RELEASE}/${name}`
  const dest = join(outRoot, target)
  const stamp = join(dest, '.dugite-native')
  const want = `${RELEASE} ${name} ${sha256}`
  // 핀(RELEASE·체크섬)이 바뀌면 다시 받는다 — 옛 번들이 조용히 남지 않게
  if (existsSync(stamp) && readFileSync(stamp, 'utf8').startsWith(`${want} `)) {
    console.log(`fetch-git: ${target} already present`)
    return
  }
  const res = await fetch(url)
  if (!res.ok) throw new Error(`fetch-git: ${url} → HTTP ${res.status}`)
  const body = Buffer.from(await res.arrayBuffer())
  const got = createHash('sha256').update(body).digest('hex')
  if (got !== sha256) throw new Error(`fetch-git: checksum mismatch for ${name}: ${got}`)
  rmSync(dest, { recursive: true, force: true })
  mkdirSync(dest, { recursive: true })
  const archive = join(outRoot, name)
  writeFileSync(archive, body)
  try {
    // bsdtar(mac·Windows 10+ 기본 tar.exe)로 푼다 — 빌드 호스트 도구이지 사용자 PC 의존이 아니다
    execFileSync('tar', ['-xzf', archive, '-C', dest])
  } finally {
    rmSync(archive, { force: true })
  }
  EXCLUDE[target](dest)
  writeFileSync(stamp, `${want} archive-bytes=${body.length}\n`)
  console.log(`fetch-git: ${target} → ${dest} (archive ${body.length} bytes)`)
}

const targets = process.argv.includes('--all') ? Object.keys(TARGETS) : [hostTarget()]
for (const target of targets) await fetchTarget(target)
