# 3D 그래프 그리기 성능

`views/graph-canvas-3d.tsx` 를 점 InstancedMesh 하나·선 LineSegments 종류별 하나·필요할 때만 그리기로 바꾼 전후 측정.

## 재는 법

- 탐침: `src/renderer/src/lib/graph-perf-probe.ts` — 개발 빌드에서 `VITE_DOKI_GRAPH_PERF=1` 일 때만 `main.tsx` 가 불러온다(배포 묶음에 없다).
  실제 Tauri dev 창에서 그래프 탭을 열고 평소(자동 회전 6초)·멈춤(자동 회전 끔 3초)·드래그 회전(4초)·성장 재생(15초)을 잰 뒤
  창을 다시 읽어 반복한다. 첫 회는 예열로 버리고, 창이 가려져 rAF 가 1초 넘게 멎은 회차도 버린다.
- 캔버스 칸은 960×600(기기 픽셀비 2)으로 고정한다 — 창 크기·옆 칸과 무관하게 전후가 같은 크기다.
- 결과는 vite dev 서버가 받아 `/tmp/doki-graph-perf/<label>.jsonl` 에 적는다.

```sh
VITE_DOKI_GRAPH_PERF=1 VITE_DOKI_GRAPH_PERF_LABEL=before pnpm dev   # 바꾸기 전 커밋에서
VITE_DOKI_GRAPH_PERF=1 VITE_DOKI_GRAPH_PERF_LABEL=after pnpm dev    # 바꾼 뒤
node scripts/graph-perf-report.mjs [--check]
```

창이 화면에 보여야 한다 — 가려지거나 숨으면 WKWebView 가 rAF 를 멈춰 측정이 멎는다.

## 결과 (2026-12-09, 3,813쪽 보관함, 밤 무대, 각 3회 중앙값)

```
before: 3 runs · 3813 nodes · 960x600@2 · dark
after:  3 runs · 3813 nodes · 960x600@2 · dark

| metric | before | after | ratio |
|---|---|---|---|
| first show (ms) | 4165 | 3976 | 1.0x |
|   graph list IPC (ms) | 569 | 576 | 1.0x |
|   open to canvas mount (ms) | 3495 | 3864 | 0.9x |
|   mount to settled+drawn (ms) | 651 | 172 | 3.8x |
| idle frame median (ms) | 20 | 17 | 1.2x |
| idle frame p95 (ms) | 23 | 18 | 1.3x |
| idle rAF work median (ms) | 17 | 1 | 17.0x |
| idle draw calls (all passes) | 6235 | 44 | 141.7x |
| idle draw calls (scene) | 6221 | 30 | 207.4x |
| idle draw calls (points+links) | 6195 | 3 | 2065.0x |
| idle triangles | 1344076 | 1344076 | 1.0x |
| still draw calls (scene, median frame) | 6221 | 0 | - |
| still rAF work median (ms) | 17 | 0 | - |
| drag frame median (ms) | 21 | 17 | 1.2x |
| drag frame p95 (ms) | 25 | 18 | 1.4x |
| drag rAF work median (ms) | 17 | 1 | 17.0x |
| growth frame median (ms) | 19 | 17 | 1.1x |
| growth frame p95 (ms) | 37 | 18 | 2.1x |
| growth frame worst (ms) | 68 | 33 | 2.1x |
| growth rAF work median (ms) | 17 | 1 | 17.0x |
```

- 프레임 간격은 rAF 타임스탬프 차이다. 60Hz 화면에서 16.67ms 가 바닥이고 1ms 해상도로 17 로 읽힌다 — 세 장면 모두 그 바닥에 닿았다.
  일(rAF 콜백 시간)은 프레임당 17ms → 1ms.
- 첫 표시의 대부분은 3D 청크 로드와 그래프 목록 IPC 다(open to canvas mount). 캔버스가 뜬 뒤 점이 다 놓여 그려질 때까지는 651 → 172ms.
- 멈춤 장면 0 호출 — 자동 회전·카메라 움직임·재생·흐르는 점·찌르기(호버·필터·고르기)가 없으면 그리지 않는다.
