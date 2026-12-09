import { describe, expect, it } from 'vitest'
import { LineBasicMaterial } from 'three'
import { linkLook, makeLinkLayer } from './graph-lines'
import { GROWTH, planGrowth } from './graph-growth'

const all = (): boolean => true

describe('linkLook', () => {
  it('draws only overview links when nothing is in focus', () => {
    const quiet = new Set(['a|b'])
    expect(linkLook('a', 'b', true, all, null, quiet, null)).toBe('direct')
    expect(linkLook('b', 'a', false, all, null, quiet, null)).toBe('inferred')
    expect(linkLook('a', 'c', true, all, null, quiet, null)).toBeNull()
  })

  it('keeps every link of the focused point in the focus look and drops the rest', () => {
    const quiet = new Set(['a|b', 'b|c'])
    expect(linkLook('a', 'x', false, all, 'a', quiet, null)).toBe('focus')
    expect(linkLook('b', 'c', true, all, 'a', quiet, null)).toBeNull()
  })

  it('never draws a link whose end is hidden', () => {
    const quiet = new Set(['a|b'])
    expect(linkLook('a', 'b', true, (id) => id !== 'b', null, quiet, null)).toBeNull()
    expect(linkLook('a', 'b', true, (id) => id !== 'b', 'a', quiet, null)).toBeNull()
  })

  it('during growth draws grown branches at once and overview links from lateLinksAt', () => {
    const plan = planGrowth(
      [
        { id: 'a', community: 0 },
        { id: 'b', community: 0 },
        { id: 'c', community: 0 }
      ],
      [
        { source: 'a', target: 'b' },
        { source: 'b', target: 'c' },
        { source: 'a', target: 'c' }
      ]
    )
    const branch = [...plan.tree][0]!.split('|') as [string, string]
    const late = ['a|b', 'b|c', 'a|c'].find((k) => !plan.tree.has(k))!.split('|') as [
      string,
      string
    ]
    const quiet = new Set([late.join('|')])
    const early = { plan, t: GROWTH.lateLinksAt - 0.5 }
    const after = { plan, t: GROWTH.lateLinksAt + 0.5 }
    expect(linkLook(branch[0], branch[1], true, all, null, new Set(), early)).toBe('direct')
    expect(linkLook(late[0], late[1], true, all, null, quiet, early)).toBeNull()
    expect(linkLook(late[0], late[1], true, all, null, quiet, after)).toBe('direct')
    // 아직 안 태어난 점의 선은 없다
    expect(linkLook(branch[0], branch[1], true, all, null, new Set(), { plan, t: -1 })).toBeNull()
  })
})

describe('makeLinkLayer', () => {
  const materials = {
    direct: new LineBasicMaterial(),
    inferred: new LineBasicMaterial(),
    focus: new LineBasicMaterial()
  }

  it('fills one index per kind and draws only what was added', () => {
    const layer = makeLinkLayer(4, 3, materials)
    layer.begin()
    layer.add('direct', 0, 1)
    layer.add('inferred', 1, 2)
    layer.add('direct', 2, 3)
    layer.end()
    expect(layer.lines.direct.geometry.drawRange.count).toBe(4)
    expect(layer.lines.inferred.geometry.drawRange.count).toBe(2)
    expect(layer.lines.focus.geometry.drawRange.count).toBe(0)
    expect([...layer.lines.direct.geometry.index!.array.slice(0, 4)]).toEqual([0, 1, 2, 3])
    layer.begin()
    layer.add('focus', 3, 0)
    layer.end()
    expect(layer.lines.direct.geometry.drawRange.count).toBe(0)
    expect(layer.lines.focus.geometry.drawRange.count).toBe(2)
    layer.dispose()
  })

  it('shares one position buffer so a moved point moves every line end on it', () => {
    const layer = makeLinkLayer(2, 1, materials)
    layer.move(1, 7, 8, 9)
    layer.flush()
    const spots = layer.lines.direct.geometry.getAttribute('position')
    expect(layer.lines.focus.geometry.getAttribute('position')).toBe(spots)
    expect([spots.getX(1), spots.getY(1), spots.getZ(1)]).toEqual([7, 8, 9])
    layer.dispose()
  })

  it('appends without rewriting what is already drawn', () => {
    const layer = makeLinkLayer(3, 2, materials)
    layer.begin()
    layer.add('direct', 0, 1)
    layer.end()
    const index = layer.lines.direct.geometry.index!
    index.clearUpdateRanges()
    layer.add('direct', 1, 2)
    layer.end()
    expect(index.updateRanges).toEqual([{ start: 2, count: 2 }])
    expect(layer.count('direct')).toBe(2)
    layer.dispose()
  })
})
