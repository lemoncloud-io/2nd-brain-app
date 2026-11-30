// 스파이크 B 코퍼스 내보내기 — 기존 JS 픽스처 빌더로 문서를 만들고 기존 JS 변환 결과를 `.expected.txt` 로 남긴다.
// Rust doki-clip 의 corpus 테스트가 같은 입력으로 돌려 정규화 텍스트 유사도를 잰다(crates/doki-clip/tests/corpus.rs).
// 내용은 이 파일이 지은 합성 문서뿐이다 — 실물 한글 문서는 개인·고객사 정보라 커밋하지 않는다.
// 실행: EXPORT_CLIP_CORPUS=1 pnpm exec vitest run --root scripts export-clip-corpus
// (vitest.config 의 include 밖이라 `pnpm test` 에는 걸리지 않는다)
// ui-hangul-ignore: 테스트 픽스처 본문(보관함에 들어갈 문서 내용)
import { describe, it } from 'vitest'
import { copyFileSync, mkdirSync, writeFileSync } from 'node:fs'
import { join, resolve } from 'node:path'
import { strToU8, zipSync } from 'fflate'
import { chromium } from '@playwright/test'
import { docxText } from '../src/main/clip/docx-text'
import { hwpText } from '../src/main/clip/hwp-text'
import { hwpxText } from '../src/main/clip/hwpx-text'
import { pdfText } from '../src/main/clip/pdf-text'
import { pptxText } from '../src/main/clip/pptx-text'
import { xlsxText } from '../src/main/clip/xlsx-text'
import { htmlToMarkdown } from '../src/main/clip/web-page'
import { writeHwp } from '../src/main/clip/hwp-fixture.test-util'
import {
  aP,
  docx,
  pPic,
  pptx,
  pSp,
  pTbl,
  wP,
  wPic,
  wTbl,
  xlsx
} from '../src/main/clip/office-fixture.test-util'

const OUT = resolve(__dirname, '..', 'test', 'fixtures', 'corpus')

const save = (name: string, text: string): void => {
  writeFileSync(join(OUT, `${name}.expected.txt`), `${text}\n`)
}

const HP =
  'xmlns:hp="http://www.hancom.co.kr/hwpml/2011/paragraph" xmlns:hs="http://www.hancom.co.kr/hwpml/2011/section"'
const hp = (...runs: string[]): string =>
  `<hp:p id="1" paraPrIDRef="0">${runs.map((t) => `<hp:run charPrIDRef="0">${t}</hp:run>`).join('')}</hp:p>`
const ht = (text: string): string => `<hp:t>${text}</hp:t>`
const htbl = (rows: string[][]): string =>
  `<hp:tbl id="9" rowCnt="${rows.length}" colCnt="${rows[0].length}">${rows
    .map(
      (cells) =>
        `<hp:tr>${cells
          .map((cell) => `<hp:tc><hp:subList>${hp(ht(cell))}</hp:subList></hp:tc>`)
          .join('')}</hp:tr>`
    )
    .join('')}</hp:tbl>`

const WEB = `<!doctype html><html lang="ko"><head><meta charset="utf-8"><title>장마철 텃밭 관리 요령</title></head>
<body><nav><a href="/">홈</a> · <a href="/blog">블로그</a></nav>
<main><article>
<h1>장마철 텃밭 관리 요령</h1>
<p>비가 길게 이어지는 장마철에는 텃밭 흙이 물을 머금어 뿌리가 숨을 쉬지 못한다. 고랑을 깊게 파서 물길을 미리 내 두면 작물이 훨씬 덜 상한다.</p>
<h2>물 빠짐부터 챙긴다</h2>
<p>두둑은 평소보다 한 뼘쯤 높게 올리고, 고랑 끝은 밭 밖으로 이어지게 판다. 비닐 멀칭은 빗물이 고이지 않게 구멍을 넉넉히 뚫는다.</p>
<ul><li>고랑 깊이 20센티미터 이상</li><li>두둑 높이 한 뼘 더</li><li>멀칭 구멍은 손가락 두 개 크기</li></ul>
<h2>병해충 살피기</h2>
<p>습한 날이 이어지면 잎에 곰팡이가 번지기 쉽다. 아랫잎을 따 주어 바람길을 내고, 병든 잎은 밭 밖으로 가져가 버린다.</p>
<table><thead><tr><th>작물</th><th>주의할 병</th><th>대처</th></tr></thead>
<tbody><tr><td>토마토</td><td>잎곰팡이병</td><td>아랫잎 정리</td></tr><tr><td>고추</td><td>탄저병</td><td>병든 열매 바로 따기</td></tr></tbody></table>
<p>장마가 끝나면 웃거름을 조금 주어 지친 작물의 힘을 북돋운다.</p>
</article></main>
<footer>© 2026 텃밭 이야기</footer></body></html>`

const PDF_HTML = `<!doctype html><html lang="ko"><head><meta charset="utf-8">
<style>body{font-family:"Apple SD Gothic Neo","Malgun Gothic",sans-serif;font-size:12pt;line-height:1.6}</style></head>
<body><h1>2026년 4분기 사업 계획</h1>
<p>우리 팀은 다음 분기에 개인 지식 보관함 앱을 비개발자에게 넓히는 데 집중한다. 설치와 연결 과정을 한 화면으로 줄이고, 자료를 넣으면 위키 문서로 정리해 주는 흐름을 다듬는다.</p>
<h2>핵심 목표</h2>
<p>첫째, 처음 쓰는 사람이 십 분 안에 첫 위키 문서를 만든다. 둘째, 한글 문서와 PDF 를 그대로 넣어도 글자가 깨지지 않는다. 셋째, 팀 동기화에서 충돌이 나도 내 수정이 사라지지 않는다.</p>
<h2>일정</h2>
<p>십이월 첫째 주까지 설계를 마치고, 셋째 주에 내부 시험판을 돌린다. 다음 해 일월에 공개 시험을 연다.</p>
</body></html>`

describe.skipIf(!process.env.EXPORT_CLIP_CORPUS)('export clip corpus', () => {
  it('writes inputs and the JS converter output', async () => {
    mkdirSync(OUT, { recursive: true })

    const docxPath = docx(
      OUT,
      'report.docx',
      wP('사업 보고', { style: 'Heading1' }) +
        wP('올해 상반기 매출은 지난해보다 늘었다. 새로 연 지점 두 곳이 성장을 이끌었다.') +
        wP('지점별 실적', { style: 'Heading2' }) +
        wTbl([
          ['지점', '매출', '비고'],
          ['서울 본점', '12억', '안정'],
          [{ text: '부산 신규', merge: 'restart' }, '4억', '개점 첫해'],
          [{ text: '', merge: 'continue' }, '5억', '하반기 전망']
        ]) +
        wP('다음 할 일', { style: 'Heading2' }) +
        wP('재고 관리 개선', { list: [1, 0] }) +
        wP('창고 위치 재배치', { list: [1, 1] }) +
        wP('교육 일정 확정', { list: [1, 0] }) +
        wPic('매장 사진') +
        wP('첫째 분기 회의', { list: [2, 0] }) +
        wP('둘째 분기 회의', { list: [2, 0] })
    )
    save('report.docx', (await docxText(docxPath)).text)

    const pptxPath = pptx(OUT, 'deck.pptx', [
      pSp([aP('분기 보고')], 'ctrTitle') + pSp([aP('2026년 3분기 영업팀')], 'subTitle'),
      pSp([aP('매출 요약')], 'title') +
        pSp([aP('국내 매출 증가'), aP('서울 지역 강세', { lvl: 1 }), aP('해외 매출 유지')], '') +
        pTbl([
          ['지역', '매출', '성장'],
          ['국내', '30억', '12%'],
          ['해외', '8억', '3%']
        ]) +
        pPic('매출 그래프'),
      pSp([aP('다음 분기 계획')], 'title') +
        pSp(
          [aP('신규 고객 확보'), aP('재구매율 개선'), aP('메모: 담당자 확인 필요', { bu: 'none' })],
          ''
        )
    ])
    save('deck.pptx', (await pptxText(pptxPath)).text)

    const xlsxPath = xlsx(OUT, 'budget.xlsx', {
      품의: [
        ['품목', '수량', '단가', '구매일'],
        ['노트북', 3, 1850000, { date: 46000 }],
        ['모니터', 5, 320000, { date: 46010 }],
        ['키보드|무선', 10, 45000, null]
      ],
      비고: [['메모'], ['다음 달 예산은 별도 품의로 올린다']]
    })
    save('budget.xlsx', await xlsxText(xlsxPath))

    const hwpxFiles: Record<string, Uint8Array> = {
      mimetype: strToU8('application/hwp+zip'),
      'Contents/section0.xml': strToU8(
        `<?xml version="1.0" encoding="UTF-8" standalone="yes" ?><hs:sec ${HP}>${[
          hp(ht('주간 업무 보고')),
          hp(ht('이번 주에는 고객 상담 열두 건을 처리했고, 그중 세 건은 다음 주로 넘어갔다.')),
          hp(
            htbl([
              ['담당', '처리', '남은 일'],
              ['김하늘', '5건', '1건'],
              ['이바다', '7건', '2건']
            ])
          ),
          hp(ht('특이 사항: 상담 예약 화면이 느리다는 의견이 두 번 들어왔다.')),
          hp('<hp:pic id="7"/>')
        ].join('')}</hs:sec>`
      )
    }
    const hwpxPath = join(OUT, 'weekly.hwpx')
    writeFileSync(hwpxPath, zipSync(hwpxFiles))
    save('weekly.hwpx', (await hwpxText(hwpxPath)).text)

    const hwpPath = writeHwp(OUT, 'minutes.hwp', [
      '회의록',
      '일시: 2026년 11월 30일 오후 세 시',
      '참석: 대표, 개발팀 네 명',
      '안건 하나. 데스크톱 앱을 새로 만드는 일정을 정했다.',
      '안건 둘. 한글 문서와 PDF 를 그대로 넣어도 글자가 깨지지 않아야 한다.',
      '결정: 다음 주까지 시험판을 만들어 돌려 본다.'
    ])
    save('minutes.hwp', (await hwpText(hwpPath)).text)

    copyFileSync(
      resolve(__dirname, '..', 'test', 'fixtures', 'pdf', 'sample.pdf'),
      join(OUT, 'sample.pdf')
    )
    save('sample.pdf', await pdfText(join(OUT, 'sample.pdf')))

    // 한글 PDF — 실제 브라우저(Playwright chromium)가 글꼴을 심어 찍는다. 글자 대응표(ToUnicode)가 있는 보통 PDF 다
    // 개발 PC 의 Chrome 을 쓴다(CHROME_CHANNEL 로 바꿀 수 있다) — 내보내기는 사람이 한 번 돌리는 일이라 브라우저를 따로 받지 않는다
    const browser = await chromium.launch({ channel: process.env.CHROME_CHANNEL ?? 'chrome' })
    try {
      const page = await browser.newPage()
      await page.setContent(PDF_HTML)
      writeFileSync(join(OUT, 'plan-ko.pdf'), await page.pdf({ format: 'A4' }))
    } finally {
      await browser.close()
    }
    save('plan-ko.pdf', await pdfText(join(OUT, 'plan-ko.pdf')))

    writeFileSync(join(OUT, 'garden.html'), WEB)
    const web = htmlToMarkdown(WEB, 'https://example.com/garden')
    save('garden.html', `# ${web.title}\n\n${web.md}`)
  }, 120_000)
})
