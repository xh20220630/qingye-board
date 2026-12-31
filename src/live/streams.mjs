import { randomUUID } from 'node:crypto';
import { open } from 'node:fs/promises';
import { parseEnv } from 'node:util';
import { setTimeout as delay } from 'node:timers/promises';
import { brotliDecompressSync, inflateSync } from 'node:zlib';

const KB = 1024;
const MAX_CONFIG = 64 * KB;
const MAX_FRAME = 2 * 1024 * KB;
const HEARTBEAT = 20_000;
class SourceError extends Error {}
const invalid = () => new SourceError('无法识别 B 站消息，请核对授权会话和长连协议');
const parse = text => JSON.parse(text, (key, value, ctx) =>
  typeof value === 'number' && /^(room_id|roomid|room|msg_id|id)$/.test(key) ? ctx.source : value);
const string = value => typeof value === 'string' ? value.trim().toWellFormed() : '';
const identifier = value => (typeof value === 'number' ? String(value) : string(value)).slice(0, 160).toWellFormed();
const state = (status, room, gaps) => ({ kind: 'state', status, room, gaps });

export function localUrl(input, protocol) {
  const url = URL.parse(input);
  if (!url || url.protocol !== protocol || !['127.0.0.1', '[::1]'].includes(url.hostname)
      || url.username || url.password || url.search || url.hash) {
    throw new SourceError('请使用本机回环地址，不要在地址中填写凭据或查询参数');
  }
  return url.href;
}

function officialUrl(input) {
  const url = typeof input === 'string' && URL.parse(input);
  return url && url.protocol === 'wss:' && !url.username && !url.password && !url.hash &&
    /\.(bilibili\.com|biliapi\.com|bilivideo\.com)$/.test(url.hostname);
}

export function sessionInfo(reply) {
  if (reply?.code != null && reply.code !== 0) {
    const code = Number.isInteger(reply.code) ? reply.code : -1;
    const reason = [4001, 4002].includes(code) ? '请在本机服务检查开发者密钥'
      : [4007, 4008, 4009, 5004, 5011].includes(code) ? '请检查项目权限及授权的主播、IP 范围'
      : [7001, 7002, 7010].includes(code) ? '请先结束重复的项目或稍后重试'
      : '请检查主播身份码、本机服务和项目状态';
    throw new SourceError('B 站项目授权失败（' + code + '），' + reason);
  }
  const data = reply?.data ?? reply;
  const ws = data?.websocket_info ?? data;
  if (!string(ws?.auth_body) || !Array.isArray(ws?.wss_link)) {
    throw new SourceError('缺少 auth_body 或 wss_link，请使用开放平台 /v2/app/start 的成功响应');
  }
  const links = ws.wss_link.filter(officialUrl);
  if (!links.length) throw new SourceError('没有可信的 B 站 WSS 地址，请重新获取授权');
  const id = identifier(data.anchor_info?.room_id ?? data.room_id);
  const title = string(data.anchor_info?.uname).slice(0, 100).toWellFormed();
  return { links, auth: ws.auth_body, room: id ? { id, title } : null };
}

async function readConfig(path) {
  const file = await open(path, 'r').catch(() => null);
  if (!file) throw new SourceError('无法打开 B 站授权文件，请重新选择');
  try {
    const info = await file.stat();
    if (!info.isFile() || info.size > MAX_CONFIG) throw new SourceError('请选择 64 KB 以内的授权文件');
    const bytes = Buffer.alloc(info.size);
    const result = await file.read(bytes);
    return bytes.subarray(0, result.bytesRead).toString('utf8').replace(/^\uFEFF/u, '');
  } finally { await file.close(); }
}

async function readSession(config, signal) {
  let text;
  if (config.session) {
    text = await readConfig(config.session);
  } else {
    const url = localUrl(config.endpoint, 'http:');
    const response = await fetch(url, {
      method: 'GET', redirect: 'error', headers: { 'X-Qingye-Live': '1', accept: 'application/json' },
      signal: AbortSignal.any([signal, AbortSignal.timeout(10_000)]),
    });
    if ([401, 403].includes(response.status)) throw new SourceError('本机授权服务拒绝访问，请检查权限');
    if (!response.ok) throw new SourceError('本机授权服务未就绪，请确认地址和项目状态');
    const chunks = [];
    let size = 0;
    for await (const chunk of response.body) {
      size += chunk.length;
      if (size > MAX_CONFIG) throw new SourceError('本机授权响应超过 64 KB，请检查服务地址');
      chunks.push(chunk);
    }
    text = Buffer.concat(chunks).toString('utf8');
  }
  let reply;
  try { reply = parse(text.replace(/^\uFEFF/u, '')); } catch {
    throw new SourceError('B 站会话应为 JSON，请检查本机服务或重新选择文件');
  }
  return sessionInfo(reply);
}

export function packet(op, body = '') {
  const data = Buffer.from(body);
  const header = Buffer.alloc(16);
  header.writeUInt32BE(16 + data.length, 0);
  header.writeUInt16BE(16, 4);
  header.writeUInt16BE(1, 6);
  header.writeUInt32BE(op, 8);
  header.writeUInt32BE(1, 12);
  return Buffer.concat([header, data]);
}

// 合包可包含多个独立消息。递归解压共用预算，避免多个小包分别膨胀。
export function* packets(bytes, budget = { left: MAX_FRAME }, depth = 0) {
  if (depth > 3 || bytes.length > MAX_FRAME) throw invalid();
  for (let offset = 0; offset < bytes.length;) {
    if (bytes.length - offset < 16) throw invalid();
    const length = bytes.readUInt32BE(offset);
    const header = bytes.readUInt16BE(offset + 4);
    const version = bytes.readUInt16BE(offset + 6);
    const op = bytes.readUInt32BE(offset + 8);
    if (header < 16 || length < header || offset + length > bytes.length) throw invalid();
    const body = bytes.subarray(offset + header, offset + length);
    offset += length;
    if (version === 2 || version === 3) {
      if (budget.left <= 0) throw invalid();
      const expand = version === 2 ? inflateSync : brotliDecompressSync;
      const unpacked = expand(body, { maxOutputLength: budget.left });
      budget.left -= unpacked.length;
      yield* packets(unpacked, budget, depth + 1);
    } else if (version <= 1) {
      yield { op, body };
    } else throw invalid();
  }
}

function message(room, id, category, author, text, flags = {}) {
  const content = string(text);
  if (!content) return null;
  return {
    kind: 'message', room, id: identifier(id) || randomUUID(), category,
    author: string(author).slice(0, 120).toWellFormed() || '匿名观众', text: content.slice(0, 8192).toWellFormed(),
    time: new Date().toISOString(), history: flags.history === true,
    incomplete: flags.incomplete === true || content.length > 8192, synthetic: flags.synthetic === true,
  };
}

export function biliMessage({ cmd, data }, room) {
  if (data?.room_id && identifier(data.room_id) !== room) return null;
  if (cmd === 'LIVE_OPEN_PLATFORM_INTERACTION_END') {
    throw new SourceError('本场 B 站项目已结束，请获取新授权后重新连接');
  }
  if (!data) return null;
  const event = (category, text, flags) => message(room, data.msg_id, category,
    data.uname ?? data.user_info?.uname, text, flags);
  switch (cmd) {
    case 'LIVE_OPEN_PLATFORM_DM':
      return event('chat', data.msg || '图片或表情未能读取', { incomplete: !data.msg });
    case 'LIVE_OPEN_PLATFORM_SUPER_CHAT': return event('chat', data.message);
    case 'LIVE_OPEN_PLATFORM_SEND_GIFT':
      return event('gift', '送出 ' + (string(data.gift_name) || '礼物') + ' × ' + (Number(data.gift_num) || 1));
    case 'LIVE_OPEN_PLATFORM_LIKE': return event('like', '为直播间点赞');
    case 'LIVE_OPEN_PLATFORM_LIVE_ROOM_ENTER': return event('member', '进入了直播间');
    case 'LIVE_OPEN_PLATFORM_GUARD': return event('social', '开通了大航海');
    default: return null;
  }
}

export function localMessage(row, room) {
  const category = row?.category ?? 'chat';
  if (!identifier(row?.id) || !['chat', 'like', 'gift', 'member', 'social'].includes(category)) return null;
  if (row.room && identifier(row.room) !== room) return null;
  return message(room, row.id, category, row.author, row.text, row);
}

function listen(url, auth, feed, send, signal, openSocket) {
  return new Promise((resolve, reject) => {
    const ws = openSocket(url);
    ws.binaryType = 'arraybuffer';
    let active = false, ended = false;
    let lastBeat = Date.now();
    const deadline = setTimeout(() => finish(), 10_000);
    let heartbeat, localExpiry;
    function finish(error) {
      if (ended) return;
      ended = true;
      clearTimeout(deadline);
      clearInterval(heartbeat);
      clearTimeout(localExpiry);
      signal.removeEventListener('abort', cancel);
      try { ws.close(); } catch {}
      if (error) reject(error); else resolve();
    }
    const cancel = () => finish();
    signal.addEventListener('abort', cancel, { once: true });
    const report = () => send(state('subscribed', feed.room, feed.gaps));
    function ready() {
      clearTimeout(deadline);
      active = true;
      feed.connectedAt = Date.now();
      lastBeat = Date.now();
      report();
      if (auth) {
        heartbeat = setInterval(() => {
          if (Date.now() - lastBeat >= 2 * HEARTBEAT) return finish();
          try { ws.send(packet(2)); } catch { finish(); }
        }, HEARTBEAT);
      }
    }
    function deliver(item) {
      if (!item || feed.seen.has(item.id)) return;
      feed.seen.add(item.id);
      if (feed.seen.size > 4096) feed.seen.delete(feed.seen.values().next().value);
      send(item);
    }
    ws.onopen = () => {
      if (ended) return;
      try { if (auth) ws.send(packet(7, auth)); else ready(); } catch { finish(); }
    };
    ws.onerror = ws.onclose = () => finish();
    ws.onmessage = ({ data }) => {
      if (ended) return;
      try {
        const bytes = Buffer.from(data);
        if (!auth) {
          if (!active || bytes.length > 128 * KB) throw new Error();
          const row = parse(bytes.toString('utf8'));
          // 本机源可通过首个心跳启用超时检测。没有心跳约定时，安静的直播间仍保持连接。
          if (localExpiry || row?.kind === 'heartbeat') {
            clearTimeout(localExpiry);
            localExpiry = setTimeout(() => finish(), 60_000);
          }
          if (row?.kind === 'heartbeat') return;
          const id = identifier(row?.room) || feed.room?.id || '本机';
          const item = localMessage(row, id);
          if (!item) throw new Error();
          if (!feed.room) {
            feed.room = { id, title: string(row.title).slice(0, 100).toWellFormed() };
            report();
          }
          if (id === feed.room.id) deliver(item);
          return;
        }
        for (const { op, body } of packets(bytes)) {
          if (op === 8 && !active) {
            const result = parse(body.toString('utf8'));
            if (result.code !== 0) throw new SourceError('B 站长连授权已失效，请更新服务端会话或更换授权文件');
            ready();
          } else if (active && op === 3) {
            lastBeat = Date.now();
            feed.confirmed = true;
          } else if (active && op === 5) {
            const event = parse(body.toString('utf8'));
            const id = feed.room?.id || identifier(event?.data?.room_id);
            const item = biliMessage(event, id);
            if (item && !feed.room && id) {
              feed.room = { id, title: '' };
              report();
            }
            if (id) deliver(item);
          }
        }
      } catch (error) {
        finish(error instanceof SourceError ? error : auth ? invalid() :
          new SourceError('本机消息格式有误，请按示例每帧发送一条带 id 和 text 的 JSON 消息'));
      }
    };
  });
}

export async function subscribe(config, send, signal, openSocket = url => new WebSocket(url)) {
  const local = Boolean(config.socket);
  const session = config.authorized ?? (local ? { links: [localUrl(config.socket, 'ws:')], room: null } :
    await readSession(config, signal).catch(error => {
      if (error instanceof SourceError) throw error;
      throw new SourceError(config.session ? '无法读取会话，请检查文件权限' :
        '无法连接本机授权服务，请先启动服务并核对地址');
    }));
  const feed = { room: session.room, gaps: 0, seen: new Set() };
  let retries = 0, index = 0;
  while (!signal.aborted) {
    const link = session.links[index++ % session.links.length];
    feed.connectedAt = null;
    feed.confirmed = local;
    await listen(link, session.auth, feed, send, signal, openSocket);
    if (signal.aborted) return;
    if (feed.connectedAt != null) {
      if (feed.confirmed && Date.now() - feed.connectedAt >= 15_000) retries = 0;
      feed.gaps++;
    }
    if (++retries > 3) {
      throw new SourceError(local ? '本机消息源连接中断，请检查服务后重试' :
        'B 站长连无响应，请检查网络和项目心跳后重新获取会话');
    }
    send(state('reconnecting', feed.gaps ? feed.room : null, feed.gaps));
    await delay(1000 * 2 ** (retries - 1), undefined, { signal }).catch(() => {});
  }
}

export async function subscribeProject(file, send, signal, createProject, openSocket) {
  const config = await readConfig(file);
  if (signal.aborted) return;
  const expired = new AbortController();
  let api;
  try {
    // 配置仅用作数据，不加载为进程环境，避免其他选项影响读取器。
    const env = parseEnv(config);
    const fields = ['BILI_APP_ID', 'BILI_ACCESS_KEY_ID', 'BILI_ACCESS_KEY_SECRET', 'BILI_CODE'];
    if (!fields.every(k => env[k]?.trim())) throw new Error();
    api = createProject(Object.fromEntries(fields.map(k => [k, env[k].trim()])), fetch, () => expired.abort());
  } catch {
    throw new SourceError('请按模板填写项目 ID、密钥 ID、密钥和主播身份码');
  }
  try {
    const reply = await api.read().catch(error => {
      if (Number.isInteger(error.code)) return { code: error.code };
      throw new SourceError('未能开启 B 站项目，请检查网络、系统时间和项目权限');
    });
    const authorized = sessionInfo(reply);
    await subscribe({ authorized }, send, AbortSignal.any([signal, expired.signal]), openSocket);
    if (expired.signal.aborted) throw new SourceError('项目心跳已中断，请核对网络后重新连接');
  } finally {
    await api.close().catch(() => {
      throw new SourceError('项目结束未获确认，请在 B 站开放平台检查状态');
    });
  }
}

if (import.meta.main) {
  const controller = new AbortController();
  process.stdin.on('end', () => controller.abort()).resume();
  process.stdout.on('error', () => controller.abort());
  const send = update => {
    if (process.stdout.writableLength > 2 * MAX_FRAME) throw new SourceError('消息过多，请断开后重新连接');
    process.stdout.write(JSON.stringify(update) + '\n');
  };
  try {
    if (Number(process.versions.node.split('.')[0]) < 24) throw new SourceError('请使用 Node.js 24 或更高版本');
    const config = JSON.parse(process.argv[1]);
    if (config.projectFile) {
      await subscribeProject(config.projectFile, send, controller.signal, project);
    } else {
      await subscribe(config, send, controller.signal);
    }
  } catch (error) {
    const reason = error instanceof SourceError ? error.message : '连接失败，请检查直播间消息源';
    if (!controller.signal.aborted) process.stdout.write(JSON.stringify({ kind: 'error', reason }) + '\n');
  } finally { process.stdin.pause(); }
}
