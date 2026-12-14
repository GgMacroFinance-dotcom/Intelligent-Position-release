// 完整链路驱动：给协调员发一条需求，等派出的任务全部结项、协调员汇总完，把经过打印成 Markdown。
// 用法：node drive.mjs <需求文本文件> [ws://127.0.0.1:7878/ws] > run.md
// 卡片：等 90 秒没人选就按推荐项选（记成“张三”选的），并在输出里写明。
import { readFileSync } from 'node:fs';
const text = readFileSync(process.argv[2], 'utf8').trim();
const url = process.argv[3] ?? 'ws://127.0.0.1:7878/ws';
const COORD = 'coord-1';
const ws = new WebSocket(url);
let nextId = 1;
const pending = new Map();
const events = [];
ws.onmessage = (ev) => {
  const m = JSON.parse(ev.data);
  if (m.type === 'reply') {
    const p = pending.get(m.id);
    pending.delete(m.id);
    if (p) m.ok ? p.resolve(m.data) : p.reject(new Error(m.error ?? JSON.stringify(m)));
  } else if (m.type === 'event') {
    events.push({ at: Date.now(), e: m.event });
  }
};
const request = (body) =>
  new Promise((resolve, reject) => {
    const id = nextId++;
    pending.set(id, { resolve, reject });
    ws.send(JSON.stringify({ id, ...body }));
  });
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const say = (s = '') => console.log(s);
const quote = (s) => String(s).split('\n').map((l) => '> ' + l).join('\n');
const short = (s, n = 600) => (String(s).length > n ? String(s).slice(0, n) + '…' : String(s));

await new Promise((r) => (ws.onopen = r));
const t0 = Date.now();
const spend0 = await request({ type: 'spend_today' });
const sent = await request({ type: 'send', agent_id: COORD, text, author: '张三' });
const coordThread = sent.message.thread_id;
say(`# 完整链路运行记录\n\n开始：${new Date(t0).toISOString()}\n\n## 张三发给协调员\n\n${quote(text)}\n`);

const answered = new Set();
const cards = [];
let coordTurnsAfterDone = 0;
let doneAt = null;
const deadline = t0 + 25 * 60_000;
while (Date.now() < deadline) {
  await sleep(5000);
  const tasks = (await request({ type: 'list_tasks', limit: 50 })).filter((t) => t.created_at_ms >= t0 - 1000);
  const approvals = await request({ type: 'list_approvals', pending_only: true, limit: 20 });
  for (const a of approvals) {
    if (answered.has(a.id)) continue;
    if (!a._seen) a._seen = Date.now();
    const first = cards.find((c) => c.id === a.id) ?? (cards.push({ id: a.id, a, seen: Date.now() }), cards.at(-1));
    if (Date.now() - first.seen > 90_000) {
      const choice = a.recommended ?? 0;
      await request({ type: 'resolve_approval', approval_id: a.id, choice, author: '张三' });
      answered.add(a.id);
      first.choice = choice;
    }
  }
  const terminal = tasks.length > 0 && tasks.every((t) => ['done', 'cancelled', 'blocked'].includes(t.status));
  const coordFinishes = events.filter(
    (x) => (x.e.type === 'turn_finished' || x.e.type === 'turn_failed') && x.e.thread_id === coordThread,
  );
  if (terminal && !doneAt) doneAt = Math.max(...tasks.map((t) => t.updated_at_ms));
  if (doneAt && coordFinishes.some((x) => x.at > doneAt + 500)) break;
  // 任务受阻（如员工超步数）时主机只写一条系统消息、不叫回协调员：等 90 秒没动静就收尾
  if (doneAt && Date.now() - doneAt > 90_000) { say('（任务结项后 90 秒协调员没有再回复）\n'); break; }
  // 协调员没派活就直接回了
  if (tasks.length === 0 && coordFinishes.length > 0 && Date.now() - t0 > 60_000) break;
}
const t1 = Date.now();
const tasks = (await request({ type: 'list_tasks', limit: 50 })).filter((t) => t.created_at_ms >= t0 - 1000);
const spend1 = await request({ type: 'spend_today' });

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
if (cards.length) {
  say('## 卡片\n');
  for (const c of cards)
    say(`- ${c.a.question}（选项：${c.a.options.map((o, i) => `${i}. ${o.label}`).join('；')}；推荐 ${c.a.recommended}）→ ${c.choice !== undefined ? `90 秒后按推荐选了 ${c.choice}` : '没选'}`);
  say();
}
say(`## 花费和用时\n\n用时 ${((t1 - t0) / 1000).toFixed(0)} 秒。\n\n开始前：\n\n\`\`\`json\n${JSON.stringify(spend0, null, 1)}\n\`\`\`\n\n结束后：\n\n\`\`\`json\n${JSON.stringify(spend1, null, 1)}\n\`\`\``);
ws.close();
process.exit(0);
