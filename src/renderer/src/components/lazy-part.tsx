// 쓸 때 받는 화면 조각 — 첫 화면 묶음에 싣지 않은 화면을 처음 그릴 때 받아 온다.
// 받는 동안은 기다린다는 줄을, 못 받으면(업데이트로 파일이 바뀌었거나 디스크 오류) 다시 불러오기를 낸다 —
// 자리마다 물러설 모습(채팅 답은 평문, 편집기는 읽기로 돌아가기)을 따로 줄 수 있다.
// 조각이 그리다 던진 오류는 여기서 삼키지 않는다 — 앱 경계(app-error-boundary)가 기록과 복구 화면을 맡는다.
import {
  Component,
  lazy,
  Suspense,
  useState,
  type ComponentType,
  type ErrorInfo,
  type ReactNode
} from 'react'
import { reportRenderError } from '../lib/report-error'
import { PartFailed, PartLoading } from './part-states'

/** 못 받았을 때 그리는 쪽이 받는 것 — 원인과 다시 받기 */
export type PartFailure = { error: Error; onRetry: () => void }

class PartLoadError extends Error {}

class PartBoundary extends Component<
  { failed: (error: Error) => ReactNode; children: ReactNode },
  { error: Error | null }
> {
  state = { error: null as Error | null }

  static getDerivedStateFromError(error: Error): { error: Error } {
    return { error }
  }

  // 못 받은 까닭을 앱 기록(main.log)으로 — 물러선 모습(평문 답)으로 그리면 화면엔 흔적이 없다.
  // 조각이 그리다 던진 오류는 render 가 다시 던져 앱 경계가 기록한다
  componentDidCatch(error: Error, info: ErrorInfo): void {
    if (error instanceof PartLoadError) reportRenderError(error, info.componentStack)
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
 * `Waiting` 은 받는 동안 같은 속성으로 그린다(기본은 한 줄). `Failed` 는 못 받았을 때 같은 속성 + 원인·다시 받기로
 * 그린다(기본은 못 받음 화면). `preload` 는 그리기 전에 받아 둔다.
 * 못 받으면 다음에 새로 마운트하는 자리도 새로 받는다 — 실패한 lazy 를 물려주면 다시 열어도 같은 실패만 본다.
 */
export const lazyPart = <P extends object>(
  load: () => Promise<ComponentType<P>>,
  Waiting: ComponentType<P> = PartLoading as ComponentType<P>,
  Failed?: ComponentType<P & PartFailure>
): ComponentType<P> & { preload: () => Promise<void> } => {
  let ready: ComponentType<P> | null = null
  const receive = async (): Promise<ComponentType<P>> => (ready = await load())
  const make = (): ComponentType<P> =>
    lazy(async () => {
      try {
        return { default: await receive() }
      } catch (cause) {
        // 이 lazy 는 실패를 기억한다 — 다음 자리는 새 것으로 받게 바꿔 둔다
        latest = make()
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
        failed={(error) => {
          const onRetry = (): void => {
            latest = make()
            setPart({ Part: latest, attempt: attempt + 1 })
          }
          return Failed ? (
            <Failed {...props} error={error} onRetry={onRetry} />
          ) : (
            <PartFailed error={error} onRetry={onRetry} />
          )
        }}
      >
        <Suspense fallback={<Waiting {...props} />}>
          <Part {...props} />
        </Suspense>
      </PartBoundary>
    )
  }
  return Object.assign(LazyPart, { preload: async () => void (await receive()) })
}
