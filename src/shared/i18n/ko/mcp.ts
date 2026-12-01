// 도구 서버(MCP) 설정 검사(shared/mcp-servers.ts)
export const mcp = {
  unreadable: '서버 설정을 읽지 못했어요',
  badName: '이름은 영문·숫자·-·_로 40자 안에서 지어 주세요',
  noCommand: '실행할 명령을 적어 주세요',
  badUrl: '주소는 http:// 나 https://로 시작해야 해요',
  notJson: 'JSON으로 읽지 못했어요. 문서의 설정 조각을 그대로 붙여 넣어 주세요',
  noServersKey: '"mcpServers" 아래에 서버 이름별 설정이 있어야 해요',
  empty: '서버가 하나도 없어요',
  // Claude 에 이 보관함 읽기 연결(tauri-api/mcp.ts)
  connect: {
    intro: 'Claude Code나 Claude 앱이 이 보관함의 글을 읽을 수 있게 연결해요.',
    codeButton: 'Claude Code에 연결',
    desktopButton: 'Claude 앱에 연결',
    connecting: '연결하는 중…',
    connectedCode: 'Claude Code가 이제 이 보관함을 읽을 수 있어요 — Claude Code를 새로 열면 보여요',
    connectedDesktop: 'Claude 앱이 이제 이 보관함을 읽을 수 있어요 — Claude 앱을 다시 켜면 보여요',
    already: '이미 이 보관함으로 연결돼 있어요',
    noVault: '연결할 보관함이 없어요 — 보관함을 먼저 열어 주세요',
    noServer: '앱에 연결 도구가 빠져 있어요 — 앱을 다시 설치해 주세요',
    noClaude: 'Claude Code를 찾지 못했어요 — 설정에서 Claude Code를 먼저 설치해 주세요',
    noDesktop: '이 컴퓨터에서는 Claude 앱 설정 자리를 찾지 못했어요',
    badConfig: 'Claude 설정 파일을 읽지 못해서 건드리지 않았어요 — 파일을 고친 뒤 다시 눌러 주세요',
    writeFailed: 'Claude 설정을 저장하지 못했어요 — 잠시 뒤 다시 눌러 주세요',
    cliFailed: 'Claude Code에 연결하지 못했어요 — 잠시 뒤 다시 눌러 주세요',
    failed: '연결하지 못했어요 — 잠시 뒤 다시 눌러 주세요'
  }
}
