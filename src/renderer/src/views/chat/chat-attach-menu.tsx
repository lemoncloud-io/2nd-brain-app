// 입력칸 아래 "+" — 누르면 메뉴: 자료로 넣기(파일 고르기) · 그림 붙이기 · 빠른 명령("/" 넣기).
// 메뉴 몸통은 눌러야 뜨는 것이라 lazyPart 로 받는다(chat-composer.tsx). 하는 일은 모두 예전 입력칸에 있던 것이다:
// 파일 고르기 = 예전 클립 단추, 그림 붙이기 = 입력칸 붙여 넣기와 같은 addImages, "/" = 입력칸에 직접 친 것과 같다.
import { useRef } from 'react'
import { DropdownMenu } from 'radix-ui'
import { FileUp, Image as ImageIcon, Plus, SquareSlash } from 'lucide-react'
import { Button } from '../../components/ui/button'
import { useT } from '../../lib/i18n'

const ITEM =
  'flex h-8 cursor-default items-center gap-2 rounded-sm px-2 text-callout text-foreground outline-none select-none data-[highlighted]:bg-accent'

export const ChatAttachMenu = ({
  onPickFiles,
  onPickImages,
  onQuickCommand
}: {
  onPickFiles: () => void
  onPickImages: (files: File[]) => void
  onQuickCommand: () => void
}): React.JSX.Element => {
  const t = useT()
  const images = useRef<HTMLInputElement>(null)
  return (
    <>
      <input
        ref={images}
        type="file"
        accept="image/png,image/jpeg,image/gif,image/webp"
        multiple
        hidden
        data-testid="chat-attach-images"
        onChange={(e) => {
          onPickImages([...(e.target.files ?? [])])
          // 같은 그림을 다시 골라도 change 가 오게 비운다
          e.target.value = ''
        }}
      />
      <DropdownMenu.Root>
        <DropdownMenu.Trigger asChild>
          <Button
            variant="ghost"
            size="icon"
            className="size-8 rounded-full text-muted-foreground"
            aria-label={t.chatView.composer.attach}
            title={t.chatView.composer.attachHint}
            data-testid="chat-attach"
          >
            <Plus aria-hidden />
          </Button>
        </DropdownMenu.Trigger>
        <DropdownMenu.Portal>
          <DropdownMenu.Content
            align="start"
            side="top"
            sideOffset={6}
            aria-label={t.chatView.composer.attachMenu}
            className="z-50 min-w-52 rounded-md border border-hairline bg-elevated p-1 shadow-overlay"
          >
            <DropdownMenu.Item
              data-testid="chat-attach-files"
              className={ITEM}
              onSelect={onPickFiles}
            >
              <FileUp aria-hidden className="size-4 text-muted-foreground" />
              {t.chatView.composer.attachFiles}
            </DropdownMenu.Item>
            <DropdownMenu.Item
              data-testid="chat-attach-image"
              className={ITEM}
              // 메뉴가 닫히며 초점을 돌려주는 사이 파일 창을 열면 막히는 웹뷰가 있다 — 닫힌 뒤에 연다
              onSelect={() => setTimeout(() => images.current?.click(), 0)}
            >
              <ImageIcon aria-hidden className="size-4 text-muted-foreground" />
              {t.chatView.composer.attachImages}
            </DropdownMenu.Item>
            <DropdownMenu.Item
              data-testid="chat-attach-commands"
              className={ITEM}
              onSelect={onQuickCommand}
            >
              <SquareSlash aria-hidden className="size-4 text-muted-foreground" />
              {t.chatView.composer.quickCommands}
            </DropdownMenu.Item>
          </DropdownMenu.Content>
        </DropdownMenu.Portal>
      </DropdownMenu.Root>
    </>
  )
}
