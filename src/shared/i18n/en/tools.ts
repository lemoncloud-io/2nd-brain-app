import type { tools as ko } from '../ko/tools'

export const tools: typeof ko = {
  mcp: 'Using a connected tool',
  ai: 'Using an AI tool',
  permissionTitle: 'The AI wants to do this — allow it?',
  allowCommand: 'Always allow this command in this chat',
  allowTool: 'Always allow in this chat',
  allowCommandScope:
    "With Always allow, you won't be asked about this same command again in this chat",
  allowToolScope:
    "With Always allow, you won't be asked about this kind of action again in this chat",
  mode: {
    ask: {
      label: 'Ask',
      hint: 'Claude asks before editing files or running commands — except what you already allowed'
    },
    edits: { label: 'Edit files freely', hint: 'Edits files right away without asking' },
    all: {
      label: 'Allow everything',
      hint: 'Claude edits files and runs commands on this computer without asking — files outside the library can change too'
    }
  }
}
