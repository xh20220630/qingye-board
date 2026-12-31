'use strict'

const video = {
  clip:null, choices:[], selected:null, blob:null, url:null, task:null, name:'', reading:false
}
for (let i = 1; i <= 20; i++) $('people').add(new Option(i + ' 人', i))

function mode(isVideo) {
  pause()
  $('trackAudio').pause()
  $('speech').hidden = isVideo
  $('video').hidden = !isVideo
  for (const [id, active] of [['speechTab', !isVideo], ['videoTab', isVideo]]) {
    $(id).classList.toggle('active', active)
    $(id).setAttribute('aria-pressed', active)
  }
  $('privacy').textContent = isVideo ? '仅处理有权使用的素材，分轨在本机完成' : '录音与合成在本机完成'
  $('meta').textContent = !isVideo && state.result?.latency
    ? '首段 ' + state.result.latency.toFixed(2) + ' 秒 · 24 kHz · 单声道' : '24 kHz · 单声道'
  if (isVideo && !video.clip) $('addressInput').focus()
  else draw()
}
$('speechTab').onclick = () => mode(false)
$('videoTab').onclick = () => mode(true)

function releasePreview() {
  cancelAnimationFrame(playheadFrame)
  playhead = null
  const player = $('trackAudio')
  player.pause()
  player.removeAttribute('src')
  player.load()
  if (video.url) URL.revokeObjectURL(video.url)
  video.url = video.selected = video.blob = null
  $('trackPlayer').hidden = true
}

function reportMedia(message, error = false) {
  $('mediaMessage').textContent = message
  $('mediaProgress').classList.toggle('problem', error)
  $('mediaProgress').hidden = !message
  $('cancelMedia').hidden = !video.task
}

function updateMedia() {
  const busy = Boolean(video.task)
  const clip = video.clip
  $('addressInput').readOnly = busy
  $('pickMedia').disabled = busy
  const address = $('addressInput').value.trim()
  const next = clip && !video.choices.length && address === clip.address ? 'separate' : 'extract'
  for (const id of ['extract','separate']) {
    const primary = id === next && (id !== 'extract' || !!address)
    $(id).classList.toggle('primary', primary)
    $(id).classList.toggle('outline', !primary)
  }
  $('extract').disabled = busy || !address
  $('localOpen').disabled = $('people').disabled = $('skipOverlap').disabled = busy
  $('separate').disabled = busy || !clip || video.choices.length > 0
  $('separate').querySelector('span').textContent = clip?.speakers.length ? '重新分轨' : '按说话人分轨'
  $('resetMedia').disabled = busy || !(clip || video.choices.length || $('addressInput').value)
  $('toVoice').disabled = busy || !video.blob || state.busy
  $('saveTrack').disabled = busy || !video.blob
  $('trackList').inert = busy && !video.reading
  $('trackList').setAttribute('aria-busy', busy)
}

async function mediaTask(label, work, reading = false) {
  if (video.task) return
  const task = new AbortController()
  video.task = task
  video.reading = reading
  updateMedia()
  const started = Date.now()
  const progress = () => reportMedia(label + ' · ' + formatTime((Date.now() - started) / 1000))
  if (!reading) progress()
  const timer = setInterval(progress, 1000)
  let message = '', error = false
  try {
    message = await work(task.signal, text => { label = text }) || ''
  } catch (e) {
    error = e.name !== 'AbortError'
    message = error ? (e.message || '处理失败，请重试。') : '操作已取消'
  } finally {
    clearInterval(timer)
    video.task = null
    if (!reading || message || !$('cancelMedia').hidden) reportMedia(message, error)
    video.reading = false
    updateMedia()
  }
}

function trackRow(title, summary, symbol, click) {
  const row = element('button', 'track choiceRow')
  const badge = element('i', 'trackIcon')
  badge.innerHTML = icon(symbol)
  const info = element('span', 'stack')
  info.append(element('strong','',title), element('small','',summary))
  const arrow = element('i','')
  arrow.innerHTML = icon('next')
  row.append(badge, info, arrow)
  row.onclick = click
  return row
}

const trackAudio = $('trackAudio')
let playhead, playheadFrame

// 播放文件已去除其他人的发言和空隙，将它的播放位置映射回原视频。
function markTime() {
  cancelAnimationFrame(playheadFrame)
  if (!playhead) return
  const {segments, needle} = playhead
  const time = trackAudio.currentTime
  let lo = 0, hi = segments.length
  while (lo + 1 < hi) {
    const mid = (lo + hi) >> 1
    if (segments[mid].offset <= time) lo = mid
    else hi = mid
  }
  const {start, end, offset} = segments[lo]
  const position = Math.min(end, start + time - offset)
  needle.style.transform = 'translateX(' + 100 * position / video.clip.seconds + '%)'
  if (!trackAudio.paused && !document.hidden) playheadFrame = requestAnimationFrame(markTime)
}
document.addEventListener('visibilitychange', markTime)
trackAudio.onseeked = markTime

function reflectPlayback() {
  const playing = !trackAudio.paused
  setIcon($('trackPlay'), playing ? 'pause' : 'play', playing ? '暂停' : '播放')
  for (const row of $('trackList').querySelectorAll('[data-track]')) {
    const current = row.dataset.track === video.selected
    const live = current && playing
    row.classList.toggle('selected', current)
    row.querySelector('.trackInfo').setAttribute('aria-pressed', current)
    setIcon(row.querySelector('.trackIcon'), live ? 'pause' : 'play',
      (live ? '暂停' : '试听') + row.querySelector('strong').textContent)
  }
  trackProgress()
  markTime()
}

function trackProgress() {
  if (!video.selected || !Number.isFinite(trackAudio.duration)) return
  $('trackSeek').max = trackAudio.duration
  $('trackSeek').value = trackAudio.currentTime
  $('trackTime').textContent = formatTime(trackAudio.currentTime) + ' / ' + formatTime(trackAudio.duration)
}

function toggleTrack() {
  if (trackAudio.paused) trackAudio.play().catch(fail)
  else trackAudio.pause()
}
trackAudio.onplay = trackAudio.onpause = reflectPlayback
trackAudio.ontimeupdate = trackAudio.onloadedmetadata = trackProgress
$('trackPlay').onclick = toggleTrack
$('trackSeek').oninput = () => { trackAudio.currentTime = +$('trackSeek').value }

function timestamp(seconds) {
  const tenths = Math.round(seconds * 10)
  return formatTime(tenths / 10) + '.' + tenths % 10
}

function renderTracks() {
  const { clip, choices } = video
  const list = $('trackList')
  list.replaceChildren()
  list.scrollTop = 0
  list.classList.toggle('long', Math.round(clip?.seconds ?? 0) >= 3600)
  $('trackTitle').textContent = clip ? '音频轨道' : '视频来源'
  const empty = !clip && !choices.length
  $('dropArea').hidden = !empty
  $('localOpen').hidden = empty
  $('splitOptions').hidden = !clip || !!choices.length
  list.hidden = empty
  if (empty) return
  if (choices.length) {
    $('trackTitle').textContent = '选择视频 · ' + choices.length
    for (const [i, item] of choices.entries()) {
      const note = [item.host, item.type].filter(Boolean).join(' · ')
      list.append(trackRow((i+1) + '. ' + item.name, note, 'video', () => extract(item.url, item.name)))
    }
    if (clip) list.append(trackRow('返回上次提取结果', video.name, 'sound', () => {
      video.choices = []
      renderTracks()
      reportMedia('')
      updateMedia()
    }))
    return
  }
  const axis = element('div', 'axis')
  axis.setAttribute('aria-hidden','true')
  for (let i = 0; i <= 4; i++) axis.append(element('span','',timestamp(clip.seconds*i/4)))
  list.append(axis)
  const tracks = [{track:'original', seconds:clip.seconds}, ...clip.speakers]
  const colors = ['blue','green','coral','gold','cyan','pink']
  for (const item of tracks) {
    const name = item.number ? '说话人 ' + item.number : '完整音轨'
    const note = item.number ? item.segments.length + ' 段发言' : video.name
    const row = element('div', 'track')
    row.dataset.track = item.track
    row.style.setProperty('--tint', 'var(--' + colors[(item.number || 0) % colors.length] + ')')
    const play = element('button','trackIcon')
    play.onclick = () => listen(item.track, name, true, mapping)
    const select = element('button','trackInfo')
    select.title = (item.number ? name : note) + ' · 可试听、导出或存为音色'
    select.onclick = () => listen(item.track, name, false, mapping)
    const label = element('span','stack')
    label.append(element('strong','',name), element('small','',note))
    const timeline = element('span', 'timeline')
    timeline.setAttribute('aria-hidden','true')
    const mapping = {needle:element('span','needle'), segments:[]}
    let offset = 0
    // 每一行共享原视频的时间标尺，试听和导出的文件则按发言次序拼接。
    for (const [start, end] of item.segments || [[0,clip.seconds]]) {
      const bar = element('span','')
      bar.style.left = 100 * start / clip.seconds + '%'
      bar.style.width = 100 * (end - start) / clip.seconds + '%'
      bar.title = timestamp(start) + ' – ' + timestamp(end)
      timeline.append(bar)
      mapping.segments.push({start, end, offset})
      offset += end - start
    }
    timeline.append(mapping.needle)
    select.append(label, timeline, element('span', 'duration', timestamp(item.seconds)))
    const save = element('button','icon')
    setIcon(save,'download','导出' + name + ' WAV')
    save.onclick = () => {
      if (video.selected === item.track) return $('saveTrack').click()
      mediaTask('正在准备导出', async signal => {
        const blob = await trackBlob(item.track, signal)
        downloadBlob(blob, '青野-' + name + '.wav')
      }, true)
    }
    row.append(play, select, save)
    list.append(row)
    if (item.segments) {
      const info = element('details', 'times')
      info.append(element('summary','','查看原始时间段'),
        element('small','',item.segments.map(([start,end]) =>
          timestamp(start) + ' – ' + timestamp(end)).join('　')))
      list.append(info)
    }
  }
  reflectPlayback()
}

async function discard(clip) {
  if (clip) await api('/v1/media/' + clip.id, {method:'DELETE'}).catch(() => {})
}

function extractionLabel(input) {
  if (typeof input !== 'string') return '正在提取本地音频'
  const address = input.replaceAll('\\', '')
  if (/https?:\/\/(?:[\w-]+\.)*(?:ies)?douyin\.com\//i.test(address)) return '正在读取抖音视频并提取原声'
  if (/https?:\/\/(?:[\w-]+\.)*(?:bilibili\.com|b23\.tv|bili2233\.cn)\//i.test(address)) return '正在读取 B 站音轨'
  return '正在读取网页或视频并提取音频'
}

async function requestMedia(url, signal, setLabel) {
  const progressId = crypto.randomUUID().replaceAll('-', '')
  let checking = false
  const timer = setInterval(async () => {
    if (checking || signal.aborted) return
    checking = true
    try {
      const response = await api('/ui/media-progress/' + progressId, {signal})
      const {stage, received, total} = await response.json()
      if (stage === 'convert') setLabel('正在提取音频')
      if (stage === 'download') {
        const mb = bytes => (bytes / 1048576).toFixed(1) + ' MiB'
        setLabel('正在下载 · ' + (total ? Math.floor(received * 100 / total) + '% · ' + mb(received) + ' / ' + mb(total) : mb(received)))
      }
    } catch {
      // 进度查询失败时，仍由提取请求返回最终结果。
    } finally { checking = false }
  }, 1000)
  try {
    return await post('/v1/media', {url, progress_id:progressId}, {signal})
  } finally { clearInterval(timer) }
}

function extract(input, name) {
  mediaTask(extractionLabel(input), async (signal, setLabel) => {
    let response
    if (typeof input === 'string') {
      response = await requestMedia(input, signal, setLabel)
    } else {
      if (input.size > maxFileSize) throw Error('文件超过 1 GiB，请分段导入。')
      const form = new FormData()
      form.set('file', input)
      response = await api('/v1/media', {method:'POST', body:form, signal})
    }
    const result = await response.json()
    signal.throwIfAborted()
    releasePreview()
    video.choices = result.choices || []
    if (!video.choices.length) {
      const old = video.clip
      video.clip = {...result, speakers:[], address:typeof input === 'string' ? $('addressInput').value.trim() : ''}
      if (typeof input !== 'string') $('addressInput').value = ''
      video.name = result.name || name || '视频直链'
      discard(old)
    }
    renderTracks()
    if (video.choices.length) return '选择要提取音频的视频。'
    const source = result.platform ? result.platform + ' · ' : ''
    return source + '已提取完整音轨。可直接导出，或按说话人分轨。'
  })
}

async function trackBlob(track, signal) {
  const res = await api('/v1/media/' + video.clip.id + '/' + track, {signal})
  const blob = await res.blob()
  signal.throwIfAborted()
  return blob
}

function listen(track, name, autoplay, mapping) {
  if (video.task) return
  if (video.selected === track) {
    if (autoplay) toggleTrack()
    return
  }
  trackAudio.pause()
  mediaTask('正在读取音轨', async signal => {
    const blob = await trackBlob(track, signal)
    releasePreview()
    video.selected = track
    playhead = mapping
    video.blob = blob
    video.url = URL.createObjectURL(blob)
    $('trackName').textContent = name
    $('trackPlayer').hidden = false
    trackAudio.src = video.url
    if (autoplay && !$('video').hidden && !document.querySelector('dialog[open]')) toggleTrack()
    reflectPlayback()
    $('trackList').querySelector('.selected')?.scrollIntoView({block:'nearest'})
  }, true)
}

function acceptsDrop(event) {
  return !$('video').hidden && !video.task && !document.querySelector('dialog[open]') &&
    event.dataTransfer.types.includes('Files')
}
document.addEventListener('dragover', event => {
  if (!event.dataTransfer.types.includes('Files')) return
  event.preventDefault()
  const accepts = acceptsDrop(event)
  event.dataTransfer.dropEffect = accepts ? 'copy' : 'none'
  $('dragHint').hidden = !accepts
})
document.addEventListener('dragleave', event => {
  if (!event.relatedTarget) $('dragHint').hidden = true
})
document.addEventListener('drop', event => {
  $('dragHint').hidden = true
  if (!event.dataTransfer.types.includes('Files')) return
  event.preventDefault()
  if (!acceptsDrop(event)) return
  const files = event.dataTransfer.files
  if (files.length !== 1) return reportMedia('一次只能导入一个文件，请重新选择。', true)
  extract(files[0], files[0].name)
})

$('addressInput').oninput = updateMedia
$('extract').onclick = () => extract($('addressInput').value.trim())
$('pickMedia').onclick = $('localOpen').onclick = () => $('mediaFile').click()
$('mediaFile').onchange = () => {
  const file = $('mediaFile').files[0]
  $('mediaFile').value = ''
  if (file) extract(file, file.name)
}
$('separate').onclick = () => mediaTask('正在本机识别说话人', async signal => {
  trackAudio.pause()
  const count = +$('people').value
  const res = await post('/v1/media/' + video.clip.id + '/speakers',
    {count, skip_overlap:$('skipOverlap').checked}, {signal})
  const {speakers} = await res.json()
  signal.throwIfAborted()
  releasePreview()
  video.clip.speakers = speakers
  renderTracks()
  return '已分出 ' + speakers.length + ' 个说话人。' +
    (count && count !== speakers.length ? '部分声音未能单独识别。' : '色条表示原片中的发言时段，试听时会按顺序拼接。背景声和重叠人声可能保留。')
})
$('cancelMedia').onclick = () => video.task?.abort()
$('resetMedia').onclick = () => {
  discard(video.clip)
  releasePreview()
  video.clip = null
  video.choices = []
  video.name = $('addressInput').value = ''
  reportMedia('')
  renderTracks()
  updateMedia()
}
$('saveTrack').onclick = () => downloadBlob(video.blob, '青野-' + $('trackName').textContent + '.wav')
$('toVoice').onclick = () => {
  if (!state.catalog?.models.some(m => m.cloning)) {
    notify('保存音色需要本机 Breeze 模型，请先在语音合成中选择模型。')
    return
  }
  $('trackAudio').pause()
  openAdd(false)
  const name = $('trackName').textContent
  $('addTitle').textContent = '存为音色'
  $('recordTips').textContent = '已选中这条音轨，默认转写整段。调整起点或时长后会自动重新转写。'
  $('name').value = name
  review(video.blob, name + '.wav', trackAudio.duration)
}
document.addEventListener('keydown', e => {
  if ($('video').hidden || document.querySelector('dialog[open]') || e.isComposing) return
  if (e.key === 'Escape') video.task?.abort()
  if (e.code === 'Space' && video.selected && !e.target.closest('button, input, select, summary')) {
    e.preventDefault()
    toggleTrack()
  }
  if (e.key === 'Enter' && e.target === $('addressInput') && !e.shiftKey) {
    e.preventDefault()
    $('extract').click()
  }
})
renderTracks()
updateMedia()
