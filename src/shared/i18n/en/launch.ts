import type { launch as ko } from '../ko/launch'

export const launch: typeof ko = {
  offer: (title) => `You can open ${title} right away`,
  open: 'Open',
  openLabel: (title) => `Open ${title}`,
  confirmTitle: (title) => `Run ${title}?`,
  byAgent: 'The AI wants to open a tool from this vault.',
  byButton: 'This tool comes with this vault.',
  confirmBody:
    'This runs a program from the vault on this computer. Run it only if you trust this vault — Doki asks again if the tool changes.',
  command: 'Command to run',
  folder: (folder) => `Folder: ${folder}`,
  run: 'Run',
  cancel: 'Cancel',
  starting: (title) => `Starting ${title}…`,
  firstRun: 'The first start can take a few minutes while it downloads what it needs',
  close: 'Close',
  failed: (title) => `Couldn’t open ${title}`,
  problem: {
    unknown: 'This vault has no such tool — get the latest vault and try again',
    noRun: 'Doki can’t start this tool — ask the AI how to open it',
    busy: 'Already opening — wait a moment',
    programMissing:
      'A program this tool needs (Node.js) isn’t installed — install it and try again',
    exited: 'The tool stopped while starting — check the details and try again',
    timeout: 'The tool took too long to respond, so Doki stopped it — try again',
    stopped: 'Doki stopped the tool because the app is closing',
    changed:
      'The tool kept changing while you were asked — try again after the vault finishes updating',
    spawnFailed: 'Couldn’t start the tool — try again',
    tooLarge: 'A tool file is too large to check — let whoever made it know',
    other: 'The tool is set up wrong and can’t open — let whoever made it know'
  }
}
