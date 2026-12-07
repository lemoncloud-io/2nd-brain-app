import type { verifyDefect as ko } from '../ko/verify-defect'

export const verifyDefect: typeof ko = {
  tabIndent:
    'The info box at the top of the page is off (a line starts with a tab). Open that page and replace the tab with spaces',
  duplicateKey:
    'The info box at the top of the page has the same name twice. Open that page and keep only one',
  listUnderValue:
    'In the info box at the top of the page, a list is attached under an item that already has a value. Open that page and keep only one of them',
  frontmatter:
    "Couldn't read the info box at the top of the page. Open that page and check how it's written",
  nextActionJoined: 'One next-step line holds several items. Put one per line',
  nextActionLong: 'A next-step line is too long. Move the details into the body',
  nextActionShape:
    "Don't group next steps in one field or spread one over several lines. Write a single line, or a list with one per line",
  memoryMissing: 'The library notes the AI should leave are missing. Make the wiki draft again',
  memoryLong: 'The library notes the AI left are too long. Make the wiki draft again',
  memoryRepeated:
    'The library notes the AI left have the same line more than once. Make the wiki draft again',
  memoryLineLong: 'A line in the library notes the AI left is too long. Make the wiki draft again',
  runLogMissing: "This run's progress log wasn't saved. Make the wiki draft again",
  originalChanged: "An original file changed. Originals can't be edited, so undo that change",
  fallback: 'Open the page to check the problem'
}
