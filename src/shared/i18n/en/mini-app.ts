import type { miniApp as ko } from '../ko/mini-app'

export const miniApp: typeof ko = {
  title: 'Mini apps',
  description:
    "Open small apps kept in your library in their own window — a mini app can't reach your documents or this app",
  open: 'Open',
  openLabel: (title) => `Open ${title}`,
  opening: 'Opening…',
  loading: 'Looking for mini apps…',
  empty: 'This library has no mini apps',
  emptyHint: 'If you got a mini app, put it where its maker told you and reload',
  reload: 'Reload',
  loadFailed: "Couldn't read the mini apps — reload to try again",
  broken: "Mini app that can't open",
  brokenHint: "Its files are wrong, so it can't open — ask its maker for a new copy",
  details: 'Details',
  missing: "Couldn't find that mini app — reload the list",
  openFailed: "Couldn't open the mini app window — try again",
  problem: {
    missing: 'Its description file is missing',
    tooLarge: 'Its description file is too large',
    notJson: "Couldn't read its description file",
    version: "This app doesn't recognize its format — update the app",
    badId: "Its folder name doesn't follow the rules",
    idMismatch: "Its folder name and app name don't match",
    badTitle: 'Its name is empty or too long',
    badEntry: 'Its start screen is in the wrong place',
    entryMissing: 'Its start screen file is missing',
    noDist: 'Its screen files are missing',
    unsupportedPermission: (name) => `It asks for a permission that isn't supported yet (${name})`,
    notInside: 'Its files point outside the library'
  }
}
