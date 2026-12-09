// 연결과 보관함이 끝난 순간 — 다음 실행부터 문서 자리로 열도록 한 번 기록하고, 처음 준비라면 소개 투어를 한 번 연다.
// 어느 뷰로 여는지는 store 가 이 기록만 보고 정하므로(lib/start-done.ts) 여기서 뷰를 바꾸지 않는다.
import { useEffect, useState } from 'react'
import { useSetup } from '../hooks/use-setup'
import { markStartDone, startDone } from '../lib/start-done'
import { setupComplete } from '../lib/start-steps'
import { markTourSeen, tourSeen } from '../lib/tour-seen'
import { useWorkbench } from '../store/workbench'

export const StartLanding = (): null => {
  const { engine, vault } = useSetup()
  const complete = setupComplete({ engine, vault })
  // 이번 실행이 첫 준비인지는 마운트할 때 정한다 — 준비를 마쳐 기록이 생겨도 바뀌지 않게
  const [firstSetup] = useState(() => !startDone())
  const setTourOpen = useWorkbench((s) => s.setTourOpen)
  useEffect(() => {
    if (!complete) return
    markStartDone()
    // 첫 준비 뒤 한 번만 — 이미 쓰던 사람·보관함을 지워 다시 준비한 사람에게는 끼어들지 않는다
    if (firstSetup && !tourSeen()) {
      markTourSeen()
      setTourOpen(true)
    }
  }, [complete, firstSetup, setTourOpen])
  return null
}
