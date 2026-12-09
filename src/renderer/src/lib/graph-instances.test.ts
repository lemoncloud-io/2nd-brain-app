import { describe, expect, it } from 'vitest'
import { Color, PerspectiveCamera } from 'three'
import { makeNodeInstances, pickInstance } from './graph-instances'

/** 원점을 보는 카메라 — 캔버스 100×100 의 가운데(50, 50)가 원점을 지난다 */
const eye = (): PerspectiveCamera => {
  const camera = new PerspectiveCamera(50, 1, 0.1, 10000)
  camera.position.set(0, 0, 100)
  camera.lookAt(0, 0, 0)
  camera.updateMatrixWorld()
  return camera
}

describe('graph-instances', () => {
  it('picks the nearest drawn point under the pointer', () => {
    const points = makeNodeInstances(2, [16, 12])
    points.place(0, 0, 0, 0, 5)
    points.place(1, 0, 0, 20, 5)
    points.flush()
    points.mesh.updateMatrixWorld()
    expect(pickInstance(points.mesh, eye(), 50, 50, 100, 100)).toBe(1)
    points.dispose()
  })

  it('does not pick a point hidden with radius 0', () => {
    const points = makeNodeInstances(2, [16, 12])
    points.place(0, 0, 0, 0, 5)
    points.place(1, 0, 0, 20, 0)
    points.flush()
    points.mesh.updateMatrixWorld()
    expect(pickInstance(points.mesh, eye(), 50, 50, 100, 100)).toBe(0)
    points.dispose()
  })

  it('grows the pick range with the drawn size (selected 1.5x)', () => {
    const camera = eye()
    // 원점에서 x 로 6 떨어진 점 — 반지름 5 면 가운데 광선이 빗나가고 7.5(1.5배)면 닿는다
    const points = makeNodeInstances(1, [16, 12])
    points.place(0, 6, 0, 0, 5)
    points.flush()
    points.mesh.updateMatrixWorld()
    expect(pickInstance(points.mesh, camera, 50, 50, 100, 100)).toBeNull()
    points.place(0, 6, 0, 0, 7.5)
    points.flush()
    expect(pickInstance(points.mesh, camera, 50, 50, 100, 100)).toBe(0)
    points.dispose()
  })

  it('re-measures the pick bounds after points move', () => {
    const points = makeNodeInstances(1, [16, 12])
    points.place(0, 500, 0, 0, 5)
    points.flush()
    points.mesh.updateMatrixWorld()
    expect(pickInstance(points.mesh, eye(), 50, 50, 100, 100)).toBeNull()
    points.place(0, 0, 0, 0, 5)
    points.flush()
    expect(pickInstance(points.mesh, eye(), 50, 50, 100, 100)).toBe(0)
    points.dispose()
  })

  it('during growth picks the point where it is drawn (slot position x spread)', () => {
    const points = makeNodeInstances(2, [16, 12])
    // 칸 자리 (0,0,40) 을 퍼짐 0.5 로 그리면 (0,0,20) 에 있다 — 가운데 광선이 거기서 닿는다
    points.place(0, 0, 0, 40, 5)
    points.place(1, 30, 0, 0, 5)
    points.flush()
    points.mesh.updateMatrixWorld()
    expect(pickInstance(points.mesh, eye(), 50, 50, 100, 100, 0.5)).toBe(0)
    points.place(0, 0, 0, 40, 0)
    points.flush()
    expect(pickInstance(points.mesh, eye(), 50, 50, 100, 100, 0.5)).toBeNull()
    points.dispose()
  })

  it('writes the color of each point into its own slot', () => {
    const points = makeNodeInstances(2, [8, 6])
    points.paint(1, new Color(0.2, 0.4, 1.6))
    const tint = points.mesh.instanceColor!.array
    expect([...tint.slice(3, 6)].map((v) => Number(v.toFixed(3)))).toEqual([0.2, 0.4, 1.6])
    expect([...tint.slice(0, 3)]).toEqual([0, 0, 0])
    points.dispose()
  })
})
