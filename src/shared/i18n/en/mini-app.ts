import type { miniApp as ko } from '../ko/mini-app'

export const miniApp: typeof ko = {
  title: 'Mini apps',
  description:
    'Open small apps kept in your vault in their own window — a mini app cannot reach your documents or this app',
  open: 'Open',
  openLabel: (title) => `Open ${title}`,
  opening: 'Opening…',
  loading: 'Looking for mini apps…',
  empty: 'This vault has no mini apps',
  emptyHint: 'If you got a mini app, put it where its maker told you and reload',
  reload: 'Reload',
  loadFailed: 'Could not read the mini apps — reload to try again',
  broken: 'Mini app that cannot open',
  brokenHint: 'Its files are wrong, so it cannot open — ask its maker for a new copy',
  details: 'Details',
  missing: 'Could not find that mini app — reload the list',
  openFailed: 'Could not open the mini app window — try again',
  problem: {
    missing: 'Its description file is missing',
    tooLarge: 'Its description file is too large',
    notJson: 'Could not read its description file',
    version: 'This app does not know its format — update the app',
    badId: 'Its folder name does not follow the rules',
    idMismatch: 'Its folder name and app name differ',
    badTitle: 'Its name is empty or too long',
    badEntry: 'Its start screen is in the wrong place',
    entryMissing: 'Its start screen file is missing',
    noDist: 'Its screen files are missing',
    unsupportedPermission: (name) => `It asks for a permission that is not supported yet (${name})`,
    notInside: 'Its files point outside the vault'
  }
}
