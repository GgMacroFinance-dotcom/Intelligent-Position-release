#!/bin/sh
# 仅在启用了 browser 和 tcms 的临时验收项目中运行。使用与启动时相同的 Compose 配置。
set -eu

# 先检查运行中的容器，防止误把浏览器接入其他网络或把 MCP 端口发布到宿主机。
browser=$(docker compose ps -q browser)
test -n "$browser" || { echo "browser 未运行" >&2; exit 1; }
test "$(docker inspect -f '{{len .NetworkSettings.Networks}} {{len .HostConfig.PortBindings}}' "$browser")" = "1 0" ||
    { echo "浏览器必须只连一个网络，且不得发布端口" >&2; exit 1; }

# 从后端容器取地址，避免把 DNS 解析失败误判为 TCP 隔离。
backend_ip() {
    id=$(docker compose ps -q "$1")
    test -n "$id" || { echo "$1 未运行" >&2; exit 1; }
    docker inspect -f '{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}' "$id"
}
pg=$(backend_ip postgres)
tcms=$(backend_ip tcms)

for service in ip browser; do
    docker compose exec -T "$service" node --input-type=module - "$service" "$pg" "$tcms" <<'JS'
import assert from 'node:assert/strict';
import {lookup} from 'node:dns/promises';
import {connect, isIPv4} from 'node:net';

const [, , source, pg, tcms] = process.argv;
function tcp(host, port) {
  return new Promise((resolve, reject) => {
    const socket = connect({host, port});
    socket.setTimeout(2500, () => socket.destroy(Object.assign(new Error('timeout'), {code: 'ETIMEDOUT'})));
    socket.once('connect', () => { socket.destroy(); resolve(); });
    socket.once('error', reject);
  });
}
for (const [name, address, port] of [['postgres', pg, 5432], ['tcms', tcms, 7341]]) {
  assert(isIPv4(address), name);
  if (source === 'ip') {
    assert.equal((await lookup(name, {family: 4})).address, address);
    await tcp(address, port);
  } else {
    // 外部 DNS 可能给未知名称返回合成地址，只检查是否暴露了实际容器地址。
    const ips = await lookup(name, {all:true}).catch(e => {
      if (e.code === 'ENOTFOUND') return [];
      throw e;
    });
    assert(!ips.some(ip => ip.address === address), name);
    await assert.rejects(tcp(address, port), {code: /^(ETIMEDOUT|ENETUNREACH|EHOSTUNREACH|ECONNREFUSED)$/});
  }
  console.log(source, name, source === 'ip' ? 'reachable' : 'isolated');
}
JS
done

# 在 ip 容器起临时测试页。两个 HTTP 会话访问同一源，第二个不应继承第一个的 cookie。
docker compose exec -T ip node --input-type=module - <<'JS'
import assert from 'node:assert/strict';
import {createServer, get} from 'node:http';
import {once} from 'node:events';

const page = createServer((req, res) => {
  res.setHeader('Content-Type', 'text/html');
  if (req.url === '/set') res.setHeader('Set-Cookie', 'test136=1; Path=/');
  res.end(req.headers.cookie === 'test136=1' ? '<h1>returning</h1>' : '<h1>fresh</h1>');
});
page.listen(0, '0.0.0.0');
await once(page, 'listening');
const base = 'http://ip:' + page.address().port;
const url = 'http://browser:8931/mcp';
const sessions = [];
let id = 0;
async function rpc(session, method, params) {
  const headers = {'Content-Type':'application/json', Accept:'application/json, text/event-stream'};
  if (session) headers['Mcp-Session-Id'] = session;
  const request = {jsonrpc:'2.0', method, params};
  if (!method.startsWith('notifications/')) request.id = ++id;
  const r = await fetch(url, {method:'POST', headers, body:JSON.stringify(request), signal:AbortSignal.timeout(30000)});
  assert(r.ok, method + ' HTTP ' + r.status);
  if (!request.id) return;
  const text = await r.text();
  const data = text.split('\n').find(line => line.startsWith('data:'));
  const result = JSON.parse(data ? data.slice(5) : text);
  assert.equal(result.id, request.id);
  assert(!result.error && !result.result.isError, method);
  if (!session) {
    const created = r.headers.get('mcp-session-id');
    assert(created && !sessions.includes(created));
    sessions.push(created);
    await rpc(created, 'notifications/initialized', {});
    return created;
  }
  return result.result;
}
async function visit(session, path, marker) {
  await rpc(session, 'tools/call', {name:'browser_navigate', arguments:{url:base + path}});
  const result = await rpc(session, 'tools/call', {name:'browser_snapshot', arguments:{}});
  assert(result.content.some(c => c.text?.includes(marker)), marker);
}
try {
  const [wrongHost] = await once(get(url, {headers:{Host:'ip:8931'}, signal:AbortSignal.timeout(5000)}), 'response');
  wrongHost.destroy();
  assert.equal(wrongHost.statusCode, 403);
  const init = {protocolVersion:'2025-03-26', capabilities:{}, clientInfo:{name:'compose-test', version:'1'}};
  const a = await rpc(null, 'initialize', init);
  const b = await rpc(null, 'initialize', init);
  await visit(a, '/set', 'fresh');
  await visit(a, '/', 'returning');
  await visit(b, '/', 'fresh');
  console.log('Playwright MCP: separate browser contexts');
} finally {
  page.close();
  await Promise.all(sessions.map(session => fetch(url, {method:'DELETE', headers:{'Mcp-Session-Id':session}, signal:AbortSignal.timeout(5000)})));
}
JS
