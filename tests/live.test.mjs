import test from 'node:test';
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { once } from 'node:events';
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { setTimeout as delay } from 'node:timers/promises';
import { fileURLToPath, pathToFileURL } from 'node:url';
import { loadSdk, localClient, message, nativeFrames, subscribe } from '../src/live/douyin.mjs';

const root = process.env.QINGYE_DOUYIN_SDK || fileURLToPath(new URL('../../douyin-live-sdk/', import.meta.url));
const sdk = await loadSdk(root);
const { createServer } = await import(pathToFileURL(join(root, 'src/server.mjs')));
const { MemoryStore } = await import(pathToFileURL(join(root, 'src/store.mjs')));
const roomId = '7696507692210555675';
const time = '2026-10-14T14:00:00.000Z';
const cache = id => ({ roomStore: { status: 2, liveStatusData: { currentRoomData: {
  id_str: id, title: '测试直播间', user_count: 0,
} } } });
const event = (id, type = 'chat', data = { text: '消息' }) => ({
  id, roomId, type, data, source: 'synthetic', receivedAt: time,
});

function frame(...texts) {
  const nodes = [{ index: 0, depth: 0, role: 'Document', name: '' }];
  for (const text of texts) {
    nodes.push({ index: nodes.length, depth: 1, role: 'Custom', name: '' });
    nodes.push({ index: nodes.length, depth: 2, role: 'Link', name: '青野 :' });
    nodes.push({ index: nodes.length, depth: 2, role: 'Text', name: text });
  }
  return { available: true, document: 'message-float', capturedAt: time, nodes,
    stats: { roomId, onlineCount: 12, likeCount: 30 } };
}

test('原生快照标记历史、保留同文新增、上报缺口并隔离不同场次', () => {
  const next = nativeFrames(sdk);
  assert.equal(next({ status: 0 }, frame('旧'))[0].status, 'waiting_live');
  const first = next(cache(roomId), frame('相同'));
  assert.equal(first[0].room.id, roomId);
  assert.equal(first[0].room.online, 12);
  assert.equal(first[1].history, true);
  assert.equal(first[1].author, '青野');
  assert.equal(next(cache(roomId), frame('相同')).length, 1);
  const added = next(cache(roomId), frame('相同', '相同'));
  assert.equal(added[1].history, false);
  assert.notEqual(added[1].id, first[1].id);
  assert.equal(next(cache(roomId), frame('缺少重叠'))[0].gaps, 1);
  const [waiting] = next(cache('second'), { ...frame(), available: false });
  assert.equal(waiting.status, 'waiting_window');
  assert.equal(waiting.room.online, undefined);
  assert.equal(waiting.gaps, 0);
  const conflict = next(cache('second'), frame('仍是上场的消息'));
  assert.equal(conflict.length, 1);
  assert.equal(conflict[0].status, 'waiting_room');
  const second = next(cache('second'), { ...frame('第二场'), stats: { roomId: 'second', onlineCount: 0 } });
  assert.equal(second[1].history, true);
  assert.equal(second[0].room.online, 0);
});

test('缓存重写时暂缓采样，连续不可读后清场并在恢复时重新载入首帧', () => {
  const next = nativeFrames(sdk);
  next(cache(roomId), frame('开场'));
  assert.deepEqual(next(undefined, frame('中间帧')), []);
  const recovered = next(cache(roomId), frame('开场', '新增'));
  assert.equal(recovered.length, 2);
  assert.equal(recovered[1].history, false);
  next(undefined, frame());
  next(undefined, frame());
  assert.equal(next(undefined, frame())[0].status, 'waiting_room');
  assert.equal(next(cache(roomId), frame('新增'))[1].history, true);
});

test('映射匿名、图片和互动消息，只传递展示所需的字段', () => {
  const row = message({ ...event('a', 'chat', { textIncomplete: true }), user: { id: 'private' } });
  assert.equal(row.author, '匿名观众');
  assert.equal(row.incomplete, true);
  assert.equal(row.synthetic, true);
  assert.equal(JSON.stringify(row).includes('private'), false);
  assert.equal(message(event('b', 'gift', { giftName: '花', count: 2 })).text, '送出 花 × 2');
  assert.equal(message(event('c', 'room_stats', { onlineCount: 8 })), null);
  assert.equal(message(event('d', 'like', { count: 3 })).text, '为直播间点赞 3 次');
  assert.equal(message(event('e', 'member', { action: '2' })).text, '离开了直播间');
});

test('会话拒绝外部地址、带凭据地址和额外 URL 参数', () => {
  for (const apiUrl of ['http://127.0.0.1.evil.invalid', 'http://user@127.0.0.1', 'http://127.0.0.1/?foo', 'http://[::1]']) {
    assert.throws(() => localClient(sdk, { apiUrl, apiKey: randomUUID() }), /127.0.0.1/);
  }
});

async function setup(t, options) {
  const dir = await mkdtemp(join(tmpdir(), 'qingye-live-'));
  const session = join(dir, 'session.json');
  const apiKey = randomUUID();
  const store = new MemoryStore(options);
  const server = createServer({ store, apiKey });
  server.listen(0, '127.0.0.1');
  await once(server, 'listening');
  const apiUrl = 'http://127.0.0.1:' + server.address().port;
  await writeFile(session, JSON.stringify({ apiKey, apiUrl }));
  const controller = new AbortController();
  const rows = [];
  const run = room => subscribe(sdk, { session, room }, async row => rows.push(row), controller.signal);
  t.after(async () => {
    controller.abort();
    server.closeAllConnections();
    await new Promise(resolve => server.close(resolve));
    await rm(dir, { force: true, recursive: true });
  });
  return { dir, store, server, session, rows, run, controller };
}

async function waitFor(predicate, timeout = 8000) {
  const end = Date.now() + timeout;
  while (!predicate() && Date.now() < end) await delay(20);
  assert.ok(predicate(), '未在预期时间内收到事件');
}

test('用真实 SDK 在回环地址读取分页历史、实时 SSE、统计和重连回放', async t => {
  const { store, server, rows, run, controller } = await setup(t);
  store.ingestEvents(Array.from({ length: 1000 }, (_, i) => event(String(i))));
  store.ingestEvents([event('1000')]);
  const stream = run('');
  const messages = () => rows.filter(row => row.kind === 'message');
  await waitFor(() => rows.at(-1)?.id === '1000');
  assert.equal(messages().length, 1000);
  assert.equal(messages()[0].id, '1');
  assert.ok(messages().every(m => m.history));
  store.ingestEvents([event('live'), event('stats', 'room_stats', { onlineCount: 0, likeCount: 3 })]);
  await waitFor(() => rows.at(-1)?.room?.likes === 3);
  assert.equal(rows.at(-1).room.online, 0);
  assert.equal(messages().at(-1).history, false);
  server.closeAllConnections();
  await waitFor(() => rows.at(-1)?.status === 'reconnecting');
  store.ingestEvents([event('missed')]);
  await waitFor(() => rows.at(-1)?.id === 'missed');
  assert.equal(messages().length, 1002);
  assert.equal(messages().at(-1).history, false);
  controller.abort();
  await stream;
});

test('过期游标提示缺口，重新同步历史时不会把旧记录计作实时推送', async t => {
  const { store, server, rows, run, controller } = await setup(t, { maxEventsPerRoom: 1 });
  store.ingestEvents([event('first')]);
  const stream = run(roomId);
  await waitFor(() => rows.at(-1)?.id === 'first');
  server.closeAllConnections();
  await waitFor(() => rows.at(-1)?.status === 'reconnecting');
  store.ingestEvents([event('second')]);
  await waitFor(() => rows.at(-1)?.id === 'second');
  assert.equal(rows.at(-1).history, true);
  assert.ok(rows.some(row => row.gaps === 1));
  controller.abort();
  await stream;
});

test('先订阅 API 后启动采集器，切换到本场并显示浮窗状态、缺口和有效统计', async t => {
  const { dir, store, rows, run, controller } = await setup(t);
  store.ingestEvents([event('old')]);
  const stream = run('');
  await waitFor(() => rows.at(-1)?.id === 'old');
  store.ingestEvents([{ ...event('new'), roomId: 'second' }]);
  const now = new Date().toISOString();
  const update = changes => writeFile(join(dir, 'capture-status.json'), JSON.stringify({
    running: true, roomId: 'second', currentRoomId: 'second', heartbeatAt: now, gaps: 3,
    statsObservedAt: now, stats: { onlineCount: 0, likeCount: 7 }, ...changes,
  }));
  await update({ lastError: 'message_window_hidden' });
  await waitFor(() => rows.at(-1)?.id === 'new');
  const waiting = rows.at(-2);
  assert.equal(waiting.status, 'waiting_window');
  assert.equal(waiting.room.online, 0);
  assert.equal(waiting.room.likes, 7);
  assert.equal(waiting.gaps, 3);
  await update({ statsObservedAt: new Date(Date.now() - 20000).toISOString() });
  await waitFor(() => rows.at(-1)?.status === 'subscribed');
  assert.equal(rows.at(-1).room.likes, undefined);
  assert.deepEqual(rows.filter(r => r.kind === 'message').map(r => r.id), ['old', 'new']);
  await rm(join(dir, 'capture-status.json'));
  await waitFor(() => rows.at(-1)?.status === 'waiting_room');
  assert.equal(rows.at(-1).room, null);
  controller.abort();
  await stream;
});

test('手填房间号固定订阅，历史更新不能覆盖当前标题', async t => {
  const { dir, store, rows, run, controller } = await setup(t);
  store.ingestEvents([event('title', 'room_update', { title: '旧标题' }), event('first')]);
  store.ingestRoom({ id: roomId, title: '当前标题', source: 'synthetic' });
  await writeFile(join(dir, 'capture-status.json'), JSON.stringify({
    currentRoomId: 'second', running: true, heartbeatAt: new Date().toISOString(),
  }));
  const stream = run(roomId);
  await waitFor(() => rows.at(-1)?.id === 'first');
  assert.equal(rows.at(-2).room.title, '当前标题');
  store.ingestEvents([event('title-live', 'room_update', { title: '新标题' })]);
  await waitFor(() => rows.at(-1)?.room?.title === '新标题');
  controller.abort();
  await stream;
});

test('SSE 已开通但历史连续读取失败时，有限重试且不发送已订阅状态', { timeout: 10000 }, async t => {
  const { session, store, rows, controller } = await setup(t);
  store.ingestEvents([event('first')]);
  class BrokenHistory extends sdk.DouyinLiveClient {
    async getEvents() { throw new Error('模拟历史读取失败'); }
  }
  const stream = subscribe({ DouyinLiveClient: BrokenHistory }, { session, room: roomId },
    async row => rows.push(row), controller.signal);
  await assert.rejects(stream, /连接 SDK 失败/);
  assert.deepEqual(rows.map(row => row.status), ['reconnecting', 'reconnecting', 'reconnecting']);
});

test('多房间不猜测本场，跟随采集心跳切换房间并清除过期会话', async t => {
  const { dir, store, rows, run, controller } = await setup(t);
  store.ingestEvents([event('old'), { ...event('new'), roomId: 'second' }]);
  await assert.rejects(run(''), /多个房间/);
  const status = (id, age = 0) => writeFile(join(dir, 'capture-status.json'), JSON.stringify({
    currentRoomId: id, running: true, heartbeatAt: new Date(Date.now() - age).toISOString(),
  }));
  await status('second');
  const stream = run('');
  await waitFor(() => rows.at(-1)?.id === 'new');
  assert.ok(!rows.some(row => row.id === 'old'));
  await status(roomId);
  await waitFor(() => rows.at(-1)?.id === 'old');
  await status(roomId, 20000);
  await waitFor(() => rows.at(-1)?.status === 'waiting_room');
  assert.equal(rows.at(-1).room, null);
  controller.abort();
  await stream.catch(error => { assert.equal(error.name, 'AbortError'); });
});

test('Windows 原生读取器在找不到对应浮窗时等待，关闭输入管道后退出',
  { skip: process.platform !== 'win32', timeout: 40000 }, async t => {
    const dir = await mkdtemp(join(tmpdir(), 'qingye-reader-'));
    const path = join(dir, 'room.json');
    await writeFile(path, JSON.stringify(cache(roomId)));
    const source = await readFile(new URL('../src/live/douyin.mjs', import.meta.url), 'utf8');
    const child = spawn(process.execPath, ['--input-type=module', '--eval', source, '--',
      JSON.stringify({ sdk: root, cache: path, companion: join(dir, '没有这个程序.exe') })], { windowsHide: true });
    t.after(async () => {
      if (child.exitCode === null) child.kill();
      await rm(dir, { force: true, recursive: true });
    });
    const exit = once(child, 'exit');
    const lines = createInterface({ input: child.stdout });
    const [line] = await once(lines, 'line');
    const update = JSON.parse(line);
    assert.equal(update.status, 'waiting_window', line);
    assert.equal(update.room.id, roomId);
    child.stdin.end();
    assert.equal((await exit)[0], 0);
  });
