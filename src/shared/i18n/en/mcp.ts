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
    intro: 'Let Claude Code or the Claude app read the notes in this vault.',
    codeButton: 'Connect to Claude Code',
    desktopButton: 'Connect to the Claude app',
    connecting: 'Connecting…',
    connectedCode:
      'Claude Code can now read this vault — it shows up when you open Claude Code again',
    connectedDesktop:
      'The Claude app can now read this vault — it shows up after you restart the Claude app',
    already: 'Already connected to this vault',
    noVault: 'No vault to connect — open a vault first',
    noServer: 'The app is missing its connection tool — reinstall the app',
    noClaude: "Couldn't find Claude Code — install Claude Code in Settings first",
    noDesktop: "Couldn't find where the Claude app keeps its settings on this computer",
    badConfig:
      "Couldn't read the Claude settings file, so it was left as is — fix the file and try again",
    writeFailed: "Couldn't save the Claude settings — try again in a moment",
    cliFailed: "Couldn't connect to Claude Code — try again in a moment",
    failed: "Couldn't connect — try again in a moment"
  }
}
