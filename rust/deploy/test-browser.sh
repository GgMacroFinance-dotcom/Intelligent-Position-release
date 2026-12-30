#!/bin/sh
# 仅在启用了 browser 和 tcms 的临时验收项目中运行。使用与启动时相同的 Compose 配置。
set -eu

running_id() {
    id=$(docker compose ps -q "$1")
    test -n "$id" || { echo "$1 未运行" >&2; exit 1; }
    docker inspect -f '{{.Id}}' "$id"
}

# MCP 没有鉴权。即使浏览器只连一个网络，混入同网的其他容器也可以直接调用它。
browser=$(running_id browser)
ip=$(running_id ip)
test "$(docker inspect -f '{{len .NetworkSettings.Networks}}' "$browser")" = 1 ||
    { echo "浏览器必须只连一个网络" >&2; exit 1; }
published=$(docker port "$browser")
test -z "$published" || { echo "浏览器不得发布端口" >&2; exit 1; }
network=$(docker inspect -f '{{range .NetworkSettings.Networks}}{{.NetworkID}}{{end}}' "$browser")
members=$(docker network inspect -f '{{range $id, $_ := .Containers}}{{println $id}}{{end}}' "$network")
test "$(printf '%s\n' "$members" | sort)" = "$(printf '%s\n' "$browser" "$ip" | sort)" ||
    { echo "浏览器网络只能有 browser 和 ip 两个容器" >&2; exit 1; }

# 从后端容器取地址，避免把 DNS 解析失败误判为 TCP 隔离。
backend_ip() {
    id=$(running_id "$1")
    # 直连容器 IP 失败，还要排除能通过宿主机发布端口绕回后端的情况。
    bindings=$(docker inspect -f '{{range $port, $entries := .NetworkSettings.Ports}}{{range $entries}}{{println $port .HostIp}}{{end}}{{end}}' "$id")
    if [ -n "$bindings" ] && [ "$1:$bindings" != "tcms:7341/tcp 127.0.0.1" ]; then
        echo "$1 不应发布端口，只有 TCMS 审核页可绑定到 127.0.0.1" >&2
        exit 1
    fi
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
const backends = [['postgres', pg, 5432], ['tcms', tcms, 7341]];
for (const [name, address, port] of backends) {
  assert(isIPv4(address), name);
  if (source === 'ip') {
    assert.equal((await lookup(name, {family: 4})).address, address);
    await tcp(address, port);
  } else {
    await assert.rejects(tcp(address, port), {code: /^(ETIMEDOUT|ENETUNREACH|EHOSTUNREACH|ECONNREFUSED)$/});
  }
  console.log(source, name, source === 'ip' ? 'reachable' : 'TCP isolated');
}
if (source === 'browser') {
  // 同网的 ip 应当能解析且能连通，防止把浏览器整体断网误判为隔离成功。
  await tcp('ip', 7878);
  console.log('browser ip reachable');
  for (const [name, address] of backends) {
    const ips = await lookup(name, {all:true}).catch(e => {
      if (e.code === 'ENOTFOUND') return [];
      // 未知名称可能被转给外部 DNS。解析器临时故障时不能判定隔离成功。
      if (e.code === 'EAI_AGAIN') {
        console.error(name, 'DNS 暂不可用，未确认名称隔离');
        process.exitCode = 1;
        return null;
      }
      throw e;
    });
    if (!ips) continue;
    // 外部 DNS 可能给未知名称返回合成地址，只检查是否暴露了实际容器地址。
    assert(!ips.some(ip => ip.address === address), name);
    console.log('browser', name, 'DNS isolated');
  }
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
  const returning = req.headers.cookie?.split(/;\s*/).includes('test136=1');
  res.end(returning ? '<h1>returning</h1>' : '<h1>fresh</h1>');
});
page.listen(0, '0.0.0.0');
await once(page, 'listening');
const base = 'http://ip:' + page.address().port;
const url = 'http://browser:8931/mcp';
const sessions = [];
let id = 0;
async function rpc(session, method, params, expectedError) {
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
  assert(!result.error, method);
  if (expectedError) {
    assert(result.result.isError && result.result.content.some(c => c.text?.includes(expectedError)), expectedError);
  } else {
    assert(!result.result.isError, method);
  }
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
  // 网络上能到达 ip，所以必须确认是 Playwright 明确拦截了控制台来源。
  await rpc(b, 'tools/call', {name:'browser_navigate', arguments:{url:'http://ip:7878/healthz'}}, 'ERR_BLOCKED_BY_CLIENT');
  console.log('Playwright MCP: console origin blocked');
} finally {
  page.close();
  await Promise.all(sessions.map(session => fetch(url, {method:'DELETE', headers:{'Mcp-Session-Id':session}, signal:AbortSignal.timeout(5000)})));
}
JS
