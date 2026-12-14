// 补打印：node dump.mjs <协调员对话 id> <开始毫秒> [结束毫秒]
const coordThread = process.argv[2]; const t0 = Number(process.argv[3]); const tEnd = Number(process.argv[4] ?? 9e15);
const ws = new WebSocket('ws://127.0.0.1:7878/ws');
let nextId = 1; const pending = new Map();
ws.onmessage = (ev) => { const m = JSON.parse(ev.data); if (m.type === 'reply') { const p = pending.get(m.id); pending.delete(m.id); if (p) m.ok ? p.resolve(m.data) : p.reject(new Error(m.error)); } };
const request = (body) => new Promise((resolve, reject) => { const id = nextId++; pending.set(id, { resolve, reject }); ws.send(JSON.stringify({ id, ...body })); });
const say = (s = '') => console.log(s);
const quote = (s) => String(s).split('\n').map((l) => '> ' + l).join('\n');
const short = (s, n = 600) => (String(s).length > n ? String(s).slice(0, n) + '…' : String(s));
await new Promise((r) => (ws.onopen = r));
const tasks = (await request({ type: 'list_tasks', limit: 50 })).filter((t) => t.origin_thread_id === coordThread);
const dumpThread = async (threadId, title) => {
  const h = await request({ type: 'history', thread_id: threadId, limit: 300 });
  say(`## ${title}\n`);
  for (const m of h) {
    const b = m.body;
    const who = m.author.kind === 'agent' ? m.author.agent_id : m.author.kind === 'human' ? m.author.name : '系统';
    if (b.kind === 'text') say(`**${who}**：\n\n${quote(b.text)}\n`);
    else if (b.kind === 'tool_call') say(`- 调用 \`${b.name}\` ${short(JSON.stringify(b.input), 300)}`);
    else if (b.kind === 'tool_result') say(`  - 结果${b.ok ? '' : '（出错）'}：${short(String(b.output).replace(/\n/g, ' '), 300)}`);
    else say(`- [${b.kind}] ${short(JSON.stringify(b), 300)}`);
  }
  say();
};
await dumpThread(coordThread, '协调员的对话');
for (const t of tasks) {
  say(`## 任务：${t.title}\n\n- 派给：${t.role} / ${t.assignee}，状态 ${t.status}\n- 说明：\n\n${quote(t.description)}\n\n- 交回：\n\n${quote(t.result ?? '（无）')}\n`);
  if (t.thread_id) await dumpThread(t.thread_id, `${t.assignee} 的对话`);
}
ws.close(); process.exit(0);
