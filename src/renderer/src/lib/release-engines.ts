// 고를 수 있는 AI 프로그램 — 설치본(릴리스)에서는 Claude·Codex 만 보이고 pi·OpenCode 는 개발 빌드에서만 고른다(2026-12-09).
// 이미 pi·OpenCode 를 쓰고 있는 사람에게는 그 단추를 남긴다 — 숨기면 지금 무엇을 쓰는지 안 보인다.
import { ENGINE_KINDS, type EngineKind } from '../../../shared/engine-settings'

const DEV_ONLY: readonly EngineKind[] = ['pi', 'opencode']

export const pickableEngines = (
  current: EngineKind,
  dev: boolean = import.meta.env.DEV
): EngineKind[] =>
  ENGINE_KINDS.filter((kind) => dev || !DEV_ONLY.includes(kind) || kind === current)
