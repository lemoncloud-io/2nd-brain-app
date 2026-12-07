// @vitest-environment jsdom
// 그래프는 지식 관리의 구역으로 숨긴 채 마운트된다 — 처음 볼 때까지 자료를 읽지도 3D 를 받지도 않고, 본 뒤에는 남는다.
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { act } from 'react'
import { createRoot, type Root } from 'react-dom/client'
import { SetupContext } from '../hooks/use-setup'
import type { SetupState } from '../hooks/use-setup-state'
import { useWorkbench } from '../store/workbench'
import { GraphView } from './graph-view'

const canvas = vi.hoisted(() => vi.fn(() => null))
vi.mock('./graph-canvas-3d', () => ({ default: canvas, GraphCanvas3D: canvas }))

;(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true

let root: Root
let host: HTMLDivElement
const listGraphPages = vi.fn(async () => [])

beforeEach(() => {
  ;(window as unknown as { api: unknown }).api = {
    listGraphPages,
    onWikiChanged: () => () => undefined
  }
  host = document.body.appendChild(document.createElement('div'))
  root = createRoot(host)
})

afterEach(() => {
  act(() => root.unmount())
  document.body.innerHTML = ''
  delete (window as unknown as { api?: unknown }).api
  listGraphPages.mockClear()
  useWorkbench.setState(useWorkbench.getInitialState())
})

const setup = {
  vault: 'ok',
  engine: 'ok',
  journey: { clippings: 0, ingested: true, merged: true }
} as unknown as SetupState

describe('GraphView', () => {
  it('처음 볼 때까지 아무것도 읽지 않고, 본 뒤 다른 구역으로 가도 남는다', async () => {
    useWorkbench.setState({ view: 'knowledge', knowledgeSection: 'sources' })
    await act(async () =>
      root.render(
        <SetupContext.Provider value={setup}>
          <GraphView />
        </SetupContext.Provider>
      )
    )
    expect(listGraphPages).not.toHaveBeenCalled()
    expect(host.childElementCount).toBe(0)

    await act(async () => useWorkbench.getState().openKnowledge('graph'))
    expect(listGraphPages).toHaveBeenCalled()
    expect(host.childElementCount).toBeGreaterThan(0)

    await act(async () => useWorkbench.getState().openKnowledge('sources'))
    expect(host.childElementCount).toBeGreaterThan(0)
  })

  it('[ux-1207] 그리는 부분(3D)을 못 띄우면 "보관함이 열려 있는지" 대신 그 까닭에 맞는 안내를 낸다', async () => {
    vi.spyOn(console, 'error').mockImplementation(() => {})
    listGraphPages.mockResolvedValueOnce([
      { rel: 'wiki/a.md', slug: 'a', frontmatter: null, links: [] }
    ] as never)
    // React 가 한 번 더 그려 보므로 매번 던진다
    canvas.mockImplementation(() => {
      throw new Error('WebGL is not available')
    })
    useWorkbench.setState({ view: 'knowledge', knowledgeSection: 'graph' })
    await act(async () =>
      root.render(
        <SetupContext.Provider value={setup}>
          <GraphView />
        </SetupContext.Provider>
      )
    )
    await act(async () => {})
    expect(host.querySelector('[data-testid="graph-retry"]')).not.toBeNull()
    expect(host.textContent).not.toContain('자료 보관함이 열려 있는지')
    expect(host.textContent).toContain('3D')
    canvas.mockImplementation(() => null)
  })
})
