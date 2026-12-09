import type { guide as ko } from '../ko/guide'

export const guide: typeof ko = {
  title: 'Guide',
  description: "One page for when you're new or need a reminder",
  setupFirst:
    "Setup isn't finished yet. Connect the AI and create a library, then you can follow the steps below.",
  startSetup: 'Start setup',
  flow: {
    title: 'How Doki works',
    lead: 'Add sources and the AI writes wiki drafts. Only what you approve goes into the wiki. Then ask the wiki in chat.',
    sources: {
      title: 'Add sources',
      body: 'Drop files or paste a web address. Added sources wait for a wiki draft.',
      go: 'Go to sources'
    },
    ingest: {
      title: 'Make a wiki draft',
      body: 'The AI reads the waiting sources and drafts wiki pages. It takes a few minutes, and you can do other things meanwhile.',
      go: 'Open wiki draft'
    },
    review: {
      title: 'Approve',
      body: 'Read the drafts and choose which pages to add or leave out. The wiki doesn\'t change until you press "Add to wiki".',
      go: 'Go to approval'
    },
    chat: {
      title: 'Ask in chat',
      body: "Ask about what's in the wiki in your own words. Click one of the pages used under an answer to read the source beside it.",
      go: 'Open chat'
    }
  },
  tour: {
    title: 'A look around',
    open: 'Take the intro tour',
    areas: [
      {
        name: 'Left pane',
        body: 'Files and tags in your library: the Wiki, Originals and Waiting to wikify folders. Knowledge and Settings open from the bottom.'
      },
      {
        name: 'Middle',
        body: 'Where you read and edit the document you picked. Keep several documents open in tabs.'
      },
      {
        name: 'Right pane',
        body: 'Chat, wiki draft, pages used and history tabs. History compares an older version with the current text.'
      },
      {
        name: 'Knowledge',
        body: 'Sources (adding), search, graph (how documents link), check (finding what to fix) and approval in one place.'
      }
    ]
  },
  faq: {
    title: 'Frequently asked questions',
    items: [
      {
        q: 'Why do I need to approve?',
        a: "AI drafts can be wrong or include pages you don't want. Only what you read and choose goes into the wiki; drafts you leave out don't."
      },
      {
        q: 'Can I undo it if I added the wrong thing?',
        a: 'Right after adding, "Undo" on the approval screen takes it back. You can\'t undo it once you\'ve edited a document, made a new wiki draft, or uploaded to GitHub.'
      },
      {
        q: 'Where are my files kept?',
        a: 'In the library folder on this computer. A new library is made in your Documents folder; see its location or switch to another library under Library in Settings.'
      },
      {
        q: 'Can I use it without GitHub?',
        a: 'Yes, GitHub is optional. Connect it to back up the wiki and sources to a private GitHub space and to work with a team.'
      },
      {
        q: 'How does AI usage work?',
        a: "Doki uses your paid Claude or ChatGPT subscription. There's no extra fee, but wiki drafts, chat, and AI checks count against your subscription's usage. You can see what's left in the usage line of the chat pane."
      },
      {
        q: 'Do my files leave this computer?',
        a: 'When the AI reads your sources to answer, that content is sent to the AI service of your subscription. In chat the AI can search the web or open web pages, so what you ask can go out in a search query. If you connect GitHub, the wiki and sources you upload are stored on GitHub too.'
      }
    ]
  }
}
