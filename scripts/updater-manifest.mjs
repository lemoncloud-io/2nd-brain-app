#!/usr/bin/env node
// 업데이트 목록(latest.json) — release.yml manifest 잡이 두 OS 의 서명 파일(<묶음>.sig)을 받은 폴더에서 부른다.
// 형식: https://v2.tauri.app/plugin/updater/ § Static JSON File. 한 플랫폼이라도 빠지거나 서명이 비면 Tauri 가 파일 전체를
// 거절하므로 여기서 먼저 멈춘다.
// 사용: VERSION=0.1.0 BASE=<릴리스 주소> MAC=<mac 묶음 이름> WIN=<win 설치 파일 이름> node scripts/updater-manifest.mjs
// ui-hangul-ignore: 빌드 스크립트 주석
import { readFileSync } from 'node:fs'

const need = (name) => {
  const value = process.env[name]
  if (!value) throw new Error(`${name} is required`)
  return value
}

const signature = (file) => {
  const text = readFileSync(`${file}.sig`, 'utf8').trim()
  if (!text) throw new Error(`${file}.sig is empty`)
  return text
}

export const manifest = ({ version, base, mac, win, now = new Date() }) => ({
  version,
  pub_date: now.toISOString(),
  platforms: {
    'darwin-aarch64': { signature: signature(mac), url: `${base}/${mac}` },
    'windows-x86_64': { signature: signature(win), url: `${base}/${win}` }
  }
})

if (import.meta.url === `file://${process.argv[1]}`) {
  const out = manifest({
    version: need('VERSION'),
    base: need('BASE'),
    mac: need('MAC'),
    win: need('WIN')
  })
  process.stdout.write(JSON.stringify(out, null, 2) + '\n')
}
