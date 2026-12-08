// 눌러야 뜨는 메뉴·카드 몸통을 쓸 때 받는 조각 — 못 받았을 때의 다시 불러오기 단추(retry-part-button.tsx)까지 한 번에.
import type { ComponentType, ReactElement } from 'react'
import { lazyPart, type PartFailure } from './lazy-part'
import { Nothing } from './part-states'
import { RetryPartButton } from './retry-part-button'

/**
 * 눌러야 뜨는 메뉴·카드 몸통을 쓸 때 받는다 — 못 받으면 말없이 사라지지 않게 그 자리에 다시 불러오기 단추.
 * `waiting` 은 받는 동안 그릴 것: 기본은 아무것도 없고, 단추(children)를 감싸는 몸통은 `showChildren` 으로 단추를 그대로 둔다
 */
export const lazyMenuBody = <P extends object>(
  load: () => Promise<ComponentType<P>>,
  retryClass: string,
  waiting: ComponentType<P> = Nothing
): ComponentType<P> & { preload: () => Promise<void> } =>
  lazyPart<P>(load, waiting, ({ onRetry }: PartFailure) => (
    <RetryPartButton onRetry={onRetry} className={retryClass} />
  ))

/** 단추를 감싸는 메뉴 몸통이 받는 동안 — 단추를 그대로 둔다(누르면 받자마자 열리게 `wantOpen` 을 올려 둔다) */
export const showChildren = ({ children }: { children: ReactElement }): ReactElement => children
