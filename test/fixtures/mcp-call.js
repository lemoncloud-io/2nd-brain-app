// 가짜 엔진(fake-claude·fake-codex)이 Doki 가 실어 준 MCP 서버(stdio)를 띄워 도구 하나를 부른다 —
// 실제 엔진이 하듯 initialize → notifications/initialized → tools/call. 답의 글(content[].text)을 돌려준다.
// 질문 "도구 열기 <id> [/경로]" 가 오면 launch 를 부른다.
const { spawn } = require('node:child_process')
const readline = require('node:readline')

// Doki 가 채팅에 싣는 보관함 도구 서버 이름(src-tauri launcher::CHAT_SERVER_NAME)
const SERVER = 'doki-tools'

const callTool = (server, name, args) =>
  new Promise((resolve) => {
    const child = spawn(server.command, server.args ?? [], {
      env: { ...process.env, ...(server.env ?? {}) },
      stdio: ['pipe', 'pipe', 'inherit']
    })
    const send = (m) => child.stdin.write(JSON.stringify({ jsonrpc: '2.0', ...m }) + '\n')
    readline.createInterface({ input: child.stdout }).on('line', (line) => {
      let msg
      try {
        msg = JSON.parse(line)
      } catch {
        return
      }
      if (msg.id === 1) {
        send({ method: 'notifications/initialized' })
        send({ id: 2, method: 'tools/call', params: { name, arguments: args } })
      } else if (msg.id === 2) {
        child.kill()
        const text = msg.result?.content?.map((c) => c.text).join('') ?? 'error: ' + JSON.stringify(msg.error)
        resolve(text)
      }
    })
    child.on('error', (e) => resolve('spawn failed: ' + e.message))
    send({
      id: 1,
      method: 'initialize',
      params: { protocolVersion: '2025-06-18', capabilities: {}, clientInfo: { name: 'fake-engine', version: '0' } }
    })
  })

// claude: --mcp-config '{"mcpServers":{"<이름>":{command,args,env}}}'
const claudeServer = (args) => {
  const at = args.indexOf('--mcp-config')
  if (at < 0) return null
  return JSON.parse(args[at + 1]).mcpServers?.[SERVER] ?? null
}

// codex: -c mcp_servers.<이름>.command="…" · .args=["…"] · .env={"K"="V"}
const codexServer = (args) => {
  const server = {}
  const prefix = `mcp_servers.${SERVER}.`
  for (let i = 0; i < args.length - 1; i++) {
    if (args[i] !== '-c' || !args[i + 1].startsWith(prefix)) continue
    const [key, ...rest] = args[i + 1].slice(prefix.length).split('=')
    const value = rest.join('=')
    if (key === 'command') server.command = JSON.parse(value)
    if (key === 'args') server.args = JSON.parse(value)
    if (key === 'env') {
      server.env = {}
      for (const m of value.matchAll(/("(?:[^"\\]|\\.)*")=("(?:[^"\\]|\\.)*")/g)) server.env[JSON.parse(m[1])] = JSON.parse(m[2])
    }
  }
  return server.command ? server : null
}

// "도구 열기 <id> [/경로]" — 아니면 null
const launchAsk = (text) => {
  const m = /도구 열기 (\S+)(?: (\/\S*))?/.exec(text)
  return m ? { id: m[1], ...(m[2] ? { path: m[2] } : {}) } : null
}

module.exports = { callTool, claudeServer, codexServer, launchAsk }
