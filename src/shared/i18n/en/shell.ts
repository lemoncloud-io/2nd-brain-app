import type { shell as ko } from '../ko/shell'

export const shell: typeof ko = {
  sidebarCollapse: 'Collapse sidebar',
  sidebarExpand: 'Expand sidebar',
  sidebarNarrow: 'Collapsed because the window is narrow. Collapse the chat panel to show it again',
  sidebarWidth: 'Sidebar width',
  sidebarViews: 'Sidebar views',
  chatCollapse: 'Collapse chat panel',
  chatExpand: 'Expand chat panel',
  chatPane: 'Chat panel',
  chatPaneWidth: 'Chat panel width',
  sidecar: 'side panel',
  sidecarOpened: (label: string): string => `Opened ${label} in the side panel`,
  resizeValue: (label: string, width: number): string => `${label} ${width} pixels`,
  openTabs: 'Open documents',
  closeTab: (label: string): string => `Close ${label} tab`,
  newTab: 'New tab',
  docOpened: (folder: string): string => `Opened a document in ${folder}`,
  checking: 'Checking…',
  loading: 'Loading…',
  reading: 'Reading…',
  engineMissing: 'Not installed',
  engineConnected: (email: string | null): string => `Connected${email ? ` · ${email}` : ''}`,
  engineLoggedOut: 'Not signed in',
  engineUnknown: 'Connection unknown',
  vaultNotChosen: 'No library yet',
  vaultBroken: (dir: string): string => `${dir} — some folders are missing`,
  vaultSettings: 'Open library settings',
  vaultAt: (dir: string): string => `Library location: ${dir}`,
  change: 'Change',
  tourPill: 'Tour',
  knowledgeHint: "Sources, search, graph, checks, approvals — the things you don't use every day",
  toolsHint: 'Mini apps that come with this library — viewers and work apps',
  appVersion: (version: string): string => `App version: ${version}`,
  vaultPill: {
    solo: 'This PC only',
    synced: 'In sync with team',
    receive: (n: number): string => `${n} to receive`,
    send: (n: number): string => `${n} to send`,
    soloHint: "This library isn't connected to a team repository — it lives on this PC only",
    hint: (repo: string, ahead: number, behind: number, at: string | null): string =>
      `${repo} · ${ahead} to send · ${behind} to receive · ${at === null ? 'not checked yet' : `checked ${at}`}`
  },
  logoMenu: {
    open: 'Doki menu',
    update: 'Check for updates',
    updateOff: "This install doesn't receive updates",
    updateChecking: 'Checking for updates…',
    updateLatest: "You're up to date",
    updateFailed: "Couldn't check · check again",
    updateInstallFailed: "Couldn't install · check again",
    updateDownloading: (percent: number): string => `Downloading new version ${percent}%`,
    updateRestart: (version: string): string => `Restart to use version ${version}`,
    dot: (version: string): string => `Version ${version} is ready`,
    file: 'File',
    view: 'View'
  },
  helpMenu: {
    open: 'Help',
    report: 'Report a problem',
    shortcuts: 'Keyboard shortcuts',
    shortcutsTitle: 'Keyboard shortcuts',
    shortcutsDetail: 'Keys that work anywhere in the app. Some step aside while you edit text.',
    reportTitle: 'Report a problem',
    reportNext:
      'Try again. If it keeps failing, you can also export from Troubleshooting in Settings.',
    reportRetry: 'Try again',
    reportDone: (name: string): string => `Saved as ${name}. Send this file to the team`,
    close: 'Close'
  },
  syncPick: 'Choose in Approvals',
  syncSignIn: 'Sign in from Settings',
  syncConnect: 'Connect a team repository',
  syncRetry: 'Get again',
  syncReceive: 'Get',
  recheck: 'Check again',
  syncPickLabel: 'documents edited by both you and the team',
  syncSignInLabel: 'GitHub needs reconnecting',
  syncReceiveLabel: 'team changes',
  shareFailed: "Couldn't send to the team",
  sharing: 'Sending to the team…',
  shareNothing: 'Choose new documents to send below',
  shareMore: 'Send new edits',
  shareEdits: (n: number): string =>
    `${n} edited ${n === 1 ? 'document' : 'documents'} · ask the team to review`,
  shareOpenHint: 'Opens the GitHub review page in your browser',
  shareOpen: 'Team is reviewing · open',
  shareHeldReview: 'Waiting for approval — your edits go along with it',
  shareHeldPending:
    'Your earlier work is under team review — send new edits here once the review is done',
  shareFiles: (list: string): string => `Pages to send:\n${list}`,
  shareFreshFiles: (list: string): string => `Pages created outside the app:\n${list}`,
  shareWithFresh: (n: number): string => `Also send ${n} new ${n === 1 ? 'document' : 'documents'}`,
  restarting: 'Restarting…',
  restartForUpdate: (version: string): string => `New version ${version} · restart`,
  gate: {
    vaultNone: ['You need a library', 'Create a library to hold your wiki and sources first'],
    vaultInvalid: [
      "Can't open the library",
      'The folder was moved or something is missing. Open it again in Settings. To start over, use Create library in Get started'
    ],
    engineMissing: (name: string): [string, string] => [
      `Install ${name}`,
      name === 'Claude'
        ? 'Follow the one-line install guide in Get started'
        : 'Follow the install guide in Get started, or switch to Claude'
    ],
    engineUnreadable: (name: string): [string, string] => [
      `Reinstall ${name}`,
      "The installed version is too old to check whether you're signed in"
    ],
    engineLoggedOut: (name: string): [string, string] => [
      `Sign in to ${name}`,
      'Sign in with your browser from Get started'
    ],
    engineNoModels: (name: string): [string, string] => [
      `${name} has no models to use yet`,
      'Sign in from the terminal in Get started, or start ollama on this computer'
    ],
    slow: 'Checking is taking a while',
    slowDetail:
      "The app couldn't check the library and AI connection. Check again, or open the library in Settings.",
    toStart: 'Go to Get started',
    toSettings: 'Go to Settings',
    checking:
      'Checking the library and AI connection… If it takes longer than 8 seconds, a Check again button appears'
  },
  setupRead: {
    journey: "Couldn't read your progress",
    remote: "Couldn't read the team repository connection",
    github: "Couldn't read your GitHub sign-in",
    vault: "Couldn't check the library",
    engine: "Couldn't check the AI connection",
    sync: "Couldn't read team changes",
    receive: "Couldn't get team changes"
  },
  nextStart: 'Go to Get started',
  nextIngest: 'Make a wiki draft',
  nextAdd: 'Add sources',
  details: 'Details',
  copied: 'Copied',
  copyFailed: "Couldn't copy. Select the text and copy it yourself",
  clear: 'Clear',
  linkOpenFailed: "Couldn't open this page",
  linkExcerpt: 'Showing the beginning only — click the link to open all of it',
  mediaUnplayable:
    "This computer can't play this format. Use the button below to open it in another app",
  unsavedTitle: 'You have unsaved writing',
  unsavedDetail:
    "If you discard, what you've written is gone for good. To keep it, go back to editing and save",
  keepEditing: 'Keep editing',
  discard: 'Discard',
  revealIn: (app: string): string => `Show in ${app}`,
  fileExplorer: 'File Explorer',
  fileManager: 'file manager',
  palette: {
    title: 'Find documents and commands',
    noCommand: 'No such command',
    noDocs: 'Your library has no documents yet',
    noRecent: 'No recently opened documents. Type a title or some text',
    searchFailed: (error: string): string => `${error} — showing title matches only`,
    commandName: 'Command name',
    inputLabel: 'Document title or text, > for commands',
    inputPlaceholder: 'Document title or text — > for commands',
    commands: 'Commands',
    docs: 'Documents',
    recent: 'Recently opened',
    body: 'In text',
    searchView: (text: string): string => `Find "${text}" in Search`,
    openDoc: 'Open documents'
  }
}
