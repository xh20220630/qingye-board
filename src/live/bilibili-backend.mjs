// 仅供拥有 B 站开放平台授权的开发者在自己的受信任电脑上使用。
// 将以下四项写入私有 bilibili.env，切勿分享、提交或嵌入客户端。
// BILI_APP_ID=项目的数字 ID
// BILI_ACCESS_KEY_ID=开发者 AccessKeyId
// BILI_ACCESS_KEY_SECRET=开发者 AccessKeySecret
// BILI_CODE=主播授权的身份码
// 在此目录运行 node --env-file=bilibili.env bilibili-backend.mjs（Node.js 24+）。
// 工作台首次请求时开启项目。断开工作台不关闭共享项目，用 Ctrl+C 结束项目并退出。
import { createHash, createHmac, randomUUID as nonce } from 'node:crypto';
import { createServer } from 'node:http';

const address = '127.0.0.1:18423';
const route = '/bilibili/session';

export function project(env, request = fetch, onExpired = () => {}) {
  const { BILI_APP_ID: id, BILI_ACCESS_KEY_ID: key, BILI_ACCESS_KEY_SECRET: secret, BILI_CODE: code } = env;
  if (!/^[1-9]\d{0,18}$/.test(id) || BigInt(id) > 9223372036854775807n || !key || !secret || !code) {
    throw new Error('请检查 bilibili.env 中的项目 ID、开发者密钥和主播身份码');
  }
  const app_id = JSON.rawJSON(id);
  async function call(action, params) {
    const body = JSON.stringify(params);
    const headers = {
      'x-bili-accesskeyid': key,
      'x-bili-content-md5': createHash('md5').update(body).digest('hex'),
      'x-bili-signature-method': 'HMAC-SHA256',
      'x-bili-signature-nonce': nonce(),
      'x-bili-signature-version': '1.0',
      'x-bili-timestamp': String(Math.floor(Date.now() / 1000)),
    };
    const signed = Object.keys(headers).sort().map(k => k + ':' + headers[k]).join('\n');
    const authorization = createHmac('sha256', secret).update(signed).digest('hex');
    const response = await request('https://live-open.biliapi.com/v2/app/' + action, {
      method: 'POST', redirect: 'error', signal: AbortSignal.timeout(8000), body,
      headers: { ...headers, authorization, accept: 'application/json', 'content-type': 'application/json' },
    });
    if (!response.ok) throw new Error('请求失败');
    const reply = JSON.parse(await response.text(), (k, v, ctx) =>
      k === 'room_id' && typeof v === 'number' ? ctx.source : v);
    if (reply.code !== 0) {
      const error = new Error('开放平台拒绝请求');
      error.code = Number.isSafeInteger(reply.code) ? reply.code : -1;
      throw error;
    }
    return reply.data;
  }

  let session, opening, timer, heartbeat;
  let stopping = false;
  async function start() {
    const data = await call('start', { code, app_id });
    const game_id = data.game_info?.game_id;
    if (!game_id) throw new Error('缺少项目场次');
    session = { game_id, websocket_info: data.websocket_info,
      anchor_info: { room_id: data.anchor_info?.room_id, uname: data.anchor_info?.uname } };
    let failures = 0;
    timer = setInterval(() => {
      heartbeat = call('heartbeat', { game_id }).then(() => { failures = 0; }, error => {
        console.error('项目心跳失败', error.code ?? '请检查网络');
        if (error.code === 7003 || error.code === 7000 || ++failures >= 2) {
          clearInterval(timer);
          session = null;
          onExpired();
          if (![7000, 7003].includes(error.code)) {
            return call('end', { app_id, game_id }).catch(() => console.error('请在开放平台确认项目状态'));
          }
        }
      });
    }, 20_000);
    console.error('B 站授权成功，按 Ctrl+C 结束项目并退出。');
  }
  return {
    async read() {
      if (stopping) throw new Error('服务正在停止');
      if (!session) {
        opening ??= start().finally(() => { opening = null; });
        await opening;
      }
      return { code: 0, data: { websocket_info: session.websocket_info, anchor_info: session.anchor_info } };
    },
    async close() {
      stopping = true;
      await opening?.catch(() => {});
      clearInterval(timer);
      await heartbeat;
      if (session) await call('end', { app_id, game_id: session.game_id });
      session = null;
    },
  };
}

export function serve(api) {
  return createServer(async (req, res) => {
    res.setHeader('Cache-Control', 'no-store');
    res.setHeader('Content-Type', 'application/json');
    if (req.method !== 'GET' || req.url !== route || req.headers.host !== address ||
        req.headers.origin || req.headers['x-qingye-live'] !== '1') {
      res.writeHead(403).end('{}');
      return;
    }
    try {
      res.end(JSON.stringify(await api.read()));
    } catch (error) {
      console.error('无法获取授权', error.code ?? '请检查网络和项目设置');
      res.end(JSON.stringify({ code: error.code ?? -1 }));
    }
  });
}

// 工作台内嵌此模块时仅复用项目会话，不启动 HTTP 监听。
if (import.meta.main && !process.execArgv.includes('--eval')) {
  if (Number(process.versions.node.split('.')[0]) < 24) throw new Error('需要 Node.js 24 或更高版本');
  const api = project(process.env);
  const server = serve(api);
  server.on('error', () => console.error('无法启动本机服务，请确认端口 18423 未被占用。'));
  server.listen(18423, '127.0.0.1', () => console.log('等待青野连接 http://' + address + route));
  async function shutdown() {
    server.close();
    try { await api.close(); } catch { console.error('关闭请求未成功，请在开放平台确认项目状态。'); }
  }
  process.once('SIGINT', shutdown);
  process.once('SIGTERM', shutdown);
}
