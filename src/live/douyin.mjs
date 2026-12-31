import { spawn } from 'node:child_process';
import { once } from 'node:events';
import { readFile, stat } from 'node:fs/promises';
import { dirname, join } from 'node:path';
import { createInterface } from 'node:readline';
import { setTimeout as delay } from 'node:timers/promises';
import { pathToFileURL } from 'node:url';
import { isDeepStrictEqual } from 'node:util';

class ConnectionError extends Error {}

async function readJson(path, limit = 64 * 1024) {
  const info = await stat(path);
  if (!info.isFile() || info.size > limit) throw new ConnectionError('文件过大或不是普通文件');
  const text = await readFile(path, 'utf8');
  return JSON.parse(text.replace(/^\uFEFF/u, ''), (key, value, context) =>
    typeof value === 'number' && /^(id|room_id)$/.test(key) ? context.source : value);
}

async function emit(update) {
  if (!process.stdout.write(JSON.stringify(update) + '\n')) await once(process.stdout, 'drain');
}

function state(status, room = null, gaps = 0) {
  return { kind: 'state', status, room, gaps };
}

export function message(event, history = false) {
  const data = event.data ?? {};
  let text;
  switch (event.type) {
    case 'chat': text = data.text || (data.textIncomplete ? '图片或表情未能读取' : '空白弹幕'); break;
    case 'gift': text = `送出 ${data.giftName || '礼物'} × ${data.count ?? data.repeatCount ?? 1}`; break;
    case 'member': text = data.action === '2' ? '离开了直播间' : '进入了直播间'; break;
    case 'like': text = `为直播间点赞 ${data.count ?? 1} 次`; break;
    case 'social': text = data.displayText || '关注或分享了直播间'; break;
    default: return null;
  }
  return {
    kind: 'message', id: event.id, room: event.roomId, category: event.type,
    author: data.displayName || event.user?.nickname || '匿名观众', text,
    time: event.receivedAt, history: history || data.snapshotHistory === true,
    incomplete: data.textIncomplete === true, synthetic: /^(synthetic|demo)/.test(event.source),
  };
}

export async function loadSdk(root) {
  const load = name => import(pathToFileURL(join(root, 'src', name)).href);
  try {
    const [client, native, ui, normalize] = await Promise.all([
      load('sdk.mjs'), load('native-capture.mjs'), load('ui-messages.mjs'), load('normalize.mjs'),
    ]);
    return { ...client, ...native, ...ui, ...normalize };
  } catch {
    throw new ConnectionError('无法加载 douyin-live-sdk，请检查项目目录和 Node.js 版本');
  }
}

// 直接复用 SDK 的快照解析和出现次数追踪，在工作台内读取时无需另开 HTTP 端口。
export function nativeFrames(sdk) {
  let tracker;
  let trackedId;
  let gaps = 0;
  let missing = 0;
  return (cache, frame) => {
    const store = cache?.roomStore ?? cache;
    const offline = store?.status != null && Number(store.status) !== 2;
    const current = Number(store?.status) === 2
      ? sdk.normalizeRoom(store.liveStatusData?.currentRoomData) : null;
    // 伴侣重写缓存时可能短暂读到空文件。跳过不确定的帧，同时保留本场增量基线。
    if (!offline && !current && trackedId && ++missing <= 2) return [];
    missing = 0;
    if (trackedId !== current?.id) {
      trackedId = current?.id;
      tracker = undefined;
      gaps = 0;
    }
    if (!current) return [state(offline ? 'waiting_live' : 'waiting_room')];
    const { id, title } = current;
    const stats = sdk.nativeRoomStats(frame, id);
    const room = { id, title, online: stats?.onlineCount, likes: stats?.likeCount };
    if (!frame.available) return [state('waiting_window', room, gaps)];
    if (frame.stats?.roomId && frame.stats.roomId !== id) return [state('waiting_room', room, gaps)];
    tracker ??= sdk.createUiMessageTracker({ roomId: id });
    const batch = tracker.update(sdk.nativeFrameTree(frame), {
      observedAt: new Date(frame.capturedAt).toISOString(),
    });
    gaps = batch.gaps;
    return [state('reading', room, gaps), ...batch.events.map(event => message(event))];
  };
}

async function companion(sdk, config) {
  const processFrame = nativeFrames(sdk);
  let reader;
  try {
    reader = spawn(await sdk.buildNativeReader(), [config.companion, '--msaa'], {
      windowsHide: true, stdio: ['ignore', 'pipe', 'ignore'],
    });
    process.once('exit', () => reader.kill());
    await once(reader, 'spawn');
  } catch {
    throw new ConnectionError('无法启动消息读取器，请检查 Windows .NET Framework 和临时目录权限');
  }
  let lastFrame = Date.now();
  const watchdog = setInterval(() => {
    if (Date.now() - lastFrame > 30000) reader.kill();
  }, 3000);
  try {
    for await (const line of createInterface({ input: reader.stdout, crlfDelay: Infinity })) {
      lastFrame = Date.now();
      let cache;
      try {
        cache = await readJson(config.cache, 32 * 1024 * 1024);
      } catch (error) {
        if (error.code !== 'ENOENT' && !(error instanceof SyntaxError)) {
          throw new ConnectionError('无法读取直播伴侣房间缓存，请检查当前账户的文件权限');
        }
      }
      const frame = JSON.parse(line);
      if (frame.error === 'UnauthorizedAccessException') {
        throw new ConnectionError('无法访问消息浮窗，请检查青野和直播伴侣的运行权限');
      }
      for (const update of processFrame(cache, frame)) await emit(update);
    }
    throw new ConnectionError('直播伴侣消息读取器已退出或超时，请重新连接');
  } finally {
    clearInterval(watchdog);
    reader.kill();
  }
}

export function localClient(sdk, session, opened) {
  if (typeof session?.apiUrl !== 'string' || !/^http:\/\/127\.0\.0\.1(?::\d{1,5})?\/?$/.test(session.apiUrl)) {
    throw new ConnectionError('会话地址必须是本机的 http://127.0.0.1 地址');
  }
  try {
    return new sdk.DouyinLiveClient({
      baseUrl: session.apiUrl, apiKey: session.apiKey,
      fetch: async (url, options) => {
        const response = await fetch(url, { ...options, redirect: 'error' });
        if (response.ok && response.headers.get('content-type')?.startsWith('text/event-stream')) {
          await opened();
        }
        return response;
      },
    });
  } catch {
    throw new ConnectionError('会话地址或密钥无效，请重新选择 session.json');
  }
}

function fresh(timestamp) {
  const age = Date.now() - Date.parse(timestamp);
  return age >= 0 && age < 12000;
}

// 仅首次没有状态文件时允许按唯一房间订阅。已跟随过采集器后不能回退到历史房间。
async function readCapture(statusPath) {
  try {
    const capture = await readJson(statusPath);
    if (capture?.running !== true || !fresh(capture.heartbeatAt)) return null;
    if (capture.lastError === 'room_not_living') return { status: 'waiting_live' };
    if (typeof capture.currentRoomId !== 'string' || !capture.currentRoomId) return null;
    const sameRoom = capture.currentRoomId === capture.roomId;
    const stats = sameRoom && fresh(capture.statsObservedAt) ? capture.stats : null;
    const count = n => Number.isSafeInteger(n) && n >= 0 ? n : undefined;
    return {
      id: capture.currentRoomId,
      status: ['message_window_unavailable', 'message_window_hidden'].includes(capture.lastError)
        ? 'waiting_window' : 'subscribed',
      gaps: sameRoom ? count(capture.gaps) ?? 0 : 0,
      online: count(stats?.onlineCount),
      likes: count(stats?.likeCount),
    };
  } catch (error) {
    if (error.code === 'ENOENT') return undefined;
    if (error instanceof SyntaxError) return null;
    throw new ConnectionError('无法读取 SDK 采集状态，请检查文件权限');
  }
}

async function watchCapture(statusPath, signal, update) {
  while (!signal.aborted) {
    await delay(2000, undefined, { signal });
    const next = await readCapture(statusPath);
    if (!signal.aborted) await update(next);
  }
}

async function history(client, roomId, signal) {
  const recent = [];
  let cursor;
  for (let page = 0; page < 10; page++) {
    const result = await client.getEvents(roomId, { limit: 1000, cursor, signal });
    recent.push(...result.items);
    if (recent.length > 1000) recent.splice(0, recent.length - 1000);
    if (!result.hasMore) break;
    cursor = result.nextCursor;
  }
  return recent;
}

export async function subscribe(sdk, config, send, signal) {
  let session;
  try {
    session = await readJson(config.session);
  } catch {
    throw new ConnectionError('无法读取 SDK 会话，请选择可访问的 session.json');
  }
  const statusPath = join(dirname(config.session), 'capture-status.json');
  let room = null;
  let cursor;
  let gaps = 0;
  let retries = 0;
  let following = false;
  let capture;
  const recent = new Set();
  const report = () => {
    const current = capture ? { ...room, online: capture.online, likes: capture.likes } : room;
    return send(state(capture?.status ?? 'subscribed', current, gaps + (capture?.gaps ?? 0)));
  };
  const deliver = async (event, retained) => {
    if (event.roomId !== room.id || recent.has(event.id)) return;
    recent.add(event.id);
    if (recent.size > 1000) recent.delete(recent.values().next().value);
    if (event.type === 'room_stats' && !retained && !capture) {
      room = { ...room, online: event.data.onlineCount ?? room.online, likes: event.data.likeCount ?? room.likes };
      await report();
    } else if (event.type === 'room_update' && !retained && event.data.title) {
      room = { ...room, title: event.data.title };
      await report();
    } else {
      const row = message(event, retained);
      if (row) await send(row);
    }
    cursor = event.id;
  };

  while (!signal.aborted) {
    const connection = new AbortController();
    const stop = AbortSignal.any([signal, connection.signal]);
    const deadline = () => AbortSignal.any([stop, AbortSignal.timeout(8000)]);
    let changed = false;
    let connectedAt;
    const timer = setTimeout(() => connection.abort(), 20000);
    try {
      // 先建立推送再加载历史，避免房间原本为空时第一条消息落在两个请求之间。
      const client = localClient(sdk, session, async () => {
        const retained = cursor ? [] : await history(client, room.id, deadline());
        stop.throwIfAborted();
        await report();
        for (const event of retained) {
          stop.throwIfAborted();
          await deliver(event, true);
        }
        connectedAt = Date.now();
        clearTimeout(timer);
      });
      let id = config.room;
      if (!id) {
        capture = await readCapture(statusPath);
        following ||= capture !== undefined;
        id = capture?.id;
        if (!following) {
          const { items } = await client.getRooms({ limit: 2, signal: deadline() });
          if (items.length > 1) throw new ConnectionError('SDK 有多个房间，请填写要订阅的房间号');
          id = items[0]?.id;
        }
      }
      if (room && room.id !== id) {
        room = null;
        recent.clear();
        cursor = undefined;
        gaps = 0;
        retries = 0;
        if (id) await send(state('waiting_room'));
      }
      if (!id) {
        await send(state(capture?.status ?? 'waiting_room'));
        await delay(1500, undefined, { signal });
        continue;
      }
      const info = await client.getRoom(id, { signal: deadline() });
      if (info.room?.id !== id) throw new ConnectionError('SDK 返回的房间号与请求不符');
      room = { id, title: info.room.title };
      if (!config.room) {
        // API 有时先于采集器启动。即使最初只有一个旧房间，也要监听随后创建的心跳文件。
        watchCapture(statusPath, stop, async next => {
          if (next === undefined && !following) return;
          following = true;
          if (next?.id !== id) {
            changed = true;
            connection.abort();
          } else if (!isDeepStrictEqual(next, capture)) {
            capture = next;
            if (connectedAt) await report();
          }
        }).catch(error => connection.abort(error));
      }
      for await (const event of client.events(id, { lastEventId: cursor, signal: stop })) {
        stop.throwIfAborted();
        await deliver(event, false);
        retries = 0;
      }
    } catch (error) {
      if (signal.aborted) return;
      if (error instanceof ConnectionError) throw error;
      if (error.status === 401 || error.status === 403) throw new ConnectionError('SDK 拒绝访问，请检查会话密钥');
      if (error.status === 404 && config.room) throw new ConnectionError('SDK 中没有这个房间，请核对房间号');
      if (error.status === 410) {
        cursor = undefined;
        gaps++;
      }
    } finally {
      clearTimeout(timer);
      connection.abort();
    }
    if (changed) continue;
    if (connectedAt && Date.now() - connectedAt >= 15000) retries = 0;
    if (++retries > 3) throw new ConnectionError('连接 SDK 失败，请确认本机 API 已启动');
    if (room) room = { id: room.id, title: room.title };
    await send(state('reconnecting', room, gaps));
    await delay(1500, undefined, { signal });
  }
}

if (import.meta.main) {
  process.stdin.on('end', () => process.exit(0)).resume();
  process.stdout.on('error', () => process.exit(0));
  try {
    if (Number(process.versions.node.split('.')[0]) < 24) throw new ConnectionError('请使用 Node.js 24 或更高版本');
    const config = JSON.parse(process.argv[1]);
    const sdk = await loadSdk(config.sdk);
    if (config.session) await subscribe(sdk, config, emit, new AbortController().signal);
    else await companion(sdk, config);
  } catch (error) {
    await emit({ kind: 'error', reason: error instanceof ConnectionError ? error.message : '直播数据读取失败，请检查 SDK 版本后重试' });
  } finally {
    process.stdin.pause();
  }
}
