#!/usr/bin/env node
// 번들 git(dugite-native)을 받아 src-tauri/resources/git/<target>/ 에 푼다 — 리소스는 커밋하지 않는다(.gitignore).
// 버전·체크섬은 Electron 판이 쓰는 dugite(node_modules/dugite/script/embedded-git.json)와 같은 릴리스로 고정한다.
// 사용: node scripts/fetch-git.mjs            # 이 PC 의 타깃만
//       node scripts/fetch-git.mjs --all      # darwin-arm64 · win32-x64 둘 다(스파이크 실측·CI 크로스 확인용)
// ui-hangul-ignore: 빌드 스크립트 주석
import { createHash } from 'node:crypto'
import { execFileSync } from 'node:child_process'
import {
  existsSync,
  lstatSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  readlinkSync,
  rmSync,
  writeFileSync
} from 'node:fs'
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
      const path = join(core, name)
      // GCM 의 .NET 꾸러미 — 본체·라이브러리·덤프 도구·설치 지우개·고지, 언어별 리소스 폴더(*.resources.dll 만 든 폴더)
      const gcmLocale =
        lstatSync(path).isDirectory() &&
        readdirSync(path).every((file) => file.endsWith('.resources.dll'))
      if (
        name.startsWith('git-credential-manager') ||
        /\.(dll|dylib|json)$/.test(name) ||
        GCM_FILES.has(name) ||
        gcmLocale
      ) {
        rmSync(path, { recursive: true, force: true })
        continue
      }
      // git-add 같은 내장 명령 링크(-> git) — Tauri 는 resources 를 복사할 때 링크를 따라가 142개가 git 본체 사본(약 3.4MB씩)이
      // 된다. git 은 내장 명령을 이름 붙은 파일 없이 돌린다(upstream SKIP_DASHED_BUILT_INS). 다른 프로세스가 이름으로 띄우는 셋만 남긴다
      if (
        lstatSync(path).isSymbolicLink() &&
        readlinkSync(path) === 'git' &&
        !DASHED_KEEP.has(name)
      ) {
        rmSync(path, { force: true })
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

// GCM 이 libexec/git-core 에 같이 두는 파일 — git 의 것이 아니다
const GCM_FILES = new Set(['createdump', 'uninstall.sh', 'NOTICE'])
// 전송(로컬·ssh 경로의 clone·fetch·push)에서 상대편 git 이 이름으로 띄우는 내장 명령 — upstream 도 SKIP_DASHED_BUILT_INS 에서 남긴다
const DASHED_KEEP = new Set(['git-upload-pack', 'git-receive-pack', 'git-upload-archive'])
// 위 정리 규칙의 판 — 바꾸면 올려서 이미 받은 번들도 다시 푼다
const PRUNE = 2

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
  const want = `${RELEASE} ${name} ${sha256} prune=${PRUNE}`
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
