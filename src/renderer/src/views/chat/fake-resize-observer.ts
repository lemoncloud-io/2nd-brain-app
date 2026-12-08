// 시험 전용 — Radix 팝오버·메뉴는 크기 관찰자를 쓰는데 jsdom 에는 없다. 아무것도 관찰하지 않는 껍데기를 깐다.
export class FakeResizeObserver {
  observe = (): void => undefined
  unobserve = (): void => undefined
  disconnect = (): void => undefined
}
