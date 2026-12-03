import type { prReview as ko } from '../ko/pr-review'

export const prReview: typeof ko = {
  title: 'Team review requests',
  description: 'See the edits your team sent, line by line — approve and merge them on GitHub',
  reload: 'Reload',
  loading: 'Loading review requests…',
  loadingFiles: 'Loading the changed lines…',
  empty: 'No open review requests',
  login: 'Sign in to GitHub to see them — use the team repository field in Settings',
  notLinked: 'This vault is not linked to a team repository — link one in Settings',
  badNumber: 'Could not find that review request — reload the list',
  failed: 'Could not load the review requests — reload to try again',
  back: 'Back to the list',
  openOnGithub: 'GitHub address — copy it into your browser',
  byline: (author, head, base) => `${author} · ${head} → ${base}`,
  draft: 'Draft',
  files: (n) => `${n} changed ${n === 1 ? 'file' : 'files'}`,
  truncated: 'This request is too large, so only the first part shows — see the rest on GitHub',
  tooLarge: 'Too many lines, or not a text file, so it does not show here',
  cut: 'Only the first part of this file shows',
  more: (n) => `Show more lines (${n} left)`,
  showFile: 'Show the changed lines',
  hideFile: 'Hide the changed lines',
  added: 'Added',
  removed: 'Removed',
  counts: (add, del) => `${add} added · ${del} removed`,
  status: { added: 'New file', modified: 'Edited', removed: 'Deleted', renamed: 'Renamed' }
}
