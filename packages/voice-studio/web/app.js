'use strict'
const $ = id => document.getElementById(id)
document.documentElement.dataset.theme = new URLSearchParams(location.search).get('theme') === 'light' ? 'light' : 'dark'
const paths = {
  cut:'M9 6a3 3 0 1 1-6 0 3 3 0 0 1 6 0ZM9 18a3 3 0 1 1-6 0 3 3 0 0 1 6 0ZM8 8l13 12M8 16 21 4',
  people:'M12 8a4 4 0 1 1-8 0 4 4 0 0 1 8 0ZM1.5 20v-1a5 5 0 0 1 5-5h3a5 5 0 0 1 5 5v1M16 4a4 4 0 0 1 0 8m1 2a5 5 0 0 1 5 5v1',
  zoom:'M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0zm-2 5 6 6M7 10h6m-3-3v6',
  fit:'M8 4H3v5m13-5h5v5M3 15v5h5m8 0h5v-5M7 12h10',
  undo:'M4 5v6h6M4 11a8.5 8.5 0 1 1 1.5 6',
  range:'M6 4H3v16h3M18 4h3v16h-3M7 12h10m-8-2-2 2 2 2m6-4 2 2-2 2',
  pen:'m15 5 4 4m-15 11 4-1L21 6a2.8 2.8 0 0 0-4-4L4 15l-1 6zM13 21h8',
  library:'M4 6v14m5-16v16m4-12v12m3-15 5 14',
  link:'M10 13a5 5 0 0 0 7 0l3-3a5 5 0 0 0-7-7l-2 2m3 6a5 5 0 0 0-7 0l-3 3a5 5 0 0 0 7 7l2-2',
  search:'M17 10a7 7 0 1 1-14 0 7 7 0 0 1 14 0zm-2 5 6 6',
  next:'m9 5 7 7-7 7',
  video:'M3 5h12v14H3zM15 10l6-4v12l-6-4z',
  code:'m7 7-5 5 5 5m10-10 5 5-5 5M14 4l-4 16',
  settings:'M9 3l1-1h4l1 3 2 1 3-.4 2 3-2 3v1l2 3-2 3-3-.4-2 1-1 3h-4l-1-3-2-1-3 .4-2-3 2-3v-1L2 8.6l2-3 3 .4 2-1z M16 12a4 4 0 1 1-8 0 4 4 0 0 1 8 0',
  cpu:'M5 5h14v14H5z M9 9h6v6H9z M9 2v3m6-3v3m-6 14v3m6-3v3M2 9h3m-3 6h3m14-6h3m-3 6h3',
  chevrons:'m8 8 4-4 4 4m-8 8 4 4 4-4',down:'m6 9 6 6 6-6',
  mic:'M9 5a3 3 0 0 1 6 0v6a3 3 0 0 1-6 0zM5 10v1a7 7 0 0 0 14 0v-1M12 18v4m-4 0h8',
  upload:'M4 15v5h16v-5M12 3v12M7 8l5-5 5 5',
  download:'M4 15v5h16v-5M12 3v12m-5-5 5 5 5-5',
  layers:'M2 8l10-5 10 5-10 5zM2 13l10 5 10-5M2 17l10 5 10-5',
  shuffle:'M3 6h2c6 0 7 12 13 12h3l-3 3m3-3-3-3M3 18h2q3 0 5-4m4-5q2-3 5-3h2l-3-3m3 3-3 3',
  trash:'M3 6h18M8 6V3h8v3M5 6l1 15h12l1-15m-9 4v7m4-7v7',
  sound:'M3 10v4m4-8v12m5-15v18m5-14v10m4-7v4',
  play:'M6 4.8a.8.8 0 0 1 1.2-.7l12 7.2a.8.8 0 0 1 0 1.4l-12 7.2a.8.8 0 0 1-1.2-.7z',
  pause:'M6 4h3v16H6zM15 4h3v16h-3z',stop:'M6 5h12q1 0 1 1v12q0 1-1 1H6q-1 0-1-1V6q0-1 1-1z',
  volume:'M3 9h4l5-4v14l-5-4H3zM16 8q4 4 0 8m3-11q7 7 0 14', mute:'M3 9h4l5-4v14l-5-4H3zM16 9l6 6m0-6-6 6',
  lock:'M5 10h14v11H5zM8 10V7a4 4 0 1 1 8 0v3M12 14v3',x:'M6 6l12 12M18 6 6 18',
  folder:'M3 6a2 2 0 0 1 2-2h5l2 3h7a2 2 0 0 1 2 2v10H3z',
  refresh:'M20 9a8 8 0 1 0 0 6m0-11v5h-5',
  copy:'M8 8h12v13H8z M4 16H3V3h12v1',check:'M4 12l5 5L20 6',
  dots:'M5 12h.5m6.25 0h.5m6.25 0h.5'
}
function icon(name) {
  return '<svg aria-hidden="true" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="' +
    (name === 'dots' ? '3' : '1.75') + '" stroke-linecap="round" stroke-linejoin="round"><path d="' +
    paths[name] + '"/></svg>'
}
document.querySelectorAll('[data-i]').forEach(el => { el.innerHTML = icon(el.dataset.i) })
const sampleLines = [
  '傍晚的风从窗边吹进来，桌上的书刚好翻到下一页。\n今天的事就先写到这里，我们明天接着聊。',
  '我先看看 retry 函数怎么处理失败，再告诉你 timeout 是多少。',
  '你好，能听清我的声音吗？\n你可以直接说出想法。等你说完，我们再一起整理。'
]
const state = {
  token: location.hash.slice(1) || sessionStorage.getItem('session') || '',
  catalog: null, model: '', voice: '', ref: null, result: null, tab: 'ref',
  busy: false, device: 'auto', status: {}, controller: null, example: 0, exporting: false
}
if (location.hash) history.replaceState(null, '', location.pathname + location.search)
const model = () => state.catalog?.models.find(m => m.id === state.model)
const voice = id => state.catalog?.voices.find(v => v.id === (id || state.voice))
const voices = () => state.catalog?.voices.filter(v => v.engine === model()?.engine) || []
const active = () => state.tab === 'ref' ? state.ref : state.result
function formatTime(s) {
  const clock = [Math.floor(s/60)%60, Math.floor(s%60)]
  if (s >= 3600) clock.unshift(Math.floor(s/3600))
  return clock.map(n => String(n).padStart(2,'0')).join(':')
}
const setIcon = (el, name, label) => {
  el.innerHTML = '<i>' + icon(name) + '</i>'
  el.title = label
  el.setAttribute('aria-label', label)
}
function element(tag, className, content) {
  const el = document.createElement(tag)
  el.className = className
  if (content !== undefined) el.textContent = content
  return el
}
let toastTimer
function notify(text) {
  const banner = $('toast')
  const target = document.querySelector('dialog[open] .dialogBody') || document.body
  target.append(banner)
  banner.textContent = text
  banner.hidden = false
  clearTimeout(toastTimer)
  toastTimer = setTimeout(() => { banner.hidden = true }, 3800)
}
function fail(error) {
  if (error.name !== 'AbortError') notify(error.message || String(error))
}
async function api(url, opts = {}) {
  const headers = new Headers(opts.headers)
  headers.set('Authorization', 'Bearer ' + state.token)
  const res = await fetch(url, {...opts, headers})
  if (res.status === 401 && !$('login').open) $('login').showModal()
  if (!res.ok) {
    const detail = await res.json().catch(() => ({}))
    throw new Error(detail.error || '请求失败，请检查本机服务。')
  }
  return res
}
const post = (url, data, extra = {}) => api(url, {
  method:'POST', headers:{'Content-Type':'application/json'}, body:JSON.stringify(data), ...extra
})
const store = () => post('/ui/settings', {model:state.model, voice:state.voice, device:state.device})
function settingsForSpeech() {
  const options = { model:state.model, voice:state.voice }
  if ($('layer').checked) {
    options.voice_b = $('voiceB').value
    options.mix = +$('share').value / 100
  }
  return options
}

const RATE = 24000
class Take {
  constructor(label) {
    this.label = label
    this.samples = new Int16Array(RATE * 4)
    this.length = 0
    this.peaks = []
    this.peak = 1
  }
  get seconds() { return this.length / RATE }
  append(pcm) {
    if (this.length + pcm.length > this.samples.length) {
      const next = new Int16Array(Math.max(this.length + pcm.length, this.samples.length*2))
      next.set(this.samples)
      this.samples = next
    }
    this.samples.set(pcm, this.length)
    for (let i = 0; i < pcm.length; i++) {
      const slot = Math.floor((i + this.length)/240)
      const level = Math.abs(pcm[i])
      this.peaks[slot] = Math.max(this.peaks[slot] || 0, level)
      this.peak = Math.max(this.peak, level)
    }
    this.length += pcm.length
  }
  bytes() { return new Uint8Array(this.samples.buffer, 0, this.length*2) }
}
let context, gain
let cursor = 0, anchor = 0, scheduled = 0, playing = false, rate = 1, muted = false
let animation, drawing = false
function collectContext() {
  if (!context) {
    context = new AudioContext({sampleRate:RATE})
    gain = context.createGain()
    gain.connect(context.destination)
  }
  return context
}
function now() {
  if (!playing || !context) return cursor
  return Math.min(scheduled / RATE, cursor + Math.max(0,context.currentTime-anchor)*rate)
}
const sources = new Set()
function pause() {
  cursor = now()
  playing = false
  for (const node of sources) {
    node.onended = null
    node.stop()
    node.disconnect()
  }
  sources.clear()
  cancelAnimationFrame(animation)
  updatePlayer()
}
function enqueue() {
  if (!playing) return
  const take = active()
  if (!take || take.length <= scheduled) return
  const ctx = collectContext()
  let when = anchor + (scheduled/RATE - cursor)/rate
  // If synthesis stalls, restart the clock at the first unplayed sample.
  if (when < ctx.currentTime) {
    cursor = scheduled / RATE
    anchor = when = ctx.currentTime + 0.035
  }
  const buffer = ctx.createBuffer(1, take.length - scheduled, RATE)
  const floats = buffer.getChannelData(0)
  for (let i = 0; i < floats.length; i++) floats[i] = take.samples[scheduled+i]/32768
  const node = ctx.createBufferSource()
  node.buffer = buffer
  node.playbackRate.value = rate
  node.connect(gain)
  sources.add(node)
  node.onended = () => {
    node.disconnect()
    sources.delete(node)
    if (!sources.size && !(state.busy && state.tab === 'out')) finishPlayback()
  }
  node.start(when)
  scheduled = take.length
}
function finishPlayback() {
  playing = false
  cursor = 0
  cancelAnimationFrame(animation)
  updatePlayer()
}
function refreshTime() {
  const seconds = now()
  $('elapsed').textContent = formatTime(seconds)
  $('seek').value = seconds
  draw()
  if (playing) animation = requestAnimationFrame(refreshTime)
}
function play() {
  const take = active()
  if (!take?.length || playing) return
  const ctx = collectContext()
  ctx.resume().catch(fail)
  if (cursor >= take.seconds-0.01) cursor = 0
  scheduled = Math.floor(cursor * RATE)
  anchor = ctx.currentTime + (state.busy ? .17 : .02)
  playing = true
  enqueue()
  updatePlayer()
  refreshTime()
}
function switchTab(tab) {
  pause()
  state.tab = tab
  cursor = 0
  updatePlayer()
}
function updatePlayer() {
  const take = active()
  const out = state.tab === 'out'
  $('refTab').classList.toggle('active', !out)
  $('outTab').classList.toggle('active', out)
  $('refTab').setAttribute('aria-pressed', !out)
  $('outTab').setAttribute('aria-pressed', out)
  $('refTab').disabled = !state.ref || state.busy
  $('outTab').disabled = !state.result
  $('play').disabled = !take?.length
  setIcon($('play'), playing?'pause':'play', playing?'暂停':'播放')
  $('save').disabled = state.busy || state.exporting || !state.result?.length || !out
  $('save').title = out ? '导出当前合成结果，保留原始语速' : '生成语音后，切到合成结果即可导出'
  $('seek').max = take?.seconds || 1
  $('seek').disabled = !take?.length
  if (!take?.length) $('waveTip').hidden = true
  $('seek').value = now()
  $('elapsed').textContent = formatTime(now())
  $('duration').textContent = formatTime(take?.seconds || 0)
  const note = out && take?.previous ? ' · 上次结果' : out && state.busy && take?.length ? ' · 生成中' : ''
  $('clipNote').textContent = (take?.label || voice()?.name || '') + note
  $('editRef').hidden = out || state.busy || voice()?.source !== 'local'
  $('waveArea').classList.toggle('preparing', state.busy && !take?.length)
  $('waveMessage').textContent = take?.length ? '' : state.busy ? '正在准备声音…' :
    !model() ? '请选择本地合成模型' : model().cloning ? '正在读取参考录音…' : '选择预设音色，点击「开始朗读」试听'
  document.querySelectorAll('.avatar').forEach(btn => {
    btn.classList.toggle('playing', !out && playing && btn.dataset.id === state.voice)
    btn.querySelector('.preview').innerHTML = icon(btn.classList.contains('playing')?'pause':'play')
  })
  draw()
}
function draw() {
  if (drawing) return
  drawing = true
  requestAnimationFrame(() => {
    drawing = false
    const take = active()
    const canvas = $('wave')
    const w = canvas.clientWidth, h = canvas.clientHeight
    if (!w || !h) return
    const dpr = window.devicePixelRatio || 1
    if (canvas.width !== Math.round(w*dpr) || canvas.height !== Math.round(h*dpr)) {
      canvas.width = Math.round(w*dpr)
      canvas.height = Math.round(h*dpr)
    }
    const ctx = canvas.getContext('2d')
    ctx.setTransform(dpr,0,0,dpr,0,0)
    ctx.clearRect(0,0,w,h)
    if (!take?.length) return
    const style = getComputedStyle(canvas)
    const color = name => style.getPropertyValue('--' + name).trim()
    const progress = now()/take.seconds
    const count = Math.max(1, Math.floor(w / 3.8))
    const stride = w / count
    const peaks = take?.peaks || []
    const wave = color('blue'), past = color('focus')
    const center = (h - 18) / 2
    ctx.fillStyle = color('line')
    for (let i=0; i<=40; i++) {
      ctx.fillRect(Math.floor((w-1)*i/40), 0, 1, i%10 ? 3 : 7)
    }
    for (let i = 0; i < count; i++) {
      const left = Math.floor(i * peaks.length/count)
      const right = Math.ceil((i+1) * peaks.length/count)
      let peak = 0
      for(let j = left; j < right; j++) peak = Math.max(peak, peaks[j])
      const height = Math.max(2, Math.pow(peak/take.peak, .72)*(h-36))
      ctx.fillStyle = i/count < progress ? past : wave
      ctx.beginPath()
      ctx.roundRect(i*stride+.6,center - height*.5,2.5,height,1.25)
      ctx.fill()
    }
    if (progress > .001) {
      const x = Math.min(w-1, Math.floor(w*progress))
      ctx.fillStyle = past
      ctx.fillRect(x, 0, 1, h-20)
      ctx.beginPath()
      ctx.arc(x+.5, 3, 3, 0, Math.PI*2)
      ctx.fill()
    }
    ctx.fillStyle = color('muted')
    ctx.font = '12px Consolas, monospace'
    for (let i=0; i<=4; i++) {
      ctx.textAlign = i===0 ? 'left' : i===4 ? 'right' : 'center'
      ctx.fillText(timestamp(take.seconds*i/4), w*i/4, h-3)
    }
  })
}
new ResizeObserver(draw).observe($('waveArea'))
$('play').onclick = () => playing ? pause() : play()
$('seek').oninput = () => {
  const resume = playing, value = +$('seek').value
  pause()
  cursor = value
  if (resume) play()
  else updatePlayer()
}
$('volume').onclick = () => {
  muted = !muted
  collectContext()
  gain.gain.setTargetAtTime(muted?0:1, context.currentTime, .01)
  setIcon($('volume'),muted?'mute':'volume',muted?'取消静音':'静音')
}
$('rate').onchange = () => {
  const resume = playing
  pause()
  rate = +$('rate').value
  if (resume) play()
}
$('refTab').onclick = () => switchTab('ref')
$('outTab').onclick = () => switchTab('out')

let previewVersion = 0
async function loadRef(autoplay = false) {
  const current = ++previewVersion
  state.ref = null
  switchTab('ref')
  if (!model()?.cloning || !voice()) return
  const label = voice().name
  const res = await api('/v1/voices/' + encodeURIComponent(state.voice) + '/sample?reference=1')
  const buffer = await res.arrayBuffer()
  const decoded = await collectContext().decodeAudioData(buffer)
  if (current !== previewVersion) return
  const take = new Take(label)
  take.append(Int16Array.from(decoded.getChannelData(0), v => Math.round(Math.max(-1, Math.min(v, 1))*32767)))
  state.ref = take
  updatePlayer()
  if (autoplay && state.tab === 'ref' && !$('speech').hidden && !document.querySelector('dialog[open]')) play()
}
function voiceNote(v) {
  return v.source === 'preset' ? '预设音色' :
    ({drawcast:'Drawcast', shengjian:'声笺'}[v.source] || '本机录音') + ' · ' + formatTime(v.seconds)
}
function libraryNote(v) {
  return (state.catalog.assistant_voice === v.id ? '青野 AI · ' : '') + voiceNote(v)
}
function renderLibrary() {
  const list = $('voiceList')
  const oldScroll = list.scrollTop
  list.replaceChildren()
  $('addRow').hidden = !model()?.cloning
  $('modelName').textContent = model()?.name || '选择本地模型'
  $('modelHint').textContent = model()?.variant || ''
  $('modelBtn').title = !model() ? '选择或扫描本机合成模型' :
    model().name + ' · ' + model().variant + (model().cloning ? ' · 支持声音复刻' : ' · 仅预设音色')
  $('modelBtn').setAttribute('aria-label','选择合成模型，' + $('modelBtn').title)
  const colors = ['blue','coral','green','gold','pink','cyan']
  for (const [index, v] of voices().entries()) {
    const current = v.id === state.voice
    const row = element('div', 'voice' + (current ? ' current' : ''))
    const avatar = element('button', 'avatar')
    const desc = element('button', 'voiceName stack')
    const title = element('strong','',v.name)
    title.title = v.name
    desc.append(title, element('small','',libraryNote(v)))
    desc.setAttribute('aria-pressed',current)
    desc.onclick = () => choose(v.id)
    desc.dataset.id = v.id
    avatar.style.setProperty('--tint', 'var(--' + colors[index % colors.length] + ')')
    avatar.dataset.id = v.id
    avatar.title = model().cloning ? '试听 ' + v.name : '选择 ' + v.name
    avatar.setAttribute('aria-label',avatar.title)
    const pattern = element('i','pattern')
    pattern.innerHTML = icon('sound')
    avatar.append(pattern, element('i','preview'))
    avatar.onclick = () => {
      if (!model().cloning) { choose(v.id); return }
      if (current && state.tab === 'ref' && state.ref) {
        playing ? pause() : play()
      } else choose(v.id, true)
    }
    row.append(avatar, desc)
    if (current) {
      const check = element('i','check')
      check.innerHTML = icon('check')
      row.append(check)
    }
    const detail = element('button','icon')
    setIcon(detail,'dots',v.name + ' · 音色详情')
    detail.onclick = () => showDetail(v)
    row.append(detail)
    list.append(row)
  }
  filterVoices()
  list.scrollTop = oldScroll
  const previous = $('voiceB').value
  $('voiceB').replaceChildren(...voices().filter(v => v.id !== state.voice).map(v => new Option(v.name,v.id)))
  if (Array.from($('voiceB').options).some(o => o.value === previous)) $('voiceB').value = previous
  $('layer').disabled = voices().length < 2
  updatePlayer()
  updateActions()
}
function choose(id, listen = false) {
  if (state.busy || !voice(id)) return
  const focused = $('voiceList').contains(document.activeElement)
  state.voice = id
  localStorage.setItem('voice.'+state.model,id)
  renderLibrary()
  if (focused) {
    const sel = listen ? '.avatar' : '.voiceName'
    $('voiceList').querySelector('.current ' + sel)?.focus({preventScroll:true})
  }
  loadRef(listen).catch(fail)
  store().catch(fail)
}
async function sync(refresh = false) {
  const data = await (await api('/v1/models' + (refresh ? '?refresh=1':''))).json()
  state.catalog = data
  state.device = data.device
  state.model = data.model
  state.voice = data.voice
  $('device').value = state.device
  report(data.status)
  renderLibrary()
  await loadRef()
}
function showModels() {
  $('choices').replaceChildren()
  for (const m of state.catalog.models) {
    const option = element('button','choice' + (state.model === m.id ? ' selected':''))
    const symbol = element('i','')
    symbol.innerHTML = icon(m.id === state.model ? 'check' : 'cpu')
    option.append(symbol, element('strong','',m.name+' · '+m.variant),
      element('span','',m.cloning ? '支持录音复刻与预设音色':'预设音色，使用 CPU'),
      element('small','',m.model))
    option.onclick = () => {
      $('models').close()
      if (state.model === m.id) return
      state.model = m.id
      const saved = localStorage.getItem('voice.'+m.id)
      $('layer').checked = false
      $('layerPanel').hidden = true
      choose(voices().find(v => v.id === saved)?.id || voices()[0].id)
    }
    $('choices').append(option)
  }
  if (!$('models').open) $('models').showModal()
}
$('modelBtn').onclick = showModels
$('scan').onclick = async () => {
  try { await sync(true); showModels(); notify('扫描完成，共找到 '+state.catalog.models.length+' 个模型。') } catch(e) { fail(e) }
}
$('folder').onclick = () => {
  if (window.chrome?.webview) window.chrome.webview.postMessage('models')
  else copyText(state.catalog.folder,'已复制模型目录')
}
$('layer').onchange = () => {
  $('layerPanel').hidden = !$('layer').checked
  if ($('layer').checked) $('voiceB').scrollIntoView({block:'nearest'})
}
$('share').oninput = () => {
  $('primaryPct').textContent = 100 - +$('share').value + '%'
  $('secondaryPct').textContent = $('share').value + '%'
}
let assistantRead, settingVoice = false
function displayAssistantVoice() {
  const selected = state.catalog.assistant_voice
  const current = selected === $('details').dataset.voice
  const status = $('assistantVoiceStatus')
  status.classList.toggle('selected', current)
  const name = selected ? voice(selected)?.name || '原音色不可用' : 'Windows 系统语音'
  status.textContent = current ? '青野 AI 正在使用此音色朗读回复' : '青野 AI 当前声音 · ' + name
  const button = $('assistantVoice')
  button.disabled = settingVoice
  $('editVoice').disabled = settingVoice
  $('deleteVoice').disabled = settingVoice
  button.querySelector('i').innerHTML = icon(current ? 'refresh' : 'sound')
  button.querySelector('span').textContent = settingVoice ? '正在设置…' :
    current ? '恢复 Windows 系统语音' : '使用此音色朗读青野 AI 回复'
}
function updateAssistantVoice(id) {
  if (state.catalog.assistant_voice !== id) {
    state.catalog.assistant_voice = id
    for (const item of $('voiceList').querySelectorAll('.voiceName')) {
      const v = voice(item.dataset.id)
      if (v) item.querySelector('small').textContent = libraryNote(v)
    }
  }
}
$('assistantVoice').onclick = async () => {
  if (settingVoice) return
  assistantRead?.abort()
  const id = $('details').dataset.voice
  settingVoice = true
  displayAssistantVoice()
  try {
    const chosen = state.catalog.assistant_voice === id ? null : id
    const data = await (await post('/v1/assistant/voice', {voice:chosen})).json()
    updateAssistantVoice(data.voice)
  } catch(e) { fail(e) }
  finally {
    settingVoice = false
    displayAssistantVoice()
  }
}
$('details').addEventListener('close', () => assistantRead?.abort())
async function showDetail(v) {
  $('details').dataset.voice = v.id
  $('detailHeader').textContent = v.name
  const preset = v.source === 'preset'
  $('detailOrigin').textContent = preset ? voiceNote(v) : voiceNote(v) + (v.source !== 'local' ? ' · 只读' : '') +
    ' · 所选范围 ' + timestamp(v.start) + ' – ' + timestamp(Math.min(v.start + v.duration, v.seconds)) +
    (v.speaker ? ' · 说话人 ' + v.speaker + ' · 保留 ' + timestamp(v.retained) : '')
  $('editVoice').hidden = v.source !== 'local'
  $('detailTranscript').hidden = $('saveOriginal').hidden = preset
  $('saveOriginal').onclick = async () => {
    try {
      const res = await api('/v1/voices/' + encodeURIComponent(v.id) + '/sample')
      downloadBlob(await res.blob(), '完整录音.wav')
    } catch(e) { fail(e) }
  }
  $('detailText').textContent = v.text
  $('deleteVoice').hidden = v.source !== 'local'
  $('deleteVoice').innerHTML = '<i>' + icon('trash') + '</i>删除录音'
  let confirmDelete = false
  $('deleteVoice').onclick = async () => {
    if (!confirmDelete) {
      confirmDelete = true
      $('deleteVoice').innerHTML = '<i>' + icon('trash') + '</i>确认永久删除'
      return
    }
    try {
      await api('/v1/voices/'+v.id,{method:'DELETE'})
      $('details').close()
      await sync()
      notify('录音已删除')
    } catch(e) { fail(e) }
  }
  displayAssistantVoice()
  $('details').showModal()
  // 原生设置也能更换声音，打开详情时只同步这一项，保留当前工作室的选择和播放。
  if (settingVoice) return
  const read = assistantRead = new AbortController()
  try {
    const data = await (await api('/v1/models', {signal:read.signal})).json()
    if (!read.signal.aborted) {
      updateAssistantVoice(data.assistant_voice)
      displayAssistantVoice()
    }
  } catch (e) { fail(e) }
}
function updateActions() {
  const busy = state.busy
  const retry = !$('speechError').hidden
  $('generate').disabled = !busy && (!state.model || !$('script').value.trim() || $('script').value.length > 3000)
  $('generate').querySelector('i').innerHTML = icon(busy ? 'stop' : retry ? 'refresh' : 'sound')
  $('generate').querySelector('span').textContent = busy ? '停止生成' : retry ? '重新朗读' : '开始朗读'
  $('generate').classList.toggle('stop',busy)
  $('generateKey').textContent = busy ? 'Esc' : 'Ctrl + Enter'
  $('count').querySelector('b').textContent = $('script').value.length
  $('script').readOnly = busy
  $('clear').disabled = busy || !$('script').value
  $('copyScript').disabled = !$('script').value
  $('example').disabled = busy
  $('modelBtn').disabled = busy
  $('device').disabled = busy
  $('videoTab').disabled = busy
  document.querySelector('#speech aside').inert = busy
}
function draft() {
  if (!sampleLines.includes($('script').value)) {
    localStorage.removeItem('lastDraft')
    $('example').querySelector('span').textContent = '换个示例'
  }
  localStorage.setItem('draft',$('script').value)
  $('draftState').hidden = !$('script').value
  updateActions()
}
$('script').value = localStorage.getItem('draft') ?? sampleLines[0]
$('draftState').hidden = !localStorage.getItem('draft')
if (localStorage.getItem('lastDraft')) $('example').querySelector('span').textContent = '恢复草稿'
$('script').oninput = draft
$('example').onclick = () => {
  const el = $('script')
  const last = localStorage.getItem('lastDraft')
  if (last) {
    el.value = last
    draft()
    return
  }
  if (el.value && !sampleLines.includes(el.value)) {
    localStorage.setItem('lastDraft', el.value)
    $('example').querySelector('span').textContent = '恢复草稿'
  }
  state.example = (state.example+1) % sampleLines.length
  el.value = sampleLines[state.example]
  draft()
}
$('clear').onclick = () => {
  const el = $('script')
  el.focus()
  el.select()
  document.execCommand('delete')
  draft()
}
document.addEventListener('keydown', e => {
  if (document.querySelector('dialog[open]') || $('speech').hidden) return
  if (e.key === 'Enter' && e.ctrlKey && !e.isComposing) {
    e.preventDefault()
    if (!$('generate').disabled) $('generate').click()
  }
  if (e.key === 'Escape' && state.busy) state.controller?.abort()
  if (e.code === 'Space' && !['INPUT','TEXTAREA','SELECT','BUTTON'].includes(e.target.tagName)) {
    e.preventDefault()
    $('play').click()
  }
})
const phases = { starting:'正在启动语音引擎', loading:'正在加载模型', generating:'正在合成' }
function speechError(message = '') {
  $('speechError').hidden = !message
  $('speechErrorText').textContent = message ? '合成失败 · ' + message : ''
  updateActions()
}
$('dismissSpeechError').onclick = () => {
  speechError()
  $('generate').focus()
}
async function generate() {
  if (state.busy) {
    state.controller?.abort()
    return
  }
  const config = settingsForSpeech()
  const prev = state.result
  if (!voice() || (config.voice_b && !voice(config.voice_b))) {
    speechError('未找到这个音色，请重新选择。')
    return
  }
  const take = new Take(voice().name + (config.voice_b ? ' + ' + voice(config.voice_b).name : ''))
  const controller = new AbortController()
  state.controller = controller
  state.busy = true
  state.result = take
  switchTab('out')
  speechError()
  const started = performance.now()
  let first = true, carry = null, lastAudio = started, timedOut = false
  const loading = setInterval(async () => {
    if (performance.now() - lastAudio > 210000) {
      timedOut = true
      controller.abort()
      return
    }
    if (!first) return
    await refreshStatus()
    if (!first || state.controller !== controller) return
    const seconds = Math.floor((performance.now() - started)/1000)
    const { phase, waiting } = state.status
    const wait = waiting ? '正在等待语音引擎' :
      phase === 'generating' ? (config.voice_b ? '正在对齐两次朗读' : '正在合成首段') :
      phases[phase] || '正在准备声音'
    $('waveMessage').textContent = wait + ' · ' + seconds + ' 秒'
  }, 1000)
  try {
    // 播放设备可能挂起，朗读请求和文件导出不应依赖音频设备就绪。
    if ($('autoplay').checked) {
      try { collectContext().resume().catch(fail) } catch (e) { fail(e) }
    }
    const res = await post('/v1/audio/speech',{ ...config, input:$('script').value.trim(), stream:true },
      {signal:controller.signal})
    const reader = res.body.getReader()
    while (true) {
      let {value,done} = await reader.read()
      if (done) break
      lastAudio = performance.now()
      // A network read can end in the middle of a 16-bit PCM sample.
      if (carry !== null) {
        const joined = new Uint8Array(value.length+1)
        joined[0] = carry
        joined.set(value,1)
        value = joined
      }
      carry = value.length % 2 ? value[value.length-1] : null
      const size = Math.floor(value.length/2)
      if (!size) continue
      take.append(new Int16Array(value.buffer,value.byteOffset,size))
      if (first) take.latency = (lastAudio-started)/1000
      try {
        if (first && $('autoplay').checked) play()
        else if (playing) enqueue()
      } catch {
        pause()
        notify('无法自动播放，合成完成后仍可导出音频。')
      }
      first = false
      updatePlayer()
    }
    controller.signal.throwIfAborted()
    if (carry !== null || !take.length) throw new Error('音频未完整返回，请重试。')
    $('meta').textContent = '首段 '+take.latency.toFixed(2)+' 秒 · 24 kHz · 单声道'
  } catch(e) {
    pause()
    state.result = prev
    if (prev) prev.previous = true
    switchTab(prev ? 'out' : 'ref')
    if (timedOut) speechError('本机语音服务长时间没有响应，请重开工作室后重试。')
    else if (controller.signal.aborted) notify('已停止生成')
    else if (e instanceof TypeError) speechError(first ? '无法连接本机语音服务，请重新打开工作室。' : '音频传输中断，请重新朗读。')
    else speechError(e.message || '请检查模型和音色后重试。')
  } finally {
    clearInterval(loading)
    state.controller = null
    state.busy = false
    if (playing && !sources.size) finishPlayback()
    updateActions()
    updatePlayer()
    refreshStatus()
  }
}
$('generate').onclick = generate
function downloadBlob(blob, filename) {
  const url = URL.createObjectURL(blob)
  const a = document.createElement('a')
  a.href = url
  a.download = filename
  document.body.append(a)
  a.click()
  a.remove()
  setTimeout(() => URL.revokeObjectURL(url), 60000)
}
$('format').onchange = () => {
  $('save').querySelector('span').textContent = '导出 '+$('format').value.toUpperCase()
}
$('save').onclick = async () => {
  const take = state.result
  if (!take?.length || state.busy) return
  const fmt = $('format').value
  state.exporting = true
  updatePlayer()
  try {
    const res = await api('/ui/export/'+fmt,{method:'POST',body:take.bytes()})
    downloadBlob(await res.blob(), '青野语音-'+new Date().toISOString().slice(0,19).replace(/[T:]/g,'-')+'.'+fmt)
  } catch(e) { fail(e) }
  finally { state.exporting = false; updatePlayer() }
}

let recording, stream, recTimer, volumeFrame, file, reviewUrl, saving, takeVersion = 0
let materialSeconds = 0, metadataTimer, transcriptTask, openingMic = false
const maxRecording = 7200, maxFileSize = 1024 ** 3

function selectedRange() {
  if (!file || metadataTimer || materialSeconds > maxRecording) return null
  const from = $('refStart'), length = $('refLength')
  if (!from.validity.valid || !length.validity.valid) return null
  const start = +from.value, remaining = (materialSeconds || maxRecording) - start
  if (!from.value || remaining <= 0) return null
  const duration = length.value ? +length.value : remaining
  return {start, duration:duration >= remaining - 1e-6 ? remaining : duration}
}
function setRange(start, duration) {
  $('refStart').value = start
  $('refLength').value = duration ? +duration.toFixed(6) : ''
}
function referenceForm(range) {
  const form = new FormData()
  form.set('start', range.start)
  form.set('duration', range.duration)
  form.set('audio', file, file.name || (file.type === 'audio/wav' ? 'track.wav' : 'take.webm'))
  return form
}
function updateReference() {
  const range = selectedRange()
  const full = range && range.start === 0 && range.duration === (materialSeconds || maxRecording)
  const busy = !!saving || openingMic
  $('record').disabled = $('pick').disabled = $('name').disabled = busy
  $('refStart').disabled = $('refLength').disabled = busy || !!metadataTimer || materialSeconds > maxRecording
  $('fullRange').disabled = $('refStart').disabled
  $('fullRange').setAttribute('aria-pressed', !!full)
  $('fullRange').querySelector('i').innerHTML = icon(full ? 'check' : 'layers')
  $('playRange').disabled = !range || !!$('review').error
  $('transcribeAction').disabled = !range || busy
  $('transcript').readOnly = busy || !!transcriptTask || !range
  $('transcript').setAttribute('aria-busy', !!transcriptTask)
  $('commit').disabled = busy || !!transcriptTask || !range
  $('commit').querySelector('span').textContent = saving ? '正在保存…' : '保存并使用'
  const hint = $('rangeHint')
  hint.classList.toggle('problem', !range && !metadataTimer)
  if (metadataTimer) hint.textContent = '正在读取录音时长…'
  else if (materialSeconds > maxRecording) hint.textContent = '录音超过 2 小时，请分段导入。'
  else if (!range) hint.textContent = '起点应在录音结束前，时长应大于 0 且不超过 7200 秒。'
  else {
    const end = (materialSeconds || $('refLength').value) ? formatTime(range.start + range.duration) : '结尾'
    hint.textContent = formatTime(range.start) + ' – ' + end + ' · 保存完整录音、所选范围和原文。' +
      (range.duration > 60 ? '合成时自动从所选范围中挑选清晰且与原文匹配的短样本。' : '')
  }
}
function transcriptState(kind, message, error = '') {
  $('transcribeProgress').dataset.state = kind
  $('transcribeStatus').textContent = message
  $('transcribeTime').textContent = ''
  $('transcribeError').hidden = !error
  $('transcribeError').textContent = error
  const button = $('transcribeAction')
  button.hidden = !['working','error','stopped'].includes(kind)
  button.querySelector('i').innerHTML = icon(kind === 'working' ? 'stop' : 'refresh')
  button.querySelector('span').textContent = kind === 'working' ? '停止转写' : kind === 'error' ? '重试转写' : '开始转写'
  updateReference()
}
function cancelTranscript() {
  if (!transcriptTask) return
  clearTimeout(transcriptTask.delay)
  clearInterval(transcriptTask.timer)
  transcriptTask.controller.abort()
  transcriptTask = null
}
function transcribeRange(delay = 0) {
  cancelTranscript()
  const range = selectedRange()
  $('transcript').value = ''
  if (!range) { transcriptState('idle', ''); return }
  const task = transcriptTask = {controller:new AbortController()}
  transcriptState('working', '正在本机转写')
  task.delay = setTimeout(async () => {
    const started = Date.now()
    task.timer = setInterval(() => {
      $('transcribeTime').textContent = formatTime((Date.now() - started) / 1000)
    }, 1000)
    try {
      const result = await (await api('/v1/voices/transcribe', {
        method:'POST', body:referenceForm(range), signal:task.controller.signal
      })).json()
      if (transcriptTask !== task || !$('addVoice').open) return
      if (!result.text?.trim()) throw new Error(result.error || '没有识别到人声，请调整片段或重新录制。')
      materialSeconds = result.seconds
      setRange(result.start, result.duration)
      $('transcript').value = result.text
      transcriptTask = null
      transcriptState('done', '已自动转写')
    } catch(e) {
      if (transcriptTask !== task || !$('addVoice').open) return
      transcriptTask = null
      transcriptState('error', '转写失败', e.message || '无法转写，请检查本机语音服务。')
    } finally {
      clearInterval(task.timer)
    }
  }, delay)
}
$('transcribeAction').onclick = () => {
  if (!transcriptTask) return transcribeRange()
  cancelTranscript()
  transcriptState('stopped', '已停止转写')
}
$('transcript').oninput = () => {
  if (!transcriptTask && !saving) transcriptState('edited', $('transcript').value.trim() ? '已编辑' : '保存时自动转写')
}
function changeRange(delay) {
  $('review').pause()
  $('review').ontimeupdate = null
  transcribeRange(delay)
}
for (const id of ['refStart', 'refLength']) {
  $(id).oninput = () => changeRange(600)
}
$('fullRange').onclick = () => {
  if ($('fullRange').getAttribute('aria-pressed') === 'true') return
  setRange(0, materialSeconds)
  changeRange(0)
}
function review(blob, label, seconds) {
  cancelTranscript()
  clearTimeout(metadataTimer)
  metadataTimer = null
  materialSeconds = 0
  const player = $('review')
  player.pause()
  player.ontimeupdate = player.onloadedmetadata = player.onerror = null
  player.removeAttribute('src')
  if (reviewUrl) URL.revokeObjectURL(reviewUrl)
  reviewUrl = null
  file = blob
  $('reference').hidden = !blob
  $('pick').querySelector('span').textContent = label || '选择音频文件'
  $('pick').title = label || '支持 WAV、MP3、M4A、WebM 等格式'
  setRange(0, 0)
  $('transcript').value = ''
  if (!file) {
    player.load()
    transcriptState('idle', '')
    return
  }
  const url = reviewUrl = URL.createObjectURL(file)
  function ready(duration) {
    if (reviewUrl !== url || !metadataTimer) return
    clearTimeout(metadataTimer)
    metadataTimer = player.onloadedmetadata = null
    // MediaRecorder 生成的 WebM 可能没有时长。先请求整段，再用转写服务解码出的时长更新范围。
    materialSeconds = Number.isFinite(duration) && duration > 0 ? duration : 0
    setRange(0, materialSeconds)
    transcribeRange()
  }
  metadataTimer = setTimeout(() => ready(0), 1200)
  transcriptState('idle', '')
  player.onloadedmetadata = () => ready(player.duration)
  player.onerror = () => {
    if (reviewUrl !== url) return
    $('playRange').disabled = true
    ready(0)
  }
  player.src = url
  player.load()
  if (Number.isFinite(seconds) && seconds > 0) ready(seconds)
}
function openAdd(isMic) {
  pause()
  $('name').value = '我的录音'
  $('file').value = ''
  $('timer').textContent = '00:00'
  $('record').querySelector('span').textContent = '开始录音'
  $('addTitle').textContent = isMic ? '录制声音' : '导入音频'
  $('recordTips').textContent = isMic ? '自然说话即可。录音结束后，工作室会在本机自动转写。' :
    '选择清晰的单人录音，工作室会自动转写整段，也可以指定范围。'
  $('recRow').hidden = !isMic
  $('pick').hidden = isMic
  review(null)
  $('addVoice').showModal()
}
$('playRange').onclick = () => {
  const range = selectedRange()
  if (!range) return
  const player = $('review')
  const end = range.start + range.duration
  player.ontimeupdate = () => {
    if (player.currentTime >= end) {
      player.ontimeupdate = null
      player.pause()
    }
  }
  player.currentTime = range.start
  player.play().catch(fail)
}
function stopMic() {
  clearInterval(recTimer)
  cancelAnimationFrame(volumeFrame)
  if (recording?.state === 'recording') recording.stop()
  recording = null
  stream?.getTracks().forEach(t => t.stop())
  stream = null
  $('record').querySelector('span').textContent = '开始录音'
  $('record').querySelector('i').innerHTML = icon('mic')
  $('meter').value = 0
}
$('recordOpen').onclick = () => openAdd(true)
$('importOpen').onclick = () => openAdd(false)
$('pick').onclick = () => $('file').click()
$('file').onchange = () => {
  const choice = $('file').files[0]
  $('file').value = ''
  if (!choice) return
  if (choice.size > maxFileSize) { notify('请选择 1 GiB 以内的录音。'); return }
  review(choice, choice.name)
}
$('record').onclick = async () => {
  if (recording?.state === 'recording') { stopMic(); return }
  const session = ++takeVersion
  openingMic = true
  updateReference()
  try {
    const ctx = collectContext()
    await ctx.resume()
    const input = await navigator.mediaDevices.getUserMedia({audio:{channelCount:1,echoCancellation:true,noiseSuppression:true}})
    if (session !== takeVersion) { input.getTracks().forEach(t => t.stop()); return }
    stream = input
    const meter = ctx.createAnalyser()
    meter.fftSize = 1024
    const source = ctx.createMediaStreamSource(input)
    source.connect(meter)
    const levels = new Float32Array(1024)
    const frames = []
    const rec = new MediaRecorder(input, {audioBitsPerSecond:128000})
    recording = rec
    rec.ondataavailable = e => { if (e.data.size) frames.push(e.data) }
    rec.onstop = () => {
      source.disconnect()
      if (session === takeVersion) {
        if (stream) stopMic()
        if (frames.length) {
          review(new Blob(frames,{type:rec.mimeType}))
          $('record').querySelector('span').textContent = '重新录制'
        } else notify('录音中没有收到声音，请检查输入设备。')
      }
      frames.length = 0
    }
    rec.onerror = () => {
      if (session !== takeVersion) return
      takeVersion++
      stopMic()
      notify('未能录制声音，请检查输入设备。')
    }
    review(null)
    rec.start(1000)
    const start = performance.now()
    $('timer').textContent = '00:00'
    $('record').querySelector('span').textContent = '结束录音'
    $('record').querySelector('i').innerHTML = icon('stop')
    recTimer = setInterval(() => {
      const seconds = (performance.now()-start)/1000
      $('timer').textContent = formatTime(seconds)
      if (seconds >= maxRecording - 1) {
        stopMic()
        notify('录音已达到 2 小时，已自动停止。')
      }
    }, 100)
    function level() {
      meter.getFloatTimeDomainData(levels)
      let sum = 0
      for (const x of levels) sum += x*x
      $('meter').value = Math.min(1, Math.sqrt(sum/levels.length)*5)
      volumeFrame = requestAnimationFrame(level)
    }
    level()
  } catch(e) {
    if (session !== takeVersion) return
    stopMic()
    notify(e.name === 'NotAllowedError' ? '请在 Windows 和应用中允许麦克风访问，或改用导入音频。' : '无法打开麦克风，请检查设备或导入音频。')
  } finally {
    if (session === takeVersion) {
      openingMic = false
      updateReference()
    }
  }
}
$('addVoice').addEventListener('close', () => {
  takeVersion++
  openingMic = false
  saving?.abort()
  saving = null
  stopMic()
  review(null)
})
$('commit').onclick = async () => {
  const range = selectedRange()
  if (saving || transcriptTask || !range) return
  if (!$('name').value.trim()) { $('name').focus(); notify('请填写音色名称。'); return }
  const form = referenceForm(range)
  form.set('name', $('name').value.trim())
  form.set('text', $('transcript').value.trim())
  const task = saving = new AbortController()
  updateReference()
  try {
    const info = await (await api('/v1/voices',{method:'POST',body:form,signal:task.signal})).json()
    if (task !== saving || !$('addVoice').open) return
    if (info.error) throw new Error(info.error)
    saving = null
    $('addVoice').close()
    if (!$('video').hidden) mode(false)
    if (!$('voiceFilter').hidden) toggleVoiceSearch(false)
    state.catalog = await (await api('/v1/models')).json()
    if (!model()?.cloning) {
      state.model = state.catalog.models.find(m => m.cloning)?.id
      $('layer').checked = false
      $('layerPanel').hidden = true
    }
    choose(info.id)
    $('voiceList').scrollTop = 0
    notify('已保存，当前将使用这个音色朗读。')
  } catch(e) { if (!task.signal.aborted) fail(e) }
  finally {
    if (task === saving) {
      saving = null
      updateReference()
    }
  }
}
function report(data) {
  state.status = data
  $('status').className = 'status ' + (data.busy ? 'loading' : 'up')
  $('status').querySelector('span').textContent = data.busy ? (data.waiting ? '排队中 '+data.waiting : phases[data.phase] || '正在合成') :
    data.device ? data.device+' 就绪' : '本机服务在线'
  $('engineState').textContent = data.loaded ?
    (state.catalog?.models.find(m => m.id === data.loaded)?.name || data.loaded)+' · '+data.device+(data.busy?' · 工作中':' · 已加载') :
    data.busy ? phases[data.phase] || '正在加载模型' : '按需加载，当前未占用模型资源'
  $('warm').disabled = data.busy || !state.model || state.busy
  $('unload').disabled = data.busy || !data.loaded || state.busy
}
let checkingStatus = false
async function refreshStatus() {
  if (!state.token || !state.catalog || checkingStatus) return
  checkingStatus = true
  try { report(await (await api('/v1/status', {signal:AbortSignal.timeout(3000)})).json()) }
  catch {
    $('status').className = 'status'
    $('status').querySelector('span').textContent = '本机服务已断开'
  }
  finally { checkingStatus = false }
}
$('prefsOpen').onclick = () => { refreshStatus(); $('prefs').showModal() }
$('autoplay').checked = localStorage.getItem('auto') !== 'off'
$('autoplay').onchange = () => localStorage.setItem('auto',$('autoplay').checked?'on':'off')
$('device').onchange = () => { state.device = $('device').value; store().catch(fail) }
$('warm').onclick = async () => {
  $('warm').disabled = true
  $('warm').querySelector('span').textContent = '预热中…'
  try {
    report(await (await post('/v1/warmup',{model:state.model, voice:state.voice})).json())
    notify('模型已预热')
  } catch(e) { fail(e) }
  finally { $('warm').querySelector('span').textContent = '预热模型'; refreshStatus() }
}
$('unload').onclick = async () => {
  try { report(await (await post('/v1/release',{})).json()); notify('已释放模型') } catch(e) { fail(e) }
}
async function copyText(content, msg = '已复制') {
  try { await navigator.clipboard.writeText(content); notify(msg) } catch { notify('复制失败，请检查剪贴板权限。') }
}
function apiExample(mode) {
  const url = location.origin
  $('address').textContent = url
  document.querySelectorAll('.apiTab').forEach(el => el.classList.toggle('active',el.dataset.mode === mode))
  const auth = 'const key = "替换为本机密钥";\n'
  const config = settingsForSpeech()
  if (mode === 'ws') {
    const begin = JSON.stringify({type:'start', model:config.model, voice:config.voice})
    $('request').textContent = auth+'const ws = new WebSocket("'+url.replace('http:', 'ws:')+'/v1/audio/stream",\n  ["sj-v1", "bearer." + key]);\nws.binaryType = "arraybuffer";\nws.onopen = () => {\n  ws.send(JSON.stringify('+begin+'));\n  ws.send(JSON.stringify({ type:"text", text:"你好。" }));\n  ws.send(JSON.stringify({ type:"end" }));\n};\nws.onmessage = e => console.log(e.data);'
    $('apiHint').textContent = '单音色连续朗读。发送 cancel 可打断。'
  } else {
    const json = JSON.stringify({...config,input:'你好，欢迎来到青野语音工作室。',response_format:mode}, null, 2).replaceAll('\n','\n  ')
    $('request').textContent = auth+'const res = await fetch("'+url+'/v1/audio/speech", {\n  method: "POST",\n  headers: { "Authorization": "Bearer " + key,\n    "Content-Type": "application/json" },\n  body: JSON.stringify('+json+')\n});\nif (!res.ok) throw Error(await res.text());\n'+
      (mode === 'mp4' ? 'const file = await res.blob();' : 'for await (const pcm of res.body) console.log(pcm);')
    $('apiHint').textContent = mode === 'mp4' ? '返回 AAC 音频，封装为 MP4。' : '24 kHz · 单声道 · 16 位小端 PCM'
  }
}
$('apiOpen').onclick = () => { apiExample('mp4'); $('api').showModal() }
document.querySelectorAll('.apiTab').forEach(el => { el.onclick = () => apiExample(el.dataset.mode) })
$('copyKey').onclick = async () => {
  try { await copyText((await (await api('/ui/key')).json()).key,'密钥已复制，请勿分享') } catch(e) { fail(e) }
}
$('copyRequest').onclick = () => copyText($('request').textContent)
document.querySelectorAll('.close').forEach(btn => { btn.onclick = () => btn.closest('dialog').close() })
document.querySelectorAll('dialog').forEach(d => d.addEventListener('close', () => {
  if (d.contains($('toast'))) $('toast').hidden = true
}))
async function start() {
  try {
    await sync()
    sessionStorage.setItem('session',state.token)
    if ($('login').open) $('login').close()
    if (!state.model) showModels()
  } catch(e) { fail(e) }
}
$('login').oncancel = e => e.preventDefault()
$('auth').onsubmit = e => {
  e.preventDefault()
  state.token = $('token').value.trim()
  $('token').value = ''
  start()
}
document.addEventListener('DOMContentLoaded', () => {
  updateActions()
  if (state.token) start()
  else $('login').showModal()
})
setInterval(refreshStatus,3500)
