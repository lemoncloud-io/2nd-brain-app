// @vitest-environment jsdom
// 쓸 때 받는 조각 — 받는 동안·못 받음·다시 불러오기, 그리고 한 번 받은 뒤에는 기다림 없이 그린다.
import { afterEach, describe, expect, it, vi } from 'vitest'
import { act, Component, type ComponentType, type ReactNode } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { lazyPart } from './lazy-part'
import { PART_LOADING_DELAY_MS, PartFailed } from './part-states'

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

const roots: Root[] = []
afterEach(() => {
  for (const root of roots.splice(0)) act(() => root.unmount())
  document.body.innerHTML = ''
  vi.restoreAllMocks()
})

const mount = (node: ReactNode): HTMLElement => {
  const host = document.body.appendChild(document.createElement('div'))
  const root = createRoot(host)
  roots.push(root)
  act(() => root.render(node))
  return host
}

const at = (host: HTMLElement, id: string): HTMLElement | null =>
  host.querySelector<HTMLElement>(`[data-testid="${id}"]`)

const Page = ({ name }: { name: string }): React.JSX.Element => <p data-testid="page">{name}</p>

/** 손으로 끝내는 받기 */
const held = (): {
  load: () => Promise<ComponentType<{ name: string }>>
  give: () => Promise<void>
} => {
  let give: (part: ComponentType<{ name: string }>) => void = () => {}
  const load = vi.fn(
    () => new Promise<ComponentType<{ name: string }>>((resolve) => (give = resolve))
  )
  return { load, give: async () => act(async () => give(Page)) }
}

describe('lazyPart', () => {
  it('그리기 전에는 받지 않고, 받는 동안 기다린다는 줄을 낸 뒤 조각으로 바뀐다', async () => {
    const { load, give } = held()
    const Part = lazyPart(load)
    expect(load).not.toHaveBeenCalled()
    const host = mount(<Part name="문서" />)
    expect(load).toHaveBeenCalledOnce()
    expect(at(host, 'part-loading')?.getAttribute('role')).toBe('status')
    await give()
    expect(at(host, 'part-loading')).toBeNull()
    expect(at(host, 'page')?.textContent).toBe('문서')
  })

  it('받는 동안의 모습을 주면 같은 속성으로 그린다', async () => {
    const { load, give } = held()
    const Part = lazyPart(load, ({ name }) => <p data-testid="plain">{name}</p>)
    const host = mount(<Part name="답" />)
    expect(at(host, 'plain')?.textContent).toBe('답')
    await give()
    expect(at(host, 'plain')).toBeNull()
    expect(at(host, 'page')?.textContent).toBe('답')
  })

  it('한 번 받은 조각은 다음 자리에서 기다림 없이 그린다', async () => {
    const load = vi.fn(async () => Page)
    const Part = lazyPart(load)
    await Part.preload()
    const host = mount(<Part name="바로" />)
    expect(at(host, 'part-loading')).toBeNull()
    expect(at(host, 'page')?.textContent).toBe('바로')
    expect(load).toHaveBeenCalledOnce()
  })

  it('못 받으면 다시 불러오기를 내고, 누르면 새로 받는다', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    let broken = true
    const load = vi.fn(async () => {
      if (broken) throw new Error('chunk is gone')
      return Page
    })
    const Part = lazyPart(load)
    const host = mount(<Part name="돌아옴" />)
    await act(async () => {})
    expect(at(host, 'part-failed')?.getAttribute('role')).toBe('alert')
    expect(at(host, 'part-failed')?.textContent).toContain('chunk is gone')
    broken = false
    await act(async () => at(host, 'part-retry')?.click())
    expect(load).toHaveBeenCalledTimes(2)
    expect(at(host, 'part-failed')).toBeNull()
    expect(at(host, 'page')?.textContent).toBe('돌아옴')
  })

  it('[ux-1207] 못 받았을 때의 모습을 주면 같은 속성으로 그린다 — 채팅 답처럼 글이 사라지지 않는다', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const Part = lazyPart(
      async (): Promise<ComponentType<{ name: string }>> => {
        throw new Error('chunk is gone')
      },
      undefined,
      ({ name }) => <p data-testid="fallback">{name}</p>
    )
    const host = mount(<Part name="답 글" />)
    await act(async () => {})
    expect(at(host, 'part-failed')).toBeNull()
    expect(at(host, 'fallback')?.textContent).toBe('답 글')
  })

  it('[ux-1207] 못 받은 까닭은 물러선 모습으로 그려도 앱 기록으로 보낸다 — 배포본엔 DevTools 가 없다', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    const reportError = vi.fn(async () => undefined)
    ;(window as unknown as { api: unknown }).api = { reportError }
    try {
      const Part = lazyPart(
        async (): Promise<ComponentType<{ name: string }>> => {
          throw new Error('chunk is gone')
        },
        undefined,
        ({ name }) => <p data-testid="fallback">{name}</p>
      )
      const host = mount(<Part name="답 글" />)
      await act(async () => {})
      expect(at(host, 'fallback')).not.toBeNull()
      expect(reportError).toHaveBeenCalledOnce()
      const [report] = reportError.mock.calls[0] as unknown as [{ message: string; stack: string }]
      expect(report.stack).toContain('chunk is gone')
    } finally {
      delete (window as unknown as { api?: unknown }).api
    }
  })

  it('[ux-1207] 한 번 못 받은 뒤 새로 그리는 자리는 실패를 물려받지 않고 새로 받는다', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    let broken = true
    const load = vi.fn(async () => {
      if (broken) throw new Error('chunk is gone')
      return Page
    })
    const Part = lazyPart(load)
    const first = mount(<Part name="처음" />)
    await act(async () => {})
    expect(at(first, 'part-failed')).not.toBeNull()
    broken = false
    const again = mount(<Part name="다시 엶" />)
    await act(async () => {})
    expect(load).toHaveBeenCalledTimes(2)
    expect(at(again, 'part-failed')).toBeNull()
    expect(at(again, 'page')?.textContent).toBe('다시 엶')
  })

  it('[ux-1207] 못 받음 화면은 다시 불러오기 말고 둘째 행동(돌아가기)을 낼 수 있다', async () => {
    const onBack = vi.fn()
    const host = mount(
      <PartFailed
        error={new Error('x')}
        onRetry={() => undefined}
        back={{ label: '읽기로 돌아가기', onClick: onBack }}
      />
    )
    expect(at(host, 'part-retry')).not.toBeNull()
    expect(at(host, 'part-back')?.textContent).toBe('읽기로 돌아가기')
    act(() => at(host, 'part-back')?.click())
    expect(onBack).toHaveBeenCalledOnce()
  })

  it('조각이 그리다 던진 오류는 삼키지 않고 바깥 경계로 보낸다', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    class Outer extends Component<{ children: ReactNode }, { text: string | null }> {
      state = { text: null as string | null }
      static getDerivedStateFromError(error: Error): { text: string } {
        return { text: error.message }
      }
      render(): ReactNode {
        return this.state.text === null ? (
          this.props.children
        ) : (
          <p data-testid="outer">{this.state.text}</p>
        )
      }
    }
    const Broken = (): React.JSX.Element => {
      throw new Error('bug in the part')
    }
    const Part = lazyPart(async () => Broken)
    const host = mount(
      <Outer>
        <Part />
      </Outer>
    )
    await act(async () => {})
    expect(at(host, 'part-failed')).toBeNull()
    expect(at(host, 'outer')?.textContent).toBe('bug in the part')
  })

  it('금방 받으면 기다린다는 글이 번쩍이지 않고, 오래 걸릴 때만 보인다', async () => {
    vi.useFakeTimers()
    try {
      const { load, give } = held()
      const Part = lazyPart(load)
      const host = mount(<Part name="문서" />)
      expect(at(host, 'part-loading')?.textContent).toBe('')
      act(() => vi.advanceTimersByTime(PART_LOADING_DELAY_MS - 1))
      expect(at(host, 'part-loading')?.textContent).toBe('')
      act(() => vi.advanceTimersByTime(1))
      expect(at(host, 'part-loading')?.textContent).not.toBe('')
      await give()
      expect(at(host, 'page')?.textContent).toBe('문서')
    } finally {
      vi.useRealTimers()
    }
  })
})
