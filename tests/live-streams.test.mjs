import test from 'node:test';
import assert from 'node:assert/strict';
import { createHash, createHmac } from 'node:crypto';
import { brotliCompressSync, deflateSync } from 'node:zlib';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { setImmediate as turn } from 'node:timers/promises';
import {
  biliMessage, localUrl, packet, packets, sessionInfo, subscribe, subscribeProject,
} from '../src/live/streams.mjs';
import { project, serve } from '../src/live/bilibili-backend.mjs';

const endpoint = 'http://127.0.0.1:18423/bilibili/session';
const socket = 'ws://127.0.0.1:9000/live';
const auth = '{"key":"secret-session-value"}';
const links = ['wss://cluster-a.bilibili.com/sub', 'wss://cluster-b.bilibili.com/sub'];
const reply = {
  code: 0,
  data: { websocket_info: { auth_body: auth, wss_link: links }, anchor_info: { room_id: 101, uname: '主播' } },
};
const chat = (id, room = 101) => ({
  cmd: 'LIVE_OPEN_PLATFORM_DM', data: { msg_id: id, room_id: room, uname: '观众', msg: '你好' },
});
const push = event => packet(5, JSON.stringify(event));
const ack = packet(8, '{"code":0}');

function sockets(t, config) {
  const controller = new AbortController();
  const channels = [], outputs = [];
  t.after(() => controller.abort());
  const task = subscribe(config, update => outputs.push(update), controller.signal, url => {
    const channel = {
      url, sent: [], closed: false,
      send(data) { this.sent.push(data); },
      close() { this.closed = true; },
      receive(data) { this.onmessage({ data }); },
    };
    channels.push(channel);
    queueMicrotask(() => channel.onopen());
    return channel;
  });
  return { controller, channels, outputs, task };
}

test('回环地址与 B 站 WSS 分开校验，拒绝凭据、重定向目标和仿冒域名', () => {
  assert.equal(localUrl(socket, 'ws:'), socket);
  assert.equal(localUrl('http://[::1]:8000/', 'http:'), 'http://[::1]:8000/');
  for (const url of ['http://example.org/', endpoint + '?key=secret', 'http://name@127.0.0.1/', socket]) {
    assert.throws(() => localUrl(url, 'http:'), /本机/);
  }
  assert.deepEqual(sessionInfo(reply).room, { id: '101', title: '主播' });
  assert.equal(sessionInfo(reply.data.websocket_info).room, null);
  assert.throws(() => sessionInfo({ code: 5004, message: 'secret' }), /项目权限/);
  for (const link of ['wss://bilibili.com.evil.test/sub', 'ws://cdn.bilibili.com/', 'wss://user@a.bilibili.com/']) {
    assert.throws(() => sessionInfo({ auth_body: auth, wss_link: [link] }), /可信/);
  }
});

test('B 站解开普通合包、zlib 和 Brotli，拒绝不完整帧和解压超限', () => {
  const joined = Buffer.concat([push(chat('a')), push(chat('b'))]);
  for (const [version, compress] of [[2, deflateSync], [3, brotliCompressSync]]) {
    const compressed = packet(5, compress(joined));
    compressed.writeUInt16BE(version, 6);
    const items = [...packets(Buffer.concat([ack, compressed]))];
    assert.deepEqual(items.map(item => item.op), [8, 5, 5]);
    assert.equal(JSON.parse(items[2].body).data.msg_id, 'b');
    assert.throws(() => [...packets(compressed, { left: 32 })]);
  }
  assert.throws(() => [...packets(Buffer.alloc(16))]);
  assert.throws(() => [...packets(joined.subarray(0, joined.length - 1))]);
});

test('本机 GET 不跟随重定向，鉴权完成前不收消息，心跳回执不充当人数', async t => {
  t.mock.timers.enable({ apis: ['setInterval', 'Date'], now: 1000 });
  t.mock.method(globalThis, 'fetch', async (url, init) => {
    assert.equal(url, endpoint);
    assert.equal(init.redirect, 'error');
    assert.equal(init.headers['X-Qingye-Live'], '1');
    return Response.json(reply);
  });
  const { channels, outputs, controller, task } = sockets(t, { endpoint });
  await turn();
  const ws = channels[0];
  assert.equal(ws.url, links[0]);
  assert.deepEqual(ws.sent, [packet(7, auth)]);
  ws.receive(push(chat('old')));
  assert.equal(outputs.length, 0);
  ws.receive(Buffer.concat([ack, push(chat('a')), push(chat('a')), push(chat('b')), push(chat('c', 999))]));
  assert.equal(outputs[0].status, 'subscribed');
  assert.deepEqual(outputs.slice(1).map(row => row.id), ['a', 'b']);
  t.mock.timers.tick(20_000);
  assert.deepEqual(ws.sent[1], packet(2));
  ws.receive(packet(3, Buffer.alloc(4)));
  assert.equal(outputs.length, 3);
  t.mock.timers.tick(20_000);
  assert.equal(ws.sent.length, 3);
  t.mock.timers.tick(20_000);
  assert.ok(ws.closed);
  controller.abort();
  await task;
  assert.ok(!JSON.stringify(outputs).includes('secret'));
});

test('文件授权、换线重连及跨连接去重，保留长数字标识', async t => {
  const directory = await mkdtemp(join(tmpdir(), 'qingye-bili-'));
  t.after(() => rm(directory, { recursive: true, force: true }));
  const session = join(directory, '会话.json');
  await writeFile(session, '\uFEFF' + JSON.stringify(reply));
  const { channels, outputs, controller, task } = sockets(t, { session });
  const wait = async count => {
    for (let i = 0; i < 150 && channels.length < count; i++) {
      await new Promise(resolve => setTimeout(resolve, 15));
    }
    assert.equal(channels.length, count);
  };
  await wait(1);
  channels[0].receive(ack);
  channels[0].receive(push(chat('a')));
  channels[0].onclose();
  await wait(2);
  assert.equal(channels[1].url, links[1]);
  assert.equal(outputs.at(-1).status, 'reconnecting');
  assert.equal(outputs.at(-1).gaps, 1);
  channels[1].receive(ack);
  channels[1].receive(push(chat('a')));
  channels[1].receive(packet(5, JSON.stringify(chat('b')).replace('"b"', '9876543210987654321')));
  channels[0].receive(push(chat('retired')));
  assert.deepEqual(outputs.filter(x => x.kind === 'message').map(x => x.id), ['a', '9876543210987654321']);
  controller.abort();
  await task;
  assert.ok(channels.every(ws => ws.closed));
});

test('鉴权失败不会宣称已连接，也不会输出敏感字段', async t => {
  t.mock.method(globalThis, 'fetch', async () => Response.json(reply));
  const { channels, outputs, task } = sockets(t, { endpoint });
  await turn();
  channels[0].receive(packet(8, '{"code":-1,"message":"secret"}'));
  await assert.rejects(task, error => /授权/.test(error.message) && !error.message.includes('secret'));
  assert.deepEqual(outputs, []);
  assert.ok(channels[0].closed);
});

test('反复鉴权成功但收不到心跳时，三次换线后停止', { timeout: 11_000 }, async t => {
  t.mock.timers.enable({ apis: ['setInterval', 'Date'], now: 0 });
  t.mock.method(globalThis, 'fetch', async () => Response.json(reply));
  const states = [];
  const task = subscribe({ endpoint }, state => states.push(state.status), new AbortController().signal, () => {
    const ws = { send() {}, close() {} };
    queueMicrotask(() => {
      ws.onopen();
      ws.onmessage({ data: ack });
      t.mock.timers.tick(40_000);
    });
    return ws;
  });
  await assert.rejects(task, /长连无响应/);
  assert.equal(states.filter(s => s === 'reconnecting').length, 3);
});

test('礼物、点赞、进场和付费留言可筛选，不把其他房间的结束事件当成本场', () => {
  for (const [kind, category] of [['SEND_GIFT', 'gift'], ['LIKE', 'like'], ['LIVE_ROOM_ENTER', 'member'], ['SUPER_CHAT', 'chat']]) {
    const data = { uname: '测试观众', msg_id: kind, gift_name: '花', gift_num: 2, message: '你好' };
    const item = biliMessage({ cmd: 'LIVE_OPEN_PLATFORM_' + kind, data }, '101');
    assert.equal(item.category, category);
    assert.equal(item.author, '测试观众');
  }
  const cmd = 'LIVE_OPEN_PLATFORM_INTERACTION_END';
  assert.equal(biliMessage({ cmd, data: { room_id: 102 } }, '101'), null);
  assert.throws(() => biliMessage({ cmd, data: { room_id: 101 } }, '101'), /项目已结束/);
});

test('本机流只读，过滤重复和异房消息，错误不回显原始内容', async t => {
  const { channels, outputs, task } = sockets(t, { socket });
  const ws = channels[0];
  await turn();
  const sample = { room: 'a', id: '1', author: '观众', text: '你好', synthetic: true };
  for (const row of [sample, sample, { ...sample, id: '2', room: 'b' }, { ...sample, id: '3', category: 'gift' }]) {
    ws.receive(JSON.stringify(row));
  }
  assert.equal(outputs[0].status, 'subscribed');
  assert.equal(outputs[1].room.id, 'a');
  assert.deepEqual(outputs.slice(2).map(row => row.id), ['1', '3']);
  assert.equal(outputs[2].synthetic, true);
  assert.deepEqual(ws.sent, []);
  ws.receive('secret');
  await assert.rejects(task, /本机消息格式/);
  assert.ok(!JSON.stringify(outputs).includes('secret'));
});

test('示例后端按官方签名启动，复用同一场次，独立维持项目心跳并主动结束', async t => {
  t.mock.timers.enable({ apis: ['setInterval'] });
  const calls = [];
  const env = { BILI_APP_ID: '912345678912345678', BILI_ACCESS_KEY_ID: 'fake-key',
    BILI_ACCESS_KEY_SECRET: 'fake-secret', BILI_CODE: 'fake-code' };
  const api = project(env, async (url, { body, headers, redirect }) => {
    const action = url.split('/').at(-1);
    calls.push(action);
    assert.equal(redirect, 'error');
    assert.equal(headers['x-bili-content-md5'], createHash('md5').update(body).digest('hex'));
    const signature = Object.keys(headers).filter(k => k.startsWith('x-bili-')).sort()
      .map(k => k + ':' + headers[k]).join('\n');
    assert.equal(headers.authorization, createHmac('sha256', env.BILI_ACCESS_KEY_SECRET).update(signature).digest('hex'));
    if (action !== 'heartbeat') assert.ok(body.includes('"app_id":' + env.BILI_APP_ID));
    if (action !== 'start') assert.equal(JSON.parse(body).game_id, 'game1');
    return Response.json({ code: 0, data: { ...reply.data, game_info: { game_id: 'game1' } } });
  });
  const [a, b] = await Promise.all([api.read(), api.read()]);
  assert.deepEqual(a, b);
  assert.equal(a.data.game_info, undefined);
  assert.ok(!JSON.stringify(a).includes('fake-'));
  t.mock.timers.tick(20_000);
  await turn();
  await api.close();
  assert.deepEqual(calls, ['start', 'heartbeat', 'end']);
  await assert.rejects(api.read());
});

test('自管项目只从私有文件取四个字段，断开后结束本场且不启动本机服务', async t => {
  const dir = await mkdtemp(join(tmpdir(), 'qingye-project-'));
  t.after(() => rm(dir, { recursive: true, force: true }));
  const file = join(dir, 'bilibili.env');
  const signal = new AbortController();
  let closed = 0;
  const events = [];
  const open = env => {
    assert.equal(env.NODE_OPTIONS, undefined);
    assert.equal(env.BILI_CODE, 'fake-code');
    return { async read() { return reply; }, async close() { closed++; } };
  };
  await writeFile(file, 'BILI_APP_ID=1');
  await assert.rejects(subscribeProject(file, () => {}, signal.signal, open), /模板/);
  await writeFile(file, 'BILI_APP_ID=1\nBILI_ACCESS_KEY_ID=fake-key\nBILI_ACCESS_KEY_SECRET=fake-secret\nBILI_CODE=fake-code\nNODE_OPTIONS=ignored');
  await subscribeProject(file, update => events.push(update), signal.signal, open, () => {
    const ws = { send() {}, close() {} };
    queueMicrotask(() => {
      ws.onopen();
      ws.onmessage({ data: ack });
      ws.onmessage({ data: push(chat('ok')) });
      signal.abort();
    });
    return ws;
  });
  assert.equal(closed, 1);
  assert.equal(events.at(-1).id, 'ok');
  assert.ok(!JSON.stringify(events).includes('fake-'));
});

test('示例服务拒绝网页和错误请求，不启动项目', async () => {
  let opened = false;
  const server = serve({ async read() { opened = true; return reply; } });
  const [handler] = server.listeners('request');
  const headers = { host: '127.0.0.1:18423', 'x-qingye-live': '1' };
  const req = { method: 'GET', url: '/bilibili/session', headers };
  const res = { setHeader() {}, writeHead(status) { this.status = status; return this; }, end() {} };
  for (const bad of [{ ...req, method: 'POST' }, { ...req, headers: { ...headers, origin: 'https://example.org' } },
    { ...req, headers: { host: '127.0.0.1:18423' } }]) {
    await handler(bad, res);
    assert.equal(res.status, 403);
    assert.equal(opened, false);
  }
  await handler(req, res);
  assert.equal(opened, true);
});
