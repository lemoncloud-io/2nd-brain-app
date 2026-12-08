#!/usr/bin/env node
// 가짜 보관함 도구 서버 — Doki 가 선언(viewers.yml run)대로 띄우는 것을 시험한다.
// --port <n> 에서 듣고 모든 요청에 "LAUNCH-SERVER <경로>" 로 답한다. --delay <ms>: 듣기 전 기다림 ·
// --exit <code>: 듣지 않고 한 줄 남기고 끝난다 · --child: 손주 프로세스(sleep)를 하나 둔다(그룹째 꺼지는지)
const http = require('node:http')
const { spawn } = require('node:child_process')

const args = process.argv.slice(2)
const opt = (name) => {
  const at = args.indexOf(name)
  return at >= 0 ? args[at + 1] : undefined
}
if (opt('--exit') !== undefined) {
  console.error('fake launch server: refusing to start')
  process.exit(Number(opt('--exit')))
}
if (args.includes('--child')) spawn('sleep', ['600'], { stdio: 'ignore' })
const port = Number(opt('--port'))
setTimeout(() => {
  http
    .createServer((req, res) => {
      res.writeHead(200, { 'content-type': 'text/plain' })
      res.end('LAUNCH-SERVER ' + req.url)
    })
    .listen(port, '127.0.0.1', () => console.log('listening ' + port))
}, Number(opt('--delay') ?? 0))
