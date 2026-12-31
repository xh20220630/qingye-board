'use strict'

{
  const dialog = $('sampleEditor'), audio = $('editAudio'), wave = $('trimWave')
  const colors = ['green', 'coral', 'gold', 'cyan', 'pink']
  const clockText = frames => {
    const ms = Math.round(frames / RATE * 1000)
    return formatTime(ms / 1000) + '.' + String(ms % 1000).padStart(3, '0')
  }
  const seconds = frames => Math.round(frames * 1000 / RATE) / 1000
  const millisecond = RATE / 1000
  const clamp = (n, min, max) => Math.max(min, Math.min(max, n))
  const tint = speaker => speaker ? colors[(speaker.number - 1) % colors.length] : 'blue'
  const tasks = {}
  let edit, drag, frame, redraw

  for (let i = 1; i <= 20; i++) $('editCount').add(new Option(i + ' 人', i))
  $('editRef').onclick = () => open(voice(), false)
  $('editVoice').onclick = () => open(voice($('details').dataset.voice), true)

  function stop(name) {
    const job = tasks[name]
    if (!job) return
    delete tasks[name]
    clearTimeout(job.delay)
    clearInterval(job.timer)
    job.controller.abort()
  }

  function job(name, timed) {
    stop(name)
    const task = tasks[name] = {controller:new AbortController()}
    task.signal = task.controller.signal
    if (timed) {
      const start = performance.now()
      const tick = () => timed(formatTime((performance.now() - start) / 1000))
      tick()
      task.timer = setInterval(tick, 1000)
    }
    return task
  }

  function message(id, text = '', problem = false) {
    $(id).textContent = text
    $(id).hidden = !text
    $(id).classList.toggle('problem', problem)
  }

  function open(v, fromDetails) {
    if (state.busy || v?.source !== 'local') return
    pause()
    if (fromDetails) $('details').close()
    edit = {id:v.id, url:'/v1/voices/' + encodeURIComponent(v.id), fromDetails, speakers:[]}
    $('editName').textContent = $('editName').title = v.name
    $('editCount').value = '0'
    $('editSkip').checked = true
    $('editSpeakers').replaceChildren()
    message('editError')
    message('editAnalysis')
    load()
    dialog.showModal()
  }

  async function load() {
    const task = job('load', time => message('editLoadingText', '正在读取原始录音 · ' + time))
    $('editLoading').hidden = false
    $('editContent').hidden = $('editRetry').hidden = true
    $('editReset').hidden = $('editSave').hidden = true
    $('editCancel').querySelector('span').textContent = '取消'
    $('editHint').textContent = ''
    try {
      const saved = await (await api(edit.url + '/edit', {signal:task.signal})).json()
      task.signal.throwIfAborted()
      saved.peak = saved.peaks.reduce((max, n) => Math.max(max, n), 1)
      edit.saved = saved
      $('editLoading').hidden = true
      $('editContent').hidden = $('editReset').hidden = $('editSave').hidden = false
      $('editTotal').textContent = clockText(saved.frames)
      $('editFirst').max = $('editEnd').max = seconds(saved.frames)
      $('editSample').hidden = !saved.sample
      reset()
      $('editContent').scrollTop = 0
      $('trimCanvas').focus({preventScroll:true})
    } catch (e) {
      if (task.signal.aborted) return
      message('editLoadingText', e.message, true)
      $('editRetry').hidden = false
    } finally {
      if (tasks.load === task) stop('load')
    }
  }
  $('editRetry').onclick = load

  function reset() {
    const {first, end, speaker, frames, text} = edit.saved
    Object.assign(edit, {first, end, speaker, left:0, right:frames, confirm:false})
    edit.drafts = new Map()
    edit.drafts.set(key(), text)
    rows()
    rangeChanged()
  }
  $('editReset').onclick = reset
  $('editSample').onclick = () => {
    const {first, end, text} = edit.saved.sample
    Object.assign(edit, {first, end, speaker:edit.saved.speaker})
    if (!edit.drafts.has(key())) edit.drafts.set(key(), text)
    rows()
    rangeChanged()
    $('editZoom').click()
  }

  function dirty() {
    const saved = edit.saved
    return saved && (edit.first !== saved.first || edit.end !== saved.end ||
      edit.speaker !== saved.speaker || $('editText').value !== saved.text)
  }

  function close(saved = false) {
    const {id, fromDetails} = edit
    for (const name of Object.keys(tasks)) stop(name)
    release()
    cancelAnimationFrame(redraw)
    drag = edit = null
    dialog.close()
    if (fromDetails) {
      $('voiceList').querySelector('.voiceName[data-id="' + id + '"]')?.parentElement.querySelector('.icon')?.focus()
      showDetail(voice(id))
    }
    if (saved) notify('样例已更新，下次朗读时生效。')
  }
  function requestClose() {
    if (tasks.save) {
      stop('save')
      message('editError', '已停止保存。')
      update()
    } else if (edit.confirm) {
      edit.confirm = false
      update()
      $('trimCanvas').focus()
    } else if (dirty()) {
      release()
      edit.confirm = true
      update()
      $('editCancel').focus()
    } else close()
  }
  dialog.oncancel = event => { event.preventDefault(); requestClose() }
  $('editClose').onclick = $('editCancel').onclick = requestClose

  function payload() {
    const {first, end, speaker, saved} = edit
    return {revision:saved.revision, first, end, speaker:speaker && {number:speaker.number, spans:speaker.spans}}
  }
  function key() {
    return [edit.first, edit.end, edit.speaker ? edit.speaker.number : 0,
      edit.speaker?.batch || 0].join('/')
  }
  function update() {
    const busy = !!tasks.save, confirm = edit.confirm
    const valid = edit.length > 0
    $('editContent').inert = busy || confirm
    $('editReset').disabled = busy || confirm || !dirty()
    $('editFull').disabled = edit.first === 0 && edit.end === edit.saved.frames
    $('editZoom').disabled = !valid || $('editFull').disabled
    $('editFit').disabled = edit.left === 0 && edit.right === edit.saved.frames
    $('editCount').disabled = $('editSkip').disabled = !!tasks.detect
    $('editAnalysis').setAttribute('aria-busy', !!tasks.detect)
    $('editDetect').querySelector('span').textContent = tasks.detect ? '取消识别' : edit.speakers.length ? '重新识别' : '识别说话人'
    $('editDetect').querySelector('i').innerHTML = icon(tasks.detect ? 'stop' : 'people')
    $('editDownload').disabled = !valid || !!tasks.preview
    $('editPlay').disabled = !valid
    $('editTranscribe').disabled = !valid
    $('editTranscribe').querySelector('i').innerHTML = icon(tasks.text ? 'stop' : 'refresh')
    $('editTranscribe').querySelector('span').textContent = tasks.text ? '停止转写' : '重新转写'
    $('editText').readOnly = !!tasks.text || !valid
    $('editText').setAttribute('aria-busy', !!tasks.text)
    $('editASR').setAttribute('aria-busy', !!tasks.text)
    $('editSave').disabled = !confirm && (!valid || busy || !!tasks.text || !!tasks.detect || !dirty())
    $('editSave').classList.toggle('stop', confirm)
    $('editSave').querySelector('i').innerHTML = icon(confirm ? 'trash' : 'check')
    $('editSave').querySelector('span').textContent = confirm ? '放弃更改' : busy ? '正在保存…' : '保存修改'
    $('editCancel').querySelector('span').textContent = confirm ? '继续编辑' : busy ? '停止保存' : '取消'
    $('editCancel').querySelector('i').innerHTML = icon(confirm ? 'pen' : busy ? 'stop' : 'x')
    if (!busy) $('editHint').textContent = confirm ? '放弃本次修改？' :
      edit.length > 60 * RATE ? '保留原录音，合成时自动选取清晰短样本。' : '保留原录音，下次朗读生效。'
    updateSummary()
    reflectPlay()
  }
  function updateSummary() {
    $('editSummary').textContent = !edit.length ? edit.problem :
      (edit.speaker ? '说话人 ' + edit.speaker.number + ' · ' + edit.parts.length + ' 段 · ' : '') +
      '保留 ' + clockText(edit.length)
    $('editSummary').classList.toggle('problem', !edit.length)
  }

  $('editDetect').onclick = async () => {
    if (tasks.detect) {
      stop('detect')
      message('editAnalysis', '已取消识别，当前选区和音轨已保留。')
      update()
      return
    }
    const task = job('detect', time => message('editAnalysis', '正在本机识别整段录音的说话人 · ' + time))
    update()
    try {
      const args = {revision:edit.saved.revision, count:+$('editCount').value, skip_overlap:$('editSkip').checked}
      const {speakers} = await (await post(edit.url + '/speakers', args, {signal:task.signal})).json()
      task.signal.throwIfAborted()
      // 保留已选轨道，重新识别后的相同编号不一定对应同一个人。
      edit.batch = (edit.batch || 0) + 1
      edit.speakers = speakers.map(item => [edit.saved.speaker, edit.speaker].find(old =>
        old?.number === item.number && JSON.stringify(old.spans) === JSON.stringify(item.spans)) ||
        {...item, batch:edit.batch})
      rows()
      scheduleDraw()
      message('editAnalysis', '识别出 ' + speakers.length + ' 位说话人。点选要保留的声音，试听确认是否有串音。')
    } catch (e) {
      if (!task.signal.aborted) message('editAnalysis', e.message, true)
    } finally {
      if (tasks.detect === task) { stop('detect'); update() }
    }
  }

  function select(speaker) {
    if (edit.speaker === speaker) return
    edit.speaker = speaker
    rangeChanged()
  }
  $('editAll').onclick = () => select(null)
  function rows() {
    const items = edit.speakers.slice()
    if (edit.speaker && !items.includes(edit.speaker)) items.unshift(edit.speaker)
    const list = $('editSpeakers')
    list.replaceChildren()
    edit.rows = items.map(speaker => {
      const row = element('div','editGrid speakerRow')
      row.style.setProperty('--tint', 'var(--' + tint(speaker) + ')')
      const old = edit.speakers.length && !edit.speakers.includes(speaker)
      const title = (old ? '原选择 ' : '说话人 ') + speaker.number
      const listen = element('button','icon')
      setIcon(listen, 'play', '试听' + title)
      listen.onclick = () => { select(speaker); toggle() }
      const button = element('button','selectSpeaker')
      button.title = title + ' · 共 ' + speaker.spans.length + ' 段发言，点击只保留选区内的发言'
      const label = element('span','editLabel')
      const count = element('small','',speaker.spans.length + '段')
      label.append(element('strong','',title), count)
      const check = element('i','')
      check.innerHTML = icon('check')
      const lane = element('canvas','speakerLane')
      lane.setAttribute('aria-hidden', 'true')
      label.append(check)
      button.append(label, lane)
      button.onclick = () => select(speaker)
      row.append(listen, button)
      list.append(row)
      return {speaker, button, lane, listen, title}
    })
  }

  function rangeChanged({input = false, dragging = false} = {}) {
    const {first, end, saved, speaker} = edit
    const valid = Number.isInteger(first) && Number.isInteger(end) && first >= 0 && first < end && end <= saved.frames
    if (!input) {
      $('editFirst').value = seconds(first)
      $('editEnd').value = seconds(end)
    }
    if (valid && (first < edit.left || end > edit.right)) {
      edit.left = 0
      edit.right = saved.frames
    }
    edit.parts = []
    edit.length = 0
    if (valid) {
      for (const [a, b] of speaker?.spans || [[0, saved.frames]]) {
        const from = Math.max(a, first), to = Math.min(b, end)
        if (from >= to) continue
        edit.parts.push({from, to, offset:edit.length})
        edit.length += to - from
      }
    }
    edit.problem = valid ? '选区内没有这位说话人的发言' : '请检查入点、出点和录音时长'
    $('editDuration').textContent = clockText(edit.length)
    position(0)
    scheduleDraw()
    if (dragging && drag.rendered) {
      updateSummary()
      return
    }
    if (dragging) drag.rendered = true
    release()
    stop('text')
    message('editError')
    message('editTextError')
    $('editAll').setAttribute('aria-pressed', !speaker)
    for (const row of edit.rows) row.button.setAttribute('aria-pressed', row.speaker === speaker)
    const text = edit.drafts.get(key())
    $('editText').value = text ?? ''
    message('editASR', text !== undefined ? '已载入' : '')
    if (edit.length && !dragging && text === undefined) transcribe(input ? 600 : 280)
    update()
  }

  function transcribe(delay = 0) {
    const task = job('text', time => message('editASR', '正在转写 · ' + time))
    message('editTextError')
    task.delay = setTimeout(async () => {
      try {
        const result = await (await post(edit.url + '/transcribe', payload(), {signal:task.signal})).json()
        task.signal.throwIfAborted()
        $('editText').value = result.text
        edit.drafts.set(key(), result.text)
        message('editASR', '已自动转写')
      } catch (e) {
        if (task.signal.aborted) return
        message('editASR', '转写失败')
        message('editTextError', e.message, true)
      } finally {
        if (tasks.text === task) { stop('text'); update() }
      }
    }, delay)
  }
  $('editTranscribe').onclick = () => {
    if (tasks.text) {
      stop('text')
      message('editASR', '已停止转写')
    } else transcribe()
    update()
  }
  $('editText').oninput = () => {
    edit.drafts.set(key(), $('editText').value)
    message('editTextError')
    message('editASR', $('editText').value.trim() ? '已编辑' : '保存时自动转写')
    update()
  }
  $('editSave').onclick = async () => {
    if (edit.confirm) return close()
    release()
    const task = job('save', time => { $('editHint').textContent = '正在保存样例 · ' + time })
    message('editError')
    update()
    try {
      const response = await api(edit.url, {method:'PUT', signal:task.signal,
        headers:{'Content-Type':'application/json'}, body:JSON.stringify({...payload(), text:$('editText').value})})
      const result = await response.json()
      task.signal.throwIfAborted()
      const primary = edit.id === state.voice
      if (state.result && (primary || ($('layer').checked && $('voiceB').value === edit.id))) state.result.previous = true
      state.catalog.voices = state.catalog.voices.map(v => v.id === result.id ? result.voice : v)
      renderLibrary()
      close(true)
      if (primary) loadRef().catch(fail)
    } catch (e) {
      if (task.signal.aborted) return
      stop('save')
      message('editError', e.message, true)
      update()
    }
  }

  function release() {
    stop('preview')
    cancelAnimationFrame(frame)
    audio.pause()
    if (edit.blob) {
      URL.revokeObjectURL(audio.src)
      audio.removeAttribute('src')
      audio.load()
      edit.blob = null
    }
  }
  function reflectPlay() {
    if (!edit?.saved) return
    const loading = !!tasks.preview, active = !audio.paused
    const symbol = loading ? 'stop' : active ? 'pause' : 'play'
    setIcon($('editPlay'), symbol, loading ? '取消读取' : active ? '暂停试听' : '试听选区（空格）')
    for (const row of edit.rows) {
      const chosen = row.speaker === edit.speaker
      setIcon(row.listen, chosen ? symbol : 'play', chosen && loading ? '取消读取' :
        (chosen && active ? '暂停' : '试听') + row.title)
      row.listen.disabled = chosen && !edit.length
    }
  }
  async function preview(download) {
    if (!edit.length) return
    if (tasks.preview) {
      stop('preview')
      message('editError')
      update()
      return
    }
    message('editError')
    const task = job('preview')
    update()
    task.delay = setTimeout(() => message('editError', '正在读取选区音频…'), 400)
    try {
      if (!edit.blob) {
        const response = await post(edit.url + '/preview', payload(), {signal:task.signal})
        const blob = await response.blob()
        task.signal.throwIfAborted()
        edit.blob = blob
        audio.src = URL.createObjectURL(blob)
      }
      if (download) downloadBlob(edit.blob, voice(edit.id).name + '-选区.wav')
      else {
        if (edit.position >= edit.length) position(0)
        audio.currentTime = edit.position / RATE
        await audio.play()
      }
      if (!task.signal.aborted) message('editError')
    } catch (e) {
      if (!task.signal.aborted) message('editError', e.message || '无法试听，请重新选择片段。', true)
    } finally {
      if (tasks.preview === task) { stop('preview'); update() }
    }
  }
  function toggle() {
    if (audio.paused || tasks.preview) preview(false)
    else audio.pause()
  }
  $('editPlay').onclick = toggle
  $('editDownload').onclick = () => preview(true)
  function position(offset) {
    edit.position = clamp(offset, 0, edit.length)
    $('editPosition').textContent = clockText(edit.position)
    const part = edit.parts.find(p => p.offset + p.to - p.from > edit.position) || edit.parts.at(-1)
    const head = $('trimCursor')
    head.hidden = !part
    if (!part) return
    const source = part.from + edit.position - part.offset
    head.style.left = fraction(source) * 100 + '%'
    slider($('trimCanvas'), source, edit.first, edit.end)
  }
  function tick() {
    if (!edit || audio.paused) return
    position(Math.round(audio.currentTime * RATE))
    frame = requestAnimationFrame(tick)
  }
  audio.onplay = () => {
    reflectPlay()
    cancelAnimationFrame(frame)
    tick()
  }
  audio.onpause = () => {
    cancelAnimationFrame(frame)
    if (!edit?.blob) return
    position(audio.ended ? 0 : Math.round(audio.currentTime * RATE))
    reflectPlay()
  }
  function seek(source) {
    if (!edit.length) return
    const part = edit.parts.find(p => p.to > source)
    position(part ? part.offset + Math.max(0, source - part.from) : edit.length)
    if (edit.blob) audio.currentTime = edit.position / RATE
  }

  function slider(el, value, min, max) {
    el.setAttribute('aria-valuemin', seconds(min))
    el.setAttribute('aria-valuemax', seconds(max))
    el.setAttribute('aria-valuenow', seconds(value))
    el.setAttribute('aria-valuetext', clockText(value))
  }
  function fraction(n) { return (n - edit.left) / (edit.right - edit.left) }
  function canvasContext(canvas) {
    const scale = window.devicePixelRatio || 1
    const width = canvas.clientWidth, height = canvas.clientHeight
    const ctx = canvas.getContext('2d')
    if (canvas.width !== Math.round(width * scale)) canvas.width = Math.round(width * scale)
    if (canvas.height !== Math.round(height * scale)) canvas.height = Math.round(height * scale)
    ctx.setTransform(scale, 0, 0, scale, 0, 0)
    ctx.clearRect(0, 0, width, height)
    return {ctx, width, height}
  }
  function paint() {
    if (!edit?.saved || !wave.clientWidth) return
    const {saved, first, end, speaker, left, right, parts} = edit
    const {ctx, width, height} = canvasContext($('trimCanvas'))
    const style = getComputedStyle(dialog)
    const color = name => style.getPropertyValue('--' + name).trim()
    const valid = first >= 0 && first < end && end <= saved.frames
    const start = valid ? fraction(first) * 100 : 0, stop = valid ? fraction(end) * 100 : 100
    const shade = color(tint(speaker))
    wave.style.setProperty('--trim', shade)
    $('trimArea').hidden = !valid
    $('trimArea').style.left = start + '%'
    $('trimArea').style.right = (100 - stop) + '%'
    $('trimIn').style.left = start + '%'
    $('trimOut').style.left = stop + '%'
    slider($('trimIn'), valid ? first : 0, 0, valid ? end : saved.frames)
    slider($('trimOut'), valid ? end : saved.frames, valid ? first : 0, saved.frames)
    const ticks = width < 450 || saved.frames > 3600 * RATE ? 2 : 4
    const ruler = $('editRuler')
    ruler.replaceChildren()
    ctx.fillStyle = color('line')
    for (let i = 0; i <= ticks * 10; i++) {
      const ratio = i / (ticks * 10)
      if (i % 10 === 0) {
        const label = element('span', '', clockText(left + (right - left) * ratio))
        label.style.left = ratio * 100 + '%'
        ruler.append(label)
      }
      ctx.fillRect(Math.floor((width - 1) * ratio), 0, 1, i % 10 ? 4 : height)
    }
    const count = Math.max(1, Math.floor(width / 3)), step = (right - left) / count
    const muted = color('muted')
    let segment = 0
    for (let i = 0; i < count; i++) {
      const from = left + i * step, to = from + step
      const last = Math.min(saved.peaks.length, Math.ceil(to / saved.width))
      let peak = 0
      for (let j = Math.floor(from / saved.width); j < last; j++) peak = Math.max(peak, saved.peaks[j])
      const size = Math.max(2, Math.pow(peak / saved.peak, .7) * (height - 18))
      while (segment < parts.length && parts[segment].to <= from) segment++
      const selected = segment < parts.length && parts[segment].from < to
      ctx.fillStyle = selected ? shade : muted
      ctx.globalAlpha = selected ? 1 : .43
      ctx.beginPath()
      ctx.roundRect(i * width / count + .5, (height - size) / 2, 2, size, 1)
      ctx.fill()
    }
    ctx.globalAlpha = 1
    for (const row of edit.rows) {
      const lane = canvasContext(row.lane)
      const brush = lane.ctx
      brush.fillStyle = color(tint(row.speaker))
      for (const [a, b] of row.speaker.spans) {
        if (a >= right || b <= left) continue
        const lo = fraction(Math.max(left, a)) * lane.width, hi = fraction(Math.min(right, b)) * lane.width
        brush.globalAlpha = row.speaker === speaker ? 1 : .65
        brush.beginPath()
        brush.roundRect(lo, 3, Math.max(1, hi - lo), lane.height - 6, 3)
        brush.fill()
      }
      if (valid) {
        brush.fillStyle = color('rail')
        brush.globalAlpha = .65
        brush.fillRect(0, 0, lane.width * start / 100, lane.height)
        brush.fillRect(lane.width * stop / 100, 0, lane.width, lane.height)
      }
    }
    position(edit.position)
  }
  function scheduleDraw() {
    cancelAnimationFrame(redraw)
    if (edit?.saved) redraw = requestAnimationFrame(paint)
  }
  new ResizeObserver(scheduleDraw).observe(wave)
  new MutationObserver(scheduleDraw).observe(document.documentElement, {
    attributes:true, attributeFilter:['data-theme', 'style']
  })
  $('editZoom').onclick = () => {
    const pad = Math.round((edit.end - edit.first) * .1)
    edit.left = Math.max(0, edit.first - pad)
    edit.right = Math.min(edit.saved.frames, edit.end + pad)
    update()
    scheduleDraw()
  }
  $('editFit').onclick = () => {
    edit.left = 0
    edit.right = edit.saved.frames
    update()
    scheduleDraw()
  }
  $('editFull').onclick = () => {
    edit.first = 0
    edit.end = edit.saved.frames
    rangeChanged()
  }
  $('editFirst').oninput = $('editEnd').oninput = event => {
    const n = event.target.valueAsNumber
    if (event.target === $('editFirst')) edit.first = Math.round(n * RATE)
    else edit.end = n === seconds(edit.saved.frames) ? edit.saved.frames : Math.round(n * RATE)
    rangeChanged({input:true})
  }

  function frameAt(event) {
    const rect = wave.getBoundingClientRect()
    const ratio = clamp((event.clientX - rect.left) / rect.width, 0, 1)
    if (ratio === 0 || ratio === 1) return ratio ? edit.right : edit.left
    const n = edit.left + (edit.right - edit.left) * ratio
    return clamp(Math.round(n / millisecond) * millisecond, edit.left, edit.right)
  }
  function moveEdge(edge, n) {
    if (edge === 'first') edit.first = Math.max(edit.left, Math.min(n, edit.end - millisecond))
    else edit.end = Math.min(edit.right, Math.max(n, edit.first + millisecond))
  }
  wave.onpointerdown = event => {
    if (drag || event.button !== 0 || !event.isPrimary) return
    const edge = event.target.dataset.edge
    if (edge && $('trimArea').hidden) return
    drag = {id:event.pointerId, x:event.clientX, at:frameAt(event), edge, first:edit.first, end:edit.end}
    wave.setPointerCapture(event.pointerId)
    audio.pause()
  }
  wave.onpointermove = event => {
    const point = frameAt(event)
    if (drag && event.pointerId !== drag.id) return
    if (drag && (drag.moved || Math.abs(event.clientX - drag.x) > 2)) {
      drag.moved = true
      if (drag.edge) moveEdge(drag.edge, drag[drag.edge] + point - drag.at)
      else {
        edit.first = Math.min(drag.at, point)
        edit.end = Math.max(drag.at, point)
      }
      rangeChanged({dragging:true})
    }
    const tip = $('trimTip'), n = drag?.edge ? edit[drag.edge] : point
    tip.textContent = clockText(n)
    tip.style.left = 'clamp(5ch, ' + fraction(n) * 100 + '%, 100% - 5ch)'
    tip.hidden = false
  }
  wave.onpointerleave = () => { $('trimTip').hidden = true }
  wave.onpointerup = wave.onpointercancel = wave.onlostpointercapture = event => {
    if (!drag || drag.id !== event.pointerId) return
    if (drag.moved) {
      if (event.type !== 'pointerup' || edit.first === edit.end) {
        edit.first = drag.first
        edit.end = drag.end
      }
      rangeChanged()
    } else if (!drag.edge && event.type === 'pointerup') seek(frameAt(event))
    drag = null
    $('trimTip').hidden = true
  }
  dialog.onkeydown = event => {
    if (!edit || event.isComposing) return
    if (event.key === 'Escape') {
      event.preventDefault()
      if (!event.repeat) requestClose()
      return
    }
    if (!edit.saved || edit.confirm || tasks.save) return
    if (event.code === 'Space' && !event.target.closest('button, input, select, textarea')) {
      event.preventDefault()
      if (!event.repeat) toggle()
    }
    if (!wave.contains(event.target) || !['ArrowLeft','ArrowRight','Home','End'].includes(event.key)) return
    event.preventDefault()
    const edge = event.target.dataset.edge
    const step = (event.shiftKey ? .1 : .01) * RATE * (event.key === 'ArrowLeft' ? -1 : 1)
    if (edge) {
      moveEdge(edge, event.key === 'Home' ? edit.left : event.key === 'End' ? edit.right : edit[edge] + step)
      rangeChanged()
    } else {
      position(event.key === 'Home' ? 0 : event.key === 'End' ? edit.length : edit.position + step)
      if (edit.blob) audio.currentTime = edit.position / RATE
    }
  }
}
