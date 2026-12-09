// README 스크린샷용 데모 보관함(?demo=en|ko) — 학습·기억·노트 방법을 모은 가상의 개인 위키.
// 공개된 일반 지식만 담는다 — 실제 사용자 자료가 들어가지 않는다. 찍는 스크립트 = scripts/capture-readme-shots.mjs
// ui-hangul-ignore: 데모 보관함 본문(화면 문구 아님)
import type { ReviewPage } from '../../src/shared/ipc/bindings'

export type DemoLang = 'en' | 'ko'

/** 보관함 이름은 폴더 이름이다 */
export const DEMO_VAULT_DIR: Record<DemoLang, string> = {
  en: '/Users/me/Documents/Learning Wiki',
  ko: '/Users/me/Documents/공부 위키'
}

type Kind = 'topic' | 'concept' | 'person' | 'source'
type Entry = {
  slug: string
  kind: Kind
  tags: string[]
  en: [title: string, summary: string]
  ko: [title: string, summary: string]
  links: string[]
}

const E = (
  slug: string,
  kind: Kind,
  tags: string[],
  en: [string, string],
  ko: [string, string],
  links: string[]
): Entry => ({ slug, kind, tags, en, ko, links })

const ENTRIES: Entry[] = [
  E(
    'learning-science',
    'topic',
    ['learning'],
    [
      'Learning Science',
      'Hub for what research says about learning that lasts: spacing, retrieval and effortful practice beat rereading.'
    ],
    [
      '학습 과학',
      '오래 가는 학습에 대해 연구가 말하는 것의 허브. 간격·인출·애쓰는 연습이 다시 읽기보다 낫다.'
    ],
    [
      'spaced-repetition',
      'retrieval-practice',
      'interleaving',
      'desirable-difficulties',
      'elaboration',
      'dual-coding',
      'generation-effect',
      'metacognition',
      'make-it-stick',
      'robert-bjork'
    ]
  ),
  E(
    'memory',
    'topic',
    ['memory'],
    [
      'Memory',
      'Hub for how memories form, fade and come back: working memory, long-term memory, consolidation and forgetting.'
    ],
    ['기억', '기억이 생기고, 흐려지고, 되살아나는 방식의 허브. 작업 기억·장기 기억·공고화·망각.'],
    [
      'working-memory',
      'long-term-memory',
      'forgetting-curve',
      'chunking',
      'cognitive-load',
      'sleep-and-memory',
      'hermann-ebbinghaus'
    ]
  ),
  E(
    'note-taking',
    'topic',
    ['notes'],
    [
      'Note-Taking',
      'Hub for turning reading into notes you can reuse: atomic notes, links and a system that compounds.'
    ],
    [
      '노트 쓰기',
      '읽은 것을 다시 쓸 수 있는 노트로 바꾸는 방법의 허브. 원자 노트, 링크, 쌓일수록 커지는 체계.'
    ],
    [
      'zettelkasten',
      'atomic-notes',
      'evergreen-notes',
      'progressive-summarization',
      'para-method',
      'second-brain',
      'how-to-take-smart-notes',
      'niklas-luhmann',
      'andy-matuschak'
    ]
  ),
  E(
    'focus',
    'topic',
    ['focus'],
    [
      'Focus and Deep Work',
      'Hub for protecting attention: deep work, time blocking, flow and the cost of switching.'
    ],
    ['집중과 딥 워크', '주의를 지키는 방법의 허브. 딥 워크, 타임 블로킹, 몰입, 전환 비용.'],
    [
      'deep-work',
      'time-blocking',
      'flow-state',
      'pomodoro',
      'attention-residue',
      'deep-work-book',
      'cal-newport'
    ]
  ),
  E(
    'reading',
    'topic',
    ['reading'],
    [
      'Reading Well',
      'Hub for reading to understand rather than to finish: levels of reading, questions and notes in the margin.'
    ],
    ['잘 읽기', '끝내려고가 아니라 이해하려고 읽는 방법의 허브. 읽기의 단계, 질문, 여백의 메모.'],
    [
      'active-reading',
      'syntopical-reading',
      'feynman-technique',
      'how-to-read-a-book',
      'mortimer-adler'
    ]
  ),
  E(
    'expertise',
    'topic',
    ['practice'],
    [
      'Building Expertise',
      'Hub for getting better at hard things: deliberate practice, feedback and mental models.'
    ],
    ['전문성 쌓기', '어려운 일을 더 잘하게 되는 방법의 허브. 의도적 연습, 피드백, 멘탈 모델.'],
    ['deliberate-practice', 'mental-models', 'growth-mindset', 'peak', 'k-anders-ericsson']
  ),

  E(
    'retrieval-practice',
    'concept',
    ['learning', 'memory'],
    [
      'Retrieval Practice',
      'Pulling an answer out of memory strengthens it more than looking at it again. Flashcards and self-quizzes work because of this.'
    ],
    [
      '인출 연습',
      '답을 다시 보는 것보다 기억에서 꺼내는 것이 기억을 더 단단하게 한다. 플래시카드와 스스로 퀴즈가 통하는 이유.'
    ],
    ['testing-effect', 'spaced-repetition', 'illusion-of-competence', 'learning-science']
  ),
  E(
    'testing-effect',
    'concept',
    ['learning'],
    [
      'Testing Effect',
      'Taking a test on material improves later recall more than restudying it (Roediger and Karpicke, 2006).'
    ],
    [
      '시험 효과',
      '같은 시간을 다시 공부하는 것보다 시험을 보는 쪽이 나중 기억을 더 높인다(Roediger·Karpicke, 2006).'
    ],
    ['retrieval-practice', 'make-it-stick']
  ),
  E(
    'forgetting-curve',
    'concept',
    ['memory'],
    [
      'Forgetting Curve',
      'Ebbinghaus measured how quickly unreviewed material fades: steeply at first, then more slowly.'
    ],
    [
      '망각 곡선',
      '에빙하우스가 잰, 복습하지 않은 내용이 사라지는 속도. 처음에 가파르고 점점 완만해진다.'
    ],
    ['hermann-ebbinghaus', 'spaced-repetition', 'memory']
  ),
  E(
    'interleaving',
    'concept',
    ['learning'],
    [
      'Interleaving',
      'Mixing different kinds of problems in one session feels harder than blocking them, and it transfers better.'
    ],
    [
      '섞어 연습하기',
      '한 번에 여러 종류의 문제를 섞는 연습. 한 종류씩 묶을 때보다 어렵게 느껴지지만 더 잘 옮겨 간다.'
    ],
    ['desirable-difficulties', 'deliberate-practice']
  ),
  E(
    'desirable-difficulties',
    'concept',
    ['learning'],
    [
      'Desirable Difficulties',
      "Robert Bjork's term for obstacles that slow learning down now but make it stick: spacing, interleaving, testing."
    ],
    [
      '바람직한 어려움',
      '지금은 학습을 느리게 하지만 오래 남게 하는 장애물을 가리키는 로버트 비요크의 말. 간격·섞기·시험.'
    ],
    ['robert-bjork', 'interleaving', 'spaced-repetition', 'retrieval-practice']
  ),
  E(
    'elaboration',
    'concept',
    ['learning'],
    [
      'Elaboration',
      'Explaining new ideas in your own words and tying them to what you already know.'
    ],
    ['정교화', '새 생각을 내 말로 설명하고 이미 아는 것과 잇는 일.'],
    ['feynman-technique', 'generation-effect']
  ),
  E(
    'dual-coding',
    'concept',
    ['learning'],
    [
      'Dual Coding',
      "Allan Paivio's idea that words and pictures are stored in two channels, so combining them aids recall."
    ],
    [
      '이중 부호화',
      '말과 그림이 서로 다른 두 통로에 저장된다는 앨런 파이비오의 생각. 둘을 함께 쓰면 더 잘 떠오른다.'
    ],
    ['working-memory']
  ),
  E(
    'generation-effect',
    'concept',
    ['learning'],
    [
      'Generation Effect',
      'Information you produce yourself is remembered better than information you only read (Slamecka and Graf, 1978).'
    ],
    [
      '생성 효과',
      '읽기만 한 정보보다 스스로 만들어 낸 정보가 더 잘 기억된다(Slamecka·Graf, 1978).'
    ],
    ['elaboration', 'retrieval-practice']
  ),
  E(
    'illusion-of-competence',
    'concept',
    ['learning'],
    [
      'Illusion of Competence',
      'Rereading and highlighting feel productive because the text looks familiar, not because you can recall it.'
    ],
    [
      '아는 것 같은 착각',
      '다시 읽기와 밑줄이 뿌듯한 것은 글이 익숙해 보여서이지 떠올릴 수 있어서가 아니다.'
    ],
    ['metacognition', 'retrieval-practice']
  ),
  E(
    'metacognition',
    'concept',
    ['learning'],
    ['Metacognition', "Knowing what you know and what you don't; calibrating it with self-tests."],
    ['메타인지', '내가 무엇을 알고 무엇을 모르는지 아는 것. 스스로 시험으로 맞춘다.'],
    ['illusion-of-competence', 'feynman-technique']
  ),
  E(
    'working-memory',
    'concept',
    ['memory'],
    [
      'Working Memory',
      'The small, short-lived workspace where you hold and juggle a few items at once.'
    ],
    ['작업 기억', '몇 가지를 잠깐 붙잡고 다루는 작고 짧은 작업대.'],
    ['chunking', 'cognitive-load', 'long-term-memory']
  ),
  E(
    'long-term-memory',
    'concept',
    ['memory'],
    [
      'Long-Term Memory',
      'Durable storage with no practical limit; the bottleneck is getting things in and back out.'
    ],
    ['장기 기억', '사실상 한계가 없는 오래 가는 저장소. 병목은 넣고 다시 꺼내는 일이다.'],
    ['working-memory', 'sleep-and-memory', 'retrieval-practice']
  ),
  E(
    'chunking',
    'concept',
    ['memory'],
    [
      'Chunking',
      'Grouping items into meaningful units so working memory can hold more (Miller, 1956).'
    ],
    ['청킹', '여러 항목을 뜻 있는 덩어리로 묶어 작업 기억이 더 많이 붙잡게 하는 것(Miller, 1956).'],
    ['working-memory', 'mental-models']
  ),
  E(
    'cognitive-load',
    'concept',
    ['memory'],
    [
      'Cognitive Load',
      "John Sweller's theory that instruction fails when it overloads working memory."
    ],
    ['인지 부하', '가르침이 작업 기억을 넘치게 하면 실패한다는 존 스웰러의 이론.'],
    ['working-memory', 'chunking']
  ),
  E(
    'sleep-and-memory',
    'concept',
    ['memory'],
    [
      'Sleep and Memory',
      'Sleep consolidates what you learned during the day; cramming all night trades recall for hours.'
    ],
    ['잠과 기억', '잠이 낮에 배운 것을 굳힌다. 밤샘 벼락치기는 시간을 얻고 기억을 잃는다.'],
    ['long-term-memory', 'memory']
  ),
  E(
    'zettelkasten',
    'concept',
    ['notes'],
    [
      'Zettelkasten',
      "Niklas Luhmann's slip-box: one idea per card, each card linked to others by number."
    ],
    ['제텔카스텐', '니클라스 루만의 메모 상자. 카드 한 장에 생각 하나, 카드끼리 번호로 잇는다.'],
    ['niklas-luhmann', 'atomic-notes', 'how-to-take-smart-notes', 'evergreen-notes']
  ),
  E(
    'atomic-notes',
    'concept',
    ['notes'],
    [
      'Atomic Notes',
      'A note that holds exactly one idea, so it can be linked and reused anywhere.'
    ],
    ['원자 노트', '생각을 딱 하나만 담아 어디에든 잇고 다시 쓸 수 있는 노트.'],
    ['zettelkasten', 'evergreen-notes']
  ),
  E(
    'evergreen-notes',
    'concept',
    ['notes'],
    [
      'Evergreen Notes',
      "Andy Matuschak's notes written to evolve and accumulate across projects, titled as claims."
    ],
    ['상록 노트', '프로젝트를 넘어 자라고 쌓이도록 쓰는 앤디 마투샥의 노트. 제목을 주장으로 단다.'],
    ['andy-matuschak', 'atomic-notes']
  ),
  E(
    'progressive-summarization',
    'concept',
    ['notes'],
    [
      'Progressive Summarization',
      "Tiago Forte's layers of highlighting so a note can be skimmed in seconds later."
    ],
    ['점진적 요약', '나중에 몇 초 만에 훑을 수 있도록 층층이 강조하는 티아고 포르테의 방법.'],
    ['tiago-forte', 'second-brain']
  ),
  E(
    'para-method',
    'concept',
    ['notes'],
    ['PARA Method', 'Organize by actionability: Projects, Areas, Resources, Archives.'],
    ['PARA', '실행 가능성으로 정리한다. 프로젝트·영역·자료·보관.'],
    ['tiago-forte', 'second-brain']
  ),
  E(
    'second-brain',
    'concept',
    ['notes'],
    [
      'Second Brain',
      'An external system that captures and connects what you learn so your head is free to think.'
    ],
    ['세컨드 브레인', '배운 것을 담고 이어 머리를 생각하는 데 쓰게 하는 바깥 체계.'],
    ['building-a-second-brain', 'para-method', 'progressive-summarization', 'zettelkasten']
  ),
  E(
    'deep-work',
    'concept',
    ['focus'],
    ['Deep Work', 'Distraction-free concentration that pushes your abilities to their limit.'],
    ['딥 워크', '방해 없이 능력의 끝까지 밀어붙이는 집중.'],
    ['cal-newport', 'deep-work-book', 'attention-residue', 'time-blocking']
  ),
  E(
    'time-blocking',
    'concept',
    ['focus'],
    ['Time Blocking', 'Giving every hour of the workday a job in advance.'],
    ['타임 블로킹', '하루의 모든 시간에 미리 할 일을 정해 두는 것.'],
    ['deep-work', 'pomodoro']
  ),
  E(
    'flow-state',
    'concept',
    ['focus'],
    ['Flow', "Csikszentmihalyi's state of full absorption when challenge and skill are balanced."],
    ['몰입', '어려움과 실력이 맞을 때 완전히 빠져드는 상태(칙센트미하이).'],
    ['deep-work', 'deliberate-practice']
  ),
  E(
    'pomodoro',
    'concept',
    ['focus'],
    ['Pomodoro Technique', "Francesco Cirillo's 25-minute work sprints with short breaks."],
    ['포모도로', '25분 일하고 짧게 쉬는 프란체스코 치릴로의 방법.'],
    ['time-blocking']
  ),
  E(
    'attention-residue',
    'concept',
    ['focus'],
    [
      'Attention Residue',
      'Part of your attention stays on the last task after you switch (Sophie Leroy, 2009).'
    ],
    ['주의 잔여', '일을 바꾼 뒤에도 주의 일부가 앞 일에 남는다(Sophie Leroy, 2009).'],
    ['deep-work']
  ),
  E(
    'active-reading',
    'concept',
    ['reading'],
    [
      'Active Reading',
      'Reading with questions, a pencil and the goal of explaining the book back.'
    ],
    ['능동적 읽기', '질문과 연필을 들고, 책을 다시 설명할 생각으로 읽기.'],
    ['how-to-read-a-book', 'elaboration', 'progressive-summarization']
  ),
  E(
    'syntopical-reading',
    'concept',
    ['reading'],
    [
      'Syntopical Reading',
      "Adler's highest level: reading several books on one subject against each other."
    ],
    ['신토피컬 읽기', '한 주제의 여러 책을 서로 맞대어 읽는, 애들러가 말한 가장 높은 단계.'],
    ['how-to-read-a-book', 'mortimer-adler']
  ),
  E(
    'feynman-technique',
    'concept',
    ['reading', 'learning'],
    ['Feynman Technique', 'Explain the idea simply, find the gaps, go back to the source, repeat.'],
    ['파인먼 기법', '쉽게 설명해 보고, 막히는 곳을 찾고, 원문으로 돌아가길 되풀이한다.'],
    ['richard-feynman', 'elaboration', 'metacognition']
  ),
  E(
    'deliberate-practice',
    'concept',
    ['practice'],
    [
      'Deliberate Practice',
      'Focused practice on specific weaknesses with immediate feedback, usually guided by a coach.'
    ],
    ['의도적 연습', '약점 하나에 집중하고 바로 피드백을 받는 연습. 보통 코치가 이끈다.'],
    ['k-anders-ericsson', 'peak', 'mental-models']
  ),
  E(
    'mental-models',
    'concept',
    ['practice'],
    [
      'Mental Models',
      'The internal representations experts build that let them see patterns quickly.'
    ],
    ['멘탈 모델', '전문가가 쌓아 패턴을 빨리 보게 하는 머릿속 표상.'],
    ['chunking', 'deliberate-practice']
  ),
  E(
    'growth-mindset',
    'concept',
    ['practice'],
    [
      'Growth Mindset',
      'The belief that ability grows with effort; it changes how people respond to failure.'
    ],
    ['성장 마인드셋', '능력이 노력으로 자란다는 믿음. 실패를 대하는 방식을 바꾼다.'],
    ['deliberate-practice']
  ),
  E(
    'leitner-system',
    'concept',
    ['memory', 'tools'],
    [
      'Leitner System',
      "Sebastian Leitner's flashcard boxes: cards you know move to boxes reviewed less often."
    ],
    [
      '라이트너 상자',
      '제바스티안 라이트너의 플래시카드 상자. 아는 카드는 덜 자주 보는 상자로 옮긴다.'
    ],
    ['spaced-repetition', 'anki']
  ),
  E(
    'anki',
    'concept',
    ['tools'],
    ['Anki', 'A free flashcard app that schedules reviews with a spaced repetition algorithm.'],
    ['Anki', '간격 반복 알고리즘으로 복습 날짜를 잡는 무료 플래시카드 앱.'],
    ['spaced-repetition', 'leitner-system']
  ),

  E(
    'hermann-ebbinghaus',
    'person',
    ['people'],
    [
      'Hermann Ebbinghaus',
      'German psychologist who tested his own memory with nonsense syllables and published the forgetting curve in 1885.'
    ],
    [
      '헤르만 에빙하우스',
      '뜻 없는 음절로 자기 기억을 시험해 1885년 망각 곡선을 펴낸 독일 심리학자.'
    ],
    ['forgetting-curve']
  ),
  E(
    'robert-bjork',
    'person',
    ['people'],
    ['Robert Bjork', 'UCLA psychologist who coined "desirable difficulties".'],
    ['로버트 비요크', '"바람직한 어려움"이라는 말을 만든 UCLA 심리학자.'],
    ['desirable-difficulties']
  ),
  E(
    'niklas-luhmann',
    'person',
    ['people'],
    [
      'Niklas Luhmann',
      'German sociologist whose slip-box of about 90,000 cards fed dozens of books.'
    ],
    ['니클라스 루만', '9만 장쯤 되는 메모 상자로 수십 권의 책을 쓴 독일 사회학자.'],
    ['zettelkasten']
  ),
  E(
    'andy-matuschak',
    'person',
    ['people'],
    [
      'Andy Matuschak',
      'Researcher who writes about tools for thought and keeps his evergreen notes in public.'
    ],
    ['앤디 마투샥', '생각의 도구를 연구하고 상록 노트를 공개로 쓰는 연구자.'],
    ['evergreen-notes']
  ),
  E(
    'tiago-forte',
    'person',
    ['people'],
    ['Tiago Forte', 'Author of Building a Second Brain and the PARA method.'],
    ['티아고 포르테', '『세컨드 브레인』과 PARA 를 만든 저자.'],
    ['building-a-second-brain', 'para-method']
  ),
  E(
    'cal-newport',
    'person',
    ['people'],
    ['Cal Newport', 'Computer scientist and author of Deep Work.'],
    ['칼 뉴포트', '컴퓨터 과학자이자 『딥 워크』의 저자.'],
    ['deep-work-book']
  ),
  E(
    'mortimer-adler',
    'person',
    ['people'],
    ['Mortimer Adler', 'Philosopher who wrote How to Read a Book.'],
    ['모티머 애들러', '『독서의 기술』을 쓴 철학자.'],
    ['how-to-read-a-book']
  ),
  E(
    'richard-feynman',
    'person',
    ['people'],
    ['Richard Feynman', 'Physicist known for explaining hard ideas in plain words.'],
    ['리처드 파인먼', '어려운 생각을 쉬운 말로 설명한 것으로 이름난 물리학자.'],
    ['feynman-technique']
  ),
  E(
    'k-anders-ericsson',
    'person',
    ['people'],
    ['K. Anders Ericsson', 'Psychologist who studied expert performance and deliberate practice.'],
    ['안데르스 에릭슨', '전문가의 수행과 의도적 연습을 연구한 심리학자.'],
    ['deliberate-practice', 'peak']
  ),

  E(
    'make-it-stick',
    'source',
    ['books'],
    ['Make It Stick (2014)', 'Brown, Roediger and McDaniel on the science of successful learning.'],
    ['어떻게 공부할 것인가 (2014)', '브라운·로디거·맥대니얼이 쓴 성공적인 학습의 과학.'],
    ['retrieval-practice', 'interleaving', 'desirable-difficulties', 'illusion-of-competence']
  ),
  E(
    'how-to-take-smart-notes',
    'source',
    ['books'],
    ['How to Take Smart Notes (2017)', 'Sönke Ahrens on the Zettelkasten as a writing system.'],
    ['제텔카스텐 (2017)', '죙케 아렌스가 쓴, 글쓰기 체계로서의 제텔카스텐.'],
    ['zettelkasten', 'niklas-luhmann', 'atomic-notes']
  ),
  E(
    'deep-work-book',
    'source',
    ['books'],
    ['Deep Work (2016)', "Cal Newport's rules for focused success in a distracted world."],
    ['딥 워크 (2016)', '산만한 세상에서 집중해 성과를 내는 칼 뉴포트의 규칙.'],
    ['deep-work', 'time-blocking', 'attention-residue']
  ),
  E(
    'building-a-second-brain',
    'source',
    ['books'],
    [
      'Building a Second Brain (2022)',
      "Tiago Forte's method for capturing, organizing and using what you learn."
    ],
    ['세컨드 브레인 (2022)', '배운 것을 담고, 정리하고, 쓰는 티아고 포르테의 방법.'],
    ['second-brain', 'para-method', 'progressive-summarization']
  ),
  E(
    'how-to-read-a-book',
    'source',
    ['books'],
    [
      'How to Read a Book (1940)',
      "Mortimer Adler's guide to the levels of reading, revised with Charles Van Doren in 1972."
    ],
    [
      '독서의 기술 (1940)',
      '읽기의 단계를 다룬 모티머 애들러의 안내서. 1972년 찰스 반 도렌과 고쳐 썼다.'
    ],
    ['active-reading', 'syntopical-reading']
  ),
  E(
    'peak',
    'source',
    ['books'],
    ['Peak (2016)', 'Ericsson and Pool on the science of expertise.'],
    ['1만 시간의 재발견 (2016)', '에릭슨과 풀이 쓴 전문성의 과학.'],
    ['deliberate-practice', 'mental-models']
  )
]

const TITLES = new Map(ENTRIES.map((e) => [e.slug, e]))
const titleIn = (slug: string, lang: DemoLang): string => {
  if (slug === 'spaced-repetition') return lang === 'en' ? 'Spaced Repetition' : '간격 반복'
  return TITLES.get(slug)?.[lang][0] ?? slug
}
const link = (slug: string, lang: DemoLang): string =>
  '[[' + slug + '|' + titleIn(slug, lang) + ']]'

const HEAD: Record<DemoLang, Record<Kind | 'summary' | 'links', string>> = {
  en: {
    topic: 'topic',
    concept: 'concept',
    person: 'person',
    source: 'source',
    summary: 'Summary',
    links: 'Connections'
  },
  ko: {
    topic: 'topic',
    concept: 'concept',
    person: 'person',
    source: 'source',
    summary: '요약',
    links: '연결'
  }
}

const page = (e: Entry, lang: DemoLang, day: number): string => {
  const [title, summary] = e[lang]
  return [
    '---',
    'type: ' + e.kind,
    'status: stable',
    'created: 2026-11-' + String(day).padStart(2, '0'),
    'tags: [' + e.tags.join(', ') + ']',
    '---',
    '',
    '# ' + title,
    '',
    '## ' + HEAD[lang].summary,
    '',
    summary,
    '',
    '## ' + HEAD[lang].links,
    '',
    ...e.links.map((s) => '- ' + link(s, lang)),
    ''
  ].join('\n')
}

/** 스크린샷의 본문 페이지 — 나머지는 요약·연결만 있는 짧은 페이지다 */
const SPACED: Record<DemoLang, string> = {
  en: `---
type: concept
status: stable
created: 2026-11-04
updated: 2026-12-08
tags: [learning, memory]
---

# Spaced Repetition

## Summary

Review material at **growing intervals** instead of cramming it in one sitting. Each review lands just as
the memory starts to fade, so recall takes effort, and that effort is what makes the memory last.
It is the practical answer to the ${link('forgetting-curve', 'en')} and works best combined with ${link('retrieval-practice', 'en')}.

## How it works

1. Learn the item once, then test yourself instead of rereading.
2. Got it right? Push the next review further out (1 day, 3 days, a week, a month).
3. Got it wrong? Bring it back to a short interval.

Paper flashcards do this with the ${link('leitner-system', 'en')}; apps like ${link('anki', 'en')} schedule it for you.

## Why it feels wrong

Spacing is one of the ${link('desirable-difficulties', 'en')}: it is slower and harder in the moment than cramming,
so it feels less effective than it is. Cramming feels like mastery, but that feeling is an ${link('illusion-of-competence', 'en')}.

## Connections

- ${link('learning-science', 'en')}
- ${link('memory', 'en')}
- ${link('hermann-ebbinghaus', 'en')}
- ${link('make-it-stick', 'en')}
`,
  ko: `---
type: concept
status: stable
created: 2026-11-04
updated: 2026-12-08
tags: [learning, memory]
---

# 간격 반복

## 요약

한 번에 몰아 외우지 않고 **점점 벌어지는 간격**으로 다시 본다. 기억이 흐려지기 시작할 즈음 복습하니
떠올리는 데 힘이 들고, 그 힘이 기억을 오래 가게 한다. ${link('forgetting-curve', 'ko')}에 대한 실용적인 답이고,
${link('retrieval-practice', 'ko')}과 함께 쓸 때 가장 잘 통한다.

## 하는 법

1. 한 번 익힌 뒤에는 다시 읽지 말고 스스로 시험한다.
2. 맞혔으면 다음 복습을 더 뒤로 미룬다(1일, 3일, 1주, 1달).
3. 틀렸으면 짧은 간격으로 되돌린다.

종이 카드로는 ${link('leitner-system', 'ko')}가 이 일을 하고, ${link('anki', 'ko')} 같은 앱은 날짜를 대신 잡아 준다.

## 왜 효과 없어 보일까

간격 두기는 ${link('desirable-difficulties', 'ko')}이다. 몰아서 할 때보다 그 순간엔 느리고 어려워서
덜 효과적으로 느껴진다. 몰아서 외우면 다 아는 것 같지만, 그 느낌은 ${link('illusion-of-competence', 'ko')}이다.

## 연결

- ${link('learning-science', 'ko')}
- ${link('memory', 'ko')}
- ${link('hermann-ebbinghaus', 'ko')}
- ${link('make-it-stick', 'ko')}
`
}

const INDEX: Record<DemoLang, [string, string]> = {
  en: ['Wiki Index', 'A personal wiki on learning, memory, notes and focus.'],
  ko: ['위키 목차', '학습·기억·노트·집중을 모은 개인 위키.']
}

const OTHER: Record<DemoLang, [string, string][]> = {
  en: [
    ['AGENTS.md', '# Vault guide\n\nThe AI reads this before it works in the vault.\n'],
    [
      'raw/make-it-stick-notes.md',
      '# Make It Stick: reading notes\n\nChapter notes on retrieval, spacing and interleaving.\n'
    ],
    [
      'raw/deep-work-highlights.md',
      '# Deep Work highlights\n\nHighlights exported from my e-reader.\n'
    ],
    [
      'areas/daily/2026-12-08.md',
      "# 2026-12-08\n\n- [ ] Review this week's flashcards\n- [x] Finish chapter 4 of Peak\n"
    ],
    [
      'Clippings/why-we-sleep-and-remember.md',
      '# Why we sleep and remember\n\nAn article on how sleep consolidates memory.\n'
    ]
  ],
  ko: [
    ['AGENTS.md', '# 보관함 안내\n\nAI 가 보관함에서 일하기 전에 읽는 글.\n'],
    [
      'raw/make-it-stick-notes.md',
      '# 어떻게 공부할 것인가 — 읽은 메모\n\n인출·간격·섞기에 대한 장별 메모.\n'
    ],
    ['raw/deep-work-highlights.md', '# 딥 워크 밑줄\n\n전자책에서 내보낸 밑줄.\n'],
    [
      'areas/daily/2026-12-08.md',
      '# 2026-12-08\n\n- [ ] 이번 주 플래시카드 복습\n- [x] 『1만 시간의 재발견』 4장 끝내기\n'
    ],
    [
      'Clippings/why-we-sleep-and-remember.md',
      '# 잠과 기억\n\n잠이 기억을 굳히는 방식에 대한 기사.\n'
    ]
  ]
}

export const demoFiles = (lang: DemoLang): [string, string][] => {
  const index = [
    '# ' + INDEX[lang][0],
    '',
    INDEX[lang][1],
    '',
    ...ENTRIES.filter((e) => e.kind === 'topic').map((e) => '- ' + link(e.slug, lang))
  ].join('\n')
  return [
    ...OTHER[lang],
    ['wiki/INDEX.md', index + '\n'],
    ['wiki/spaced-repetition.md', SPACED[lang]],
    ...ENTRIES.map((e, i): [string, string] => [
      'wiki/' + e.slug + '.md',
      page(e, lang, 1 + (i % 28))
    ])
  ]
}

/** 채팅 칸의 데모 답 — 질문은 스크립트가 넣고, 답은 이 글과 참고 페이지로 온다 */
export const demoAnswer = (lang: DemoLang): { text: string; refs: string[] } => ({
  refs: ['wiki/spaced-repetition.md', 'wiki/retrieval-practice.md', 'wiki/forgetting-curve.md'],
  text:
    lang === 'en'
      ? [
          'Your wiki points to two habits that work together:',
          '',
          "1. **Test, don't reread.** Close the notes and write down what you remember first. Pulling it out of memory is what strengthens it (Retrieval Practice).",
          '2. **Space it out.** Review tomorrow, then in 3 days, then next week. Each review lands as the memory starts to fade (Spaced Repetition).',
          '',
          "Want me to turn this week's reading notes into flashcard questions in today's note?"
        ].join('\n')
      : [
          '위키에 따르면 함께 쓰면 좋은 습관이 둘 있어요.',
          '',
          '1. **다시 읽지 말고 시험하기.** 노트를 덮고 기억나는 것부터 적어 보세요. 기억에서 꺼내는 일이 기억을 단단하게 해요(인출 연습).',
          '2. **간격 두기.** 내일, 3일 뒤, 다음 주에 다시 보세요. 기억이 흐려질 즈음 복습하게 돼요(간격 반복).',
          '',
          '이번 주 읽은 메모를 오늘 노트에 플래시카드 질문으로 바꿔 드릴까요?'
        ].join('\n')
})

/** 승인 화면의 데모 초안 — Clippings 의 잠 기사로 쓴 위키 페이지 */
export const demoDraft = (lang: DemoLang): { pages: ReviewPage[]; texts: [string, string][] } => {
  const consolidation =
    lang === 'en'
      ? '# Memory Consolidation\n\n## Summary\n\nNew memories are fragile at first and are stabilized over time, much of it during sleep.\n\n## Connections\n\n- ' +
        link('sleep-and-memory', 'en') +
        '\n- ' +
        link('long-term-memory', 'en') +
        '\n'
      : '# 기억 공고화\n\n## 요약\n\n새 기억은 처음엔 약하고, 시간이 지나며 굳는다. 그 상당 부분이 잠자는 동안 일어난다.\n\n## 연결\n\n- ' +
        link('sleep-and-memory', 'ko') +
        '\n- ' +
        link('long-term-memory', 'ko') +
        '\n'
  const naps =
    lang === 'en'
      ? '# Naps and Learning\n\n## Summary\n\nA short nap after study can protect what was just learned.\n\n## Connections\n\n- ' +
        link('sleep-and-memory', 'en') +
        '\n'
      : '# 낮잠과 학습\n\n## 요약\n\n공부 뒤 짧은 낮잠이 방금 배운 것을 지켜 줄 수 있다.\n\n## 연결\n\n- ' +
        link('sleep-and-memory', 'ko') +
        '\n'
  const sleep = ENTRIES.find((e) => e.slug === 'sleep-and-memory')!
  return {
    pages: [
      {
        path: 'wiki/memory-consolidation.md',
        slug: 'memory-consolidation',
        status: 'added',
        edited: false
      },
      {
        path: 'wiki/naps-and-learning.md',
        slug: 'naps-and-learning',
        status: 'added',
        edited: false
      },
      {
        path: 'wiki/sleep-and-memory.md',
        slug: 'sleep-and-memory',
        status: 'modified',
        edited: false
      }
    ],
    texts: [
      ['wiki/memory-consolidation.md', consolidation],
      ['wiki/naps-and-learning.md', naps],
      [
        'wiki/sleep-and-memory.md',
        page({ ...sleep, links: [...sleep.links, 'memory-consolidation'] }, lang, 20)
      ]
    ]
  }
}
