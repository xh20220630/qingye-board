'use strict'

const root = document.documentElement
const svgNS = 'http://www.w3.org/2000/svg'
document.addEventListener('keydown', () => root.classList.add('keyboard'), true)
document.addEventListener('pointerdown', () => root.classList.remove('keyboard'), true)

// 与 src/theme/sheet.rs 同一条肩线。底图不占用布局，弹窗长内容只在前页内滚动。
function sizeSheet(sheet) {
  const w = sheet.offsetWidth, h = sheet.offsetHeight
  if (!w || !h) return
  const dialog = sheet.tagName === 'DIALOG'
  const r = Math.max(6, Math.min(20, parseFloat(getComputedStyle(root).getPropertyValue('--corner'))))
  const drop = dialog ? 15 : sheet.matches('.library') ? 14 : 17
  const bend = dialog ? w * .41 : sheet.matches('.library') ? w * .5 : Math.min(218, w * .42)
  const shoulder = dialog ? 38 : sheet.matches('.library') ? 27 : 34
  const right = w - .5, bottom = h - .5
  const [rear, glint, face] = sheet.firstElementChild.children
  rear.setAttribute('d', `M${bend} 4 H${w-20} Q${w-10} 4 ${w-10} 14 V${drop + r} H${bend}Z`)
  glint.setAttribute('d', `M${w-49} 4.5 h29 l-${drop-4} ${drop-4}Z`)
  face.setAttribute('d', `M.5 ${r} Q.5 .5 ${r} .5 H${bend}
    c${shoulder*.52} 0 ${shoulder*.48} ${drop} ${shoulder} ${drop}
    H${right-r} Q${right} ${drop+.5} ${right} ${drop+r}
    V${bottom-r} Q${right} ${bottom} ${right-r} ${bottom}
    H${r} Q.5 ${bottom} .5 ${bottom-r}Z`)
}
const sheetObserver = new ResizeObserver(entries => entries.forEach(entry => sizeSheet(entry.target)))
for (const sheet of document.querySelectorAll('.sheet,dialog')) {
  if (sheet.tagName === 'DIALOG') {
    const scroll = element('div','dialogBody')
    scroll.append(...sheet.childNodes)
    sheet.append(scroll)
  }
  const bg = document.createElementNS(svgNS,'svg')
  bg.classList.add('paper')
  bg.setAttribute('aria-hidden','true')
  for (let i=0; i<3; i++) bg.append(document.createElementNS(svgNS,'path'))
  sheet.prepend(bg)
  sheetObserver.observe(sheet)
  sizeSheet(sheet)
}

const host = window.chrome?.webview
if (host) {
  root.classList.add('embedded')
  // WebView2 获得焦点后，工作台的快捷键不会再到达外层 GPUI。
  document.addEventListener('keydown', event => {
    if (!event.ctrlKey || event.altKey || event.metaKey || event.shiftKey || event.isComposing) return
    const key = event.key.toLowerCase()
    if (!/^[jkm,0-9]$/.test(key) || document.querySelector('dialog[open]')) return
    event.preventDefault()
    if (!event.repeat) host.postMessage(key)
  })
  host.addEventListener('message', ({data}) => {
    if (!data?.tokens || !['dark','light'].includes(data.theme)) return
    root.dataset.theme = data.theme
    for (const [key, value] of Object.entries(data.tokens)) root.style.setProperty('--' + key, value)
    document.querySelectorAll('.sheet,dialog[open]').forEach(sizeSheet)
    draw()
  })
  host.postMessage('theme')
}

function toggleVoiceSearch(show) {
  $('voiceFilter').hidden = !show
  $('searchVoices').setAttribute('aria-expanded', show)
  setIcon($('searchVoices'), show ? 'x' : 'search', show ? '关闭搜索' : '搜索音色')
  if (show) $('voiceQuery').focus()
  else {
    $('voiceQuery').value = ''
    filterVoices()
    $('searchVoices').focus()
  }
}
function filterVoices() {
  const query = $('voiceQuery').value.trim().toLocaleLowerCase()
  let visible = 0
  for (const row of $('voiceList').children) {
    row.hidden = !row.textContent.toLocaleLowerCase().includes(query)
    if (!row.hidden) visible++
  }
  $('voiceCount').textContent = query ? visible + ' / ' + voices().length : voices().length
  $('emptyVoices').hidden = visible > 0
  $('emptyVoices').textContent = query ? '没有匹配的音色，试试其他名称' : '选择本机模型后，即可查看可用音色'
}
$('searchVoices').onclick = () => toggleVoiceSearch($('voiceFilter').hidden)
$('voiceQuery').oninput = filterVoices
$('voiceQuery').onkeydown = event => {
  if (event.isComposing) return
  if (event.key === 'Escape') {
    event.preventDefault()
    toggleVoiceSearch(false)
  } else if (event.key === 'Enter') {
    $('voiceList').querySelector('.voice:not([hidden]) .voiceName')?.click()
  }
}
$('voiceList').onkeydown = event => {
  if (!['ArrowUp','ArrowDown'].includes(event.key)) return
  const buttons = Array.from($('voiceList').querySelectorAll('.voice:not([hidden]) .voiceName'))
  const i = buttons.indexOf(event.target)
  if (i === -1) return
  event.preventDefault()
  buttons[(i + (event.key === 'ArrowUp' ? -1 : 1) + buttons.length) % buttons.length].focus()
}
$('copyScript').onclick = () => copyText($('script').value,'已复制朗读文本')
$('seek').onpointermove = event => {
  if (!active()?.length || event.pointerType !== 'mouse') return
  const bounds = $('seek').getBoundingClientRect()
  const position = Math.min(1, Math.max(0, (event.clientX - bounds.left) / bounds.width))
  $('waveTip').textContent = timestamp(active().seconds * position)
  $('waveTip').style.left = 'clamp(4.5ch, ' + (position * 100) + '%, 100% - 4.5ch)'
  $('waveTip').hidden = false
}
$('seek').onpointerleave = () => { $('waveTip').hidden = true }
$('seek').onblur = $('seek').onpointerleave
