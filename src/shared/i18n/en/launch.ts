import type { launch as ko } from '../ko/launch'

export const launch: typeof ko = {
  offer: (title) => `You can open ${title} right away`,
  open: 'Open',
  openLabel: (title) => `Open ${title}`,
  confirmTitle: (title) => `Run ${title}?`,
  byAgent: 'The AI wants to open a mini app from this library.',
  byButton: 'This mini app comes with this library.',
  confirmBody:
    'This runs a program from the library on this computer. Run it only if you trust this library — Doki asks again if the mini app changes.',
  command: 'Command to run',
  folder: (folder) => `Folder: ${folder}`,
  run: 'Run',
  cancel: 'Cancel',
  starting: (title) => `Starting ${title}…`,
  firstRun: 'The first start can take a few minutes while it downloads what it needs',
  close: 'Close',
  failed: (title) => `Couldn't open ${title}`,
  windowFailed: "Couldn't open the mini app window — try again",
  view: {
    title: 'Mini apps',
    description:
      'Open the mini apps that come with your library — Doki asks before it runs one for the first time',
    reload: 'Reload',
    empty: 'This library has no mini apps to open',
    emptyHint: 'When the person who made the library adds mini apps, they show up here',
    viaChat: 'Open in chat',
    viaChatHint:
      "Doki can't start this mini app by itself — this puts the request in the chat for the AI",
    appsIn: (title) => `Apps in ${title}`
  },
  problem: {
    unknown: 'This library has no such mini app — update the library and try again',
    noRun: "Doki can't start this mini app — ask the AI how to open it",
    busy: 'Already opening — wait a moment',
    programMissing:
      "A program this mini app needs (Node.js) isn't installed — install it and try again",
    exited: 'The mini app stopped while starting — check the details and try again',
    timeout: 'The mini app took too long to respond, so Doki stopped it — try again',
    stopped: 'Doki stopped the mini app because Doki is closing',
    changed:
      'The mini app kept changing while Doki was checking it — try again after the library finishes updating',
    spawnFailed: "Couldn't start the mini app — try again",
    tooLarge: 'A mini app file is too large to check — let whoever made it know',
    other: "The mini app is set up wrong and can't open — let whoever made it know"
  }
}
