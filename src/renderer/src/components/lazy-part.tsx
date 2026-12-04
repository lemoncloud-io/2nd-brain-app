// 쓸 때 받는 화면 조각 — 첫 화면 묶음에 싣지 않은 화면을 처음 그릴 때 받아 온다.
// 받는 동안은 기다린다는 줄을, 못 받으면(업데이트로 파일이 바뀌었거나 디스크 오류) 다시 불러오기를 낸다.
// 조각이 그리다 던진 오류는 여기서 삼키지 않는다 — 앱 경계(app-error-boundary)가 기록과 복구 화면을 맡는다.
import { Component, lazy, Suspense, useState, type ComponentType, type ReactNode } from 'react'
import { PartFailed, PartLoading } from './part-states'

class PartLoadError extends Error {}

class PartBoundary extends Component<
  { failed: (error: Error) => ReactNode; children: ReactNode },
  { error: Error | null }
> {
  state = { error: null as Error | null }

  static getDerivedStateFromError(error: Error): { error: Error } {
    return { error }
  }

  render(): ReactNode {
    const { error } = this.state
    if (error === null) return this.props.children
    if (!(error instanceof PartLoadError)) throw error
    return this.props.failed(error)
  }
}

/**
 * `load` 를 처음 그릴 때 부르는 컴포넌트. 한 번 받은 뒤에는 기다림 없이 바로 그린다.
 * React.lazy 는 실패한 약속을 기억하므로 다시 불러올 때는 새로 만든다 — 그 뒤 새로 마운트하는 자리도 새 것을 쓴다.
 * `Waiting` 은 받는 동안 같은 속성으로 그린다(기본은 한 줄). `preload` 는 그리기 전에 받아 둔다.
 */
export const lazyPart = <P extends object>(
  load: () => Promise<ComponentType<P>>,
  Waiting: ComponentType<P> = PartLoading as ComponentType<P>
): ComponentType<P> & { preload: () => Promise<void> } => {
  let ready: ComponentType<P> | null = null
  const receive = async (): Promise<ComponentType<P>> => (ready = await load())
  const make = (): ComponentType<P> =>
    lazy(async () => {
      try {
        return { default: await receive() }
      } catch (cause) {
        throw new PartLoadError('could not load a part of the screen', { cause })
      }
    }) as unknown as ComponentType<P>
  let latest = make()
  const LazyPart = (props: P): React.JSX.Element => {
    const [part, setPart] = useState(() => ({ Part: ready ?? latest, attempt: 0 }))
    const { Part, attempt } = part
    return (
      <PartBoundary
        key={attempt}
        failed={(error) => (
          <PartFailed
            error={error}
            onRetry={() => {
              latest = make()
              setPart({ Part: latest, attempt: attempt + 1 })
            }}
          />
        )}
      >
        <Suspense fallback={<Waiting {...props} />}>
          <Part {...props} />
        </Suspense>
      </PartBoundary>
    )
  }
  return Object.assign(LazyPart, { preload: async () => void (await receive()) })
}
