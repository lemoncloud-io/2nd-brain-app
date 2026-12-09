import type { tour as ko } from '../ko/tour'

export const tour: typeof ko = {
  label: 'Intro tour',
  position: (at, total) => `Step ${at} of ${total}`,
  imageAlt: (title) => `Doki screen — ${title}`,
  skip: 'Skip',
  back: 'Back',
  next: 'Next',
  done: 'Get started',
  vault: {
    title: 'Your library and documents',
    body: "Your library's files are on the left. Read and edit the one you pick in the middle."
  },
  ask: {
    title: 'Ask about a passage',
    body: 'Select text in a document and press "Ask in chat" to send it with your question.'
  },
  team: {
    title: 'Share with your team',
    body: "Connect GitHub to back up your library, get your team's changes and send yours."
  }
}
