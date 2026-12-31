import { readFile } from 'node:fs/promises'
import { join } from 'node:path'

export async function openStudio({
  port = 17864,
  key = process.env.QINGYE_VOICE_KEY,
  directory = process.env.QINGYE_VOICE_HOME || join(process.env.LOCALAPPDATA, 'GXboard', 'voice')
} = {}) {
  key ||= (await readFile(join(directory, 'api.key'), 'utf8')).trim()
  const url = 'http://127.0.0.1:' + Number(port)
  const headers = { Authorization: 'Bearer ' + key, 'Content-Type': 'application/json' }

  async function request(path, data, signal) {
    const options = { headers, signal }
    if (data) Object.assign(options, { method: 'POST', body: JSON.stringify(data) })
    const response = await fetch(url + path, options)
    if (!response.ok) {
      const error = await response.json().catch(() => ({}))
      throw new Error(error.error || 'HTTP ' + response.status)
    }
    return response
  }

  async function file(input, options = {}, signal) {
    const format = options.response_format || 'mp4'
    if (!['mp4','wav'].includes(format)) throw new TypeError('文件格式应为 mp4 或 wav')
    const res = await request('/v1/audio/speech', { ...options, input, response_format: format, stream:false }, signal)
    return Buffer.from(await res.arrayBuffer())
  }

  // Reframe the transport bytes into 20 ms PCM blocks. The last block can be shorter.
  async function* pcm(input, options = {}, signal) {
    const res = await request('/v1/audio/speech', { ...options, input, response_format:'pcm', stream:true }, signal)
    let tail = Buffer.alloc(0)
    for await (const data of res.body) {
      const chunk = Buffer.concat([tail,data])
      let index = 0
      while (index + 960 <= chunk.length) {
        yield chunk.subarray(index, index + 960)
        index += 960
      }
      tail = chunk.subarray(index)
    }
    if (tail.length % 2) throw new Error('PCM 样本不完整')
    if (tail.length) yield tail
  }

  async function connect(onPcm, onEvent = () => {}) {
    const ws = new WebSocket(url.replace('http:', 'ws:') + '/v1/audio/stream', ['sj-v1','bearer.' + key])
    ws.binaryType = 'arraybuffer'
    let discard = false
    ws.onmessage = e => {
      if (typeof e.data === 'string') {
        const event = JSON.parse(e.data)
        if (event.type === 'ready') discard = false
        onEvent(event)
      } else if (!discard) onPcm(Buffer.from(e.data))
    }
    await new Promise((resolve, reject) => {
      ws.onopen = resolve
      ws.onerror = () => reject(new Error('无法连接本机 WebSocket，请检查端口和密钥。'))
    })
    ws.onerror = () => onEvent({type:'error',message:'WebSocket 连接异常。'})
    ws.onclose = e => onEvent({type:'closed',code:e.code})
    const send = message => ws.send(JSON.stringify(message))
    return {
      start: ({model, voice} = {}) => send({type:'start', model, voice}),
      text: text => send({type:'text', text}),
      flush: () => send({type:'flush'}),
      end: (text = '') => send({type:'end', text}),
      cancel() { discard = true; send({type:'cancel'}) },
      close: () => ws.close()
    }
  }
  return {
    file, pcm, connect,
    catalog: async () => (await request('/v1/models')).json(),
    status: async () => (await request('/v1/status')).json(),
    warmup: async (options = {}) => (await request('/v1/warmup',options)).json(),
    release: async () => (await request('/v1/release',{})).json()
  }
}
