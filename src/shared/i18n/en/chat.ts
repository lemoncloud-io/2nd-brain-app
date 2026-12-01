import type { chat as ko } from '../ko/chat'

export const chat: typeof ko = {
  copyCode: 'Copy code',
  thinkingActive: 'Thinking',
  thinking: 'Thoughts',
  openPath: (rel: string): string => `Open ${rel}`
}
