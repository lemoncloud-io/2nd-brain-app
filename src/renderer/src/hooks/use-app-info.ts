// 앱 버전·운영체제 정보 — 처음 그릴 때 한 번 읽는다. 읽기 전에는 null(자리 글을 보인다).
import { useEffect, useState } from 'react'
import type { AppInfo } from '../../../shared/ipc-contract'

export const useAppInfo = (): AppInfo | null => {
  const [info, setInfo] = useState<AppInfo | null>(null)
  useEffect(() => {
    window.api.getAppInfo().then(setInfo).catch(console.error)
  }, [])
  return info
}
