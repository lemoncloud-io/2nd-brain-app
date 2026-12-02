import type { mcp as ko } from '../ko/mcp'

export const mcp: typeof ko = {
  unreadable: "Couldn't read the server settings",
  badName: 'Use up to 40 English letters, digits, - or _ for the name',
  noCommand: 'Enter the command to run',
  badUrl: 'The address must start with http:// or https://',
  notJson: "Couldn't read it as JSON. Paste the settings snippet from the docs as is",
  noServersKey: 'Settings for each server name must be under "mcpServers"',
  empty: 'There are no servers',
  connect: {
    title: 'Use this vault from other AI apps',
    intro:
      'Let Claude Code, the Claude app or Codex search and read the notes in this vault. They only read; they never change anything.',
    targets: { 'claude-code': 'Claude Code', 'claude-desktop': 'Claude app', codex: 'Codex' },
    checking: 'Checking…',
    stateThis: 'Connected to this vault',
    stateAbsent: 'Not connected',
    stateOther: (name: string): string => `Connected to another vault (${name})`,
    stateStale: 'An old connection is left — connect again',
    stateMissing: 'Not installed on this computer',
    stateUnreadable: "Couldn't read its settings",
    connectButton: 'Connect',
    switchButton: 'Switch to this vault',
    reconnectButton: 'Connect again',
    disconnectButton: 'Disconnect',
    connecting: 'Connecting…',
    disconnecting: 'Disconnecting…',
    connected: {
      'claude-code':
        'Claude Code can now read this vault — it shows up when you open Claude Code again',
      'claude-desktop':
        'The Claude app can now read this vault — it shows up after you restart the Claude app',
      codex: 'Codex can now read this vault — it shows up when you open Codex again'
    },
    disconnected: (name: string): string =>
      `Disconnected from ${name} — it takes effect when you open ${name} again`,
    already: 'Already connected to this vault',
    noVault: 'No vault to connect — open a vault first',
    noServer: 'The app is missing its connection tool — reinstall the app',
    noClaude: "Couldn't find Claude Code — install Claude Code in Settings first",
    noCodex: "Couldn't find Codex — install Codex in Settings first",
    noDesktop: "Couldn't find the Claude app on this computer — install it and try again",
    badConfig:
      "Couldn't read the Claude settings file, so it was left as is — fix the file and try again",
    writeFailed: "Couldn't save the Claude settings — try again in a moment",
    cliFailed: (name: string): string => `${name} didn't take the request — try again in a moment`,
    failed: "Couldn't connect — try again in a moment"
  }
}
