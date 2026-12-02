import { josa } from '../../josa'

// 도구 서버(MCP) 설정 검사(shared/mcp-servers.ts)
export const mcp = {
  unreadable: '서버 설정을 읽지 못했어요',
  badName: '이름은 영문·숫자·-·_로 40자 안에서 지어 주세요',
  noCommand: '실행할 명령을 적어 주세요',
  badUrl: '주소는 http:// 나 https://로 시작해야 해요',
  notJson: 'JSON으로 읽지 못했어요. 문서의 설정 조각을 그대로 붙여 넣어 주세요',
  noServersKey: '"mcpServers" 아래에 서버 이름별 설정이 있어야 해요',
  empty: '서버가 하나도 없어요',
  // 다른 AI 에 이 보관함 읽기 연결(tauri-api/mcp.ts·components/layout/mcp-connect.tsx)
  connect: {
    title: '다른 AI에서 이 보관함 쓰기',
    intro:
      'Claude Code·Claude 앱·Codex가 이 보관함의 글을 찾아 읽을 수 있게 연결해요. 읽기만 하고 고치지는 않아요.',
    targets: { 'claude-code': 'Claude Code', 'claude-desktop': 'Claude 앱', codex: 'Codex' },
    checking: '확인하는 중…',
    stateThis: '이 보관함과 연결돼 있어요',
    stateAbsent: '연결 안 됨',
    stateOther: (name: string): string => `다른 보관함(${name})과 연결돼 있어요`,
    stateStale: '예전 연결이 남아 있어요 — 다시 연결해 주세요',
    stateMissing: '이 컴퓨터에 설치돼 있지 않아요',
    stateUnreadable: '설정을 읽지 못했어요',
    connectButton: '연결',
    switchButton: '이 보관함으로 바꾸기',
    reconnectButton: '다시 연결',
    disconnectButton: '끊기',
    connecting: '연결하는 중…',
    disconnecting: '끊는 중…',
    connected: {
      'claude-code':
        'Claude Code가 이제 이 보관함을 읽을 수 있어요 — Claude Code를 새로 열면 보여요',
      'claude-desktop':
        'Claude 앱이 이제 이 보관함을 읽을 수 있어요 — Claude 앱을 다시 켜면 보여요',
      codex: 'Codex가 이제 이 보관함을 읽을 수 있어요 — Codex를 새로 열면 보여요'
    },
    disconnected: (name: string): string =>
      `${josa(name, '과/와')} 연결을 끊었어요 — ${josa(name, '을/를')} 다시 열면 반영돼요`,
    already: '이미 이 보관함으로 연결돼 있어요',
    noVault: '연결할 보관함이 없어요 — 보관함을 먼저 열어 주세요',
    noServer: '앱에 연결 도구가 빠져 있어요 — 앱을 다시 설치해 주세요',
    noClaude: 'Claude Code를 찾지 못했어요 — 설정에서 Claude Code를 먼저 설치해 주세요',
    noCodex: 'Codex를 찾지 못했어요 — 설정에서 Codex를 먼저 설치해 주세요',
    noDesktop: '이 컴퓨터에서 Claude 앱을 찾지 못했어요 — Claude 앱을 설치한 뒤 다시 눌러 주세요',
    badConfig: 'Claude 설정 파일을 읽지 못해서 건드리지 않았어요 — 파일을 고친 뒤 다시 눌러 주세요',
    writeFailed: 'Claude 설정을 저장하지 못했어요 — 잠시 뒤 다시 눌러 주세요',
    cliFailed: (name: string): string =>
      `${josa(name, '이/가')} 요청을 받지 못했어요 — 잠시 뒤 다시 눌러 주세요`,
    failed: '연결하지 못했어요 — 잠시 뒤 다시 눌러 주세요'
  }
}
