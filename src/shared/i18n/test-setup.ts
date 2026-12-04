// vitest 는 두 사전을 다 싣고 돈다 — 앱은 영어를 쓸 때 받지만(renderer lib/i18n.ts) 시험은 messages('en') 을 바로 부른다.
import { addMessages } from './index'
import { en } from './en'

addMessages('en', en)
