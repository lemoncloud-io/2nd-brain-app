import { describe, expect, it } from 'vitest'
import { messages } from '../../../shared/i18n'
import { fillPreviewCut, officeFailure } from './file-preview-text'

const ko = messages('ko')

describe('fillPreviewCut', () => {
  it('Rust 미리보기의 잘림 자리를 사전 문장으로 채운다', () => {
    const html = '<section>a</section><p class="cut" data-cut-from="3"></p></body>'
    expect(fillPreviewCut(html)).toBe(
      `<section>a</section><p class="cut">${ko.vaultMain.previewCut(3)}</p></body>`
    )
  })

  it('자리가 없으면 그대로 — Electron 판 HTML', () => {
    const html = '<p class="cut">이미 문장</p>'
    expect(fillPreviewCut(html)).toBe(html)
  })
})

describe('officeFailure', () => {
  it('상태로 문구를 고른다', () => {
    expect(officeFailure(413)).toBe(ko.preview.officeTooLarge)
    expect(officeFailure(404)).toBe(ko.preview.officeNotFound)
    expect(officeFailure(422)).toBe(ko.preview.officeUnreadable)
  })
})
