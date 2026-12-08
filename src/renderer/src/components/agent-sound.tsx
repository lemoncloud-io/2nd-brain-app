// 답 끝 소리 대화상자 — 머리 종이 연다(Onlook 레퍼런스: 알림 목록이 아니라 소리 고르기).
// 소리 둘(각각 들어 보기)·끄기·나중에/저장. 값은 이 컴퓨터(lib/agent-sound-pref)에만 남는다.
// 소리 합성은 눌러 들어 볼 때 받는다 — 이 대화상자 자체가 lazyPart 로 첫 화면 밖이다.
import { useState } from 'react'
import { Dialog } from 'radix-ui'
import { Play, VolumeX } from 'lucide-react'
import {
  AGENT_SOUNDS,
  readAgentSound,
  writeAgentSound,
  type AgentSound,
  type AgentSoundPref
} from '../lib/agent-sound-pref'
import { primeAudio, warnAudio } from '../lib/audio-context'
import { cn } from '../lib/utils'
import { useT } from '../lib/i18n'
import { Button } from './ui/button'

const preview = (sound: AgentSound): void => {
  // 눌린 몸짓 안에서 깨워 둔다 — 합성기를 받는 사이 몸짓이 끝나도 컨텍스트는 이미 켜져 있다
  primeAudio()
  void import('../lib/agent-sound-player')
    .then((player) => player.playAgentSound(sound))
    .catch((error: unknown) => warnAudio('could not load the player', error))
}

export const AgentSoundDialog = ({ onClose }: { onClose: () => void }): React.JSX.Element => {
  const t = useT()
  // 저장 전에는 고른 값이 이 상자 안에만 있다 — 나중에·닫기는 저장하지 않는다
  const [choice, setChoice] = useState<AgentSoundPref>(readAgentSound)
  const names: Record<AgentSound, string> = {
    chirp: t.chatView.sound.chirp,
    'two-tone': t.chatView.sound.twoTone
  }
  return (
    <Dialog.Root open onOpenChange={(open) => !open && onClose()}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-50 bg-[hsl(var(--shadow-color)/0.32)] data-[state=open]:animate-in data-[state=open]:fade-in-0 data-[state=closed]:animate-out data-[state=closed]:fade-out-0" />
        <Dialog.Content
          aria-describedby="agent-sound-detail"
          className="fixed top-1/2 left-1/2 z-50 w-[calc(100%-2rem)] max-w-sm -translate-x-1/2 -translate-y-1/2 rounded-lg border border-hairline bg-elevated p-5 shadow-overlay duration-150 ease-tactile data-[state=open]:animate-in data-[state=open]:fade-in-0 data-[state=open]:zoom-in-95 data-[state=closed]:animate-out data-[state=closed]:fade-out-0"
        >
          <div data-testid="agent-sound" className="grid gap-4">
            <div className="grid gap-1">
              <Dialog.Title className="text-heading text-foreground">
                {t.chatView.sound.title}
              </Dialog.Title>
              <Dialog.Description
                id="agent-sound-detail"
                className="text-callout text-muted-foreground"
              >
                {t.chatView.sound.detail}
              </Dialog.Description>
            </div>
            <div
              role="group"
              aria-label={t.chatView.sound.group}
              className="grid grid-cols-2 gap-3"
            >
              {AGENT_SOUNDS.map((sound) => {
                const picked = choice === sound
                return (
                  <div
                    key={sound}
                    data-testid={`agent-sound-card:${sound}`}
                    data-picked={picked}
                    className={cn(
                      'flex flex-col items-center gap-2 rounded-lg border p-3 transition-colors',
                      picked ? 'border-focus-border bg-accent' : 'border-hairline'
                    )}
                  >
                    <Button
                      variant="outline"
                      size="icon"
                      className="size-9 rounded-md"
                      aria-label={t.chatView.sound.play(names[sound])}
                      data-testid={`agent-sound-play:${sound}`}
                      onClick={() => preview(sound)}
                    >
                      <Play aria-hidden />
                    </Button>
                    <button
                      type="button"
                      aria-pressed={picked}
                      data-testid={`agent-sound-pick:${sound}`}
                      onClick={() => setChoice(sound)}
                      className="focus-ring text-callout text-foreground rounded-sm px-2 py-1"
                    >
                      {names[sound]}
                    </button>
                  </div>
                )
              })}
            </div>
            <div className="flex items-center justify-between gap-2">
              <Button
                variant="ghost"
                size="sm"
                aria-pressed={choice === 'off'}
                data-testid="agent-sound-mute"
                onClick={() => setChoice('off')}
                className={cn(choice === 'off' ? 'text-foreground' : 'text-muted-foreground')}
              >
                <VolumeX aria-hidden />
                {t.chatView.sound.mute}
              </Button>
              <div className="flex gap-2">
                <Button
                  variant="outline"
                  size="sm"
                  data-testid="agent-sound-later"
                  onClick={onClose}
                >
                  {t.chatView.sound.later}
                </Button>
                <Button
                  size="sm"
                  data-testid="agent-sound-save"
                  onClick={() => {
                    writeAgentSound(choice)
                    // 저장하는 몸짓 안에서 소리를 깨워 둔다 — 소리를 켠 직후 첫 답부터 나게
                    if (choice !== 'off') primeAudio()
                    onClose()
                  }}
                >
                  {t.chatView.sound.save}
                </Button>
              </div>
            </div>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  )
}
