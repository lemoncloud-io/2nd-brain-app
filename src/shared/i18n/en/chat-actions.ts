import type { chatActions as ko } from '../ko/chat-actions'

export const chatActions: typeof ko = {
  ingest: 'Make a wiki draft',
  review: 'See pages to approve',
  lint: 'Run a check',
  clip: 'Add sources',
  graph: 'Open the graph',
  open: 'Open the document'
}
