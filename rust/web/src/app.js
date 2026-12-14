// @ts-check
// 最小 Web 控制台：对话、岗位与员工；任务、审批、路由规则三页随后端功能逐步接上。

import { Client } from './client.js';
import { h, formatTime } from './dom.js';
import { renderMarkdown } from './markdown.js';
import { decodeBase64, describe, imageDataUrl, isPreviewImage } from './attachments.js';

/** @typedef {import('./types/Role').Role} Role */
/** @typedef {import('./types/Agent').Agent} Agent */
/** @typedef {import('./types/Message').Message} Message */
/** @typedef {import('./types/Attachment').Attachment} Attachment */
/** @typedef {import('./types/AttachmentData').AttachmentData} AttachmentData */
/** @typedef {import('./types/ThreadSummary').ThreadSummary} ThreadSummary */
/** @typedef {import('./types/SearchHit').SearchHit} SearchHit */
/** @typedef {import('./types/RuntimeEvent').RuntimeEvent} RuntimeEvent */
/** @typedef {import('./types/RouterSpec').RouterSpec} RouterSpec */
/** @typedef {import('./types/Rule').Rule} Rule */
/** @typedef {import('./types/RulesView').RulesView} RulesView */
/** @typedef {import('./types/RuleDraft').RuleDraft} RuleDraft */
/** @typedef {import('./types/Decision').Decision} Decision */
/** @typedef {import('./types/SendResult').SendResult} SendResult */
/** @typedef {import('./types/Task').Task} Task */
/** @typedef {import('./types/TaskStatus').TaskStatus} TaskStatus */
/** @typedef {import('./types/Approval').Approval} Approval */
/** @typedef {import('./types/SpendToday').SpendToday} SpendToday */
/** @typedef {import('./types/ScheduleView').ScheduleView} ScheduleView */
/** @typedef {import('./types/MemoryView').MemoryView} MemoryView */
/** @typedef {import('./types/MemoryLayer').MemoryLayer} MemoryLayer */
/** @typedef {import('./types/ReportInfo').ReportInfo} ReportInfo */
/** @typedef {import('./types/ReportText').ReportText} ReportText */
/** @typedef {import('./types/DeviceInfo').DeviceInfo} DeviceInfo */
/** @typedef {import('./types/NewPairing').NewPairing} NewPairing */
/** @typedef {import('./types/WhoAmI').WhoAmI} WhoAmI */
/** @typedef {import('./types/Scope').Scope} Scope */
/** @typedef {import('./types/Alert').Alert} Alert */
/** @typedef {import('./types/NotifySettings').NotifySettings} NotifySettings */
/** @typedef {import('./types/NotifyLevel').NotifyLevel} NotifyLevel */
/** @typedef {import('./types/Claimed').Claimed} Claimed */
/** @typedef {import('./types/NodeInfo').NodeInfo} NodeInfo */
/** @typedef {import('./types/NodeInvite').NodeInvite} NodeInvite */
/** @typedef {import('./types/HostStatus').HostStatus} HostStatus */
/** @typedef {import('./types/NodeReply').NodeReply} NodeReply */

/** 人能选的任务状态。等验收（pending_approval）只由主机设置，不在这里（D-41）。 */
/** @type {Record<Exclude<TaskStatus, 'pending_approval'>, string>} */
const STATUS_TEXT = { open: '待开始', in_progress: '进行中', blocked: '受阻', done: '已完成', cancelled: '已取消' };

/** 员工下拉框里“自动分派”的取值。 */
const AUTO = '__auto';

const TOKEN_KEY = 'ip.token';
const NAME_KEY = 'ip.name';

/** 读写浏览器存储；隐私模式下可能抛错，失败就当没有。 */
const store = {
  /** @param {string} k */
  get(k) {
    try {
      return localStorage.getItem(k);
    } catch {
      return null;
    }
  },
  /** @param {string} k @param {string} v */
  set(k, v) {
    try {
      localStorage.setItem(k, v);
    } catch {
      /* 忽略 */
    }
  },
};

// 地址栏里的 ?token= 记下后从地址栏去掉，避免令牌留在历史记录里。
const params = new URLSearchParams(location.search);
if (params.get('token')) {
  store.set(TOKEN_KEY, params.get('token') ?? '');
  history.replaceState(null, '', location.pathname + location.hash);
}

/** 主机地址：就是打开控制台的这个地址。 */
const hostUrl = location.origin;
const token = store.get(TOKEN_KEY);
const wsUrl = `${hostUrl.startsWith('https:') ? 'wss' : 'ws'}://${new URL(hostUrl).host}/ws${token ? `?token=${encodeURIComponent(token)}` : ''}`;
const client = new Client(wsUrl);

const state = {
  /** @type {Role[]} */ roles: [],
  /** @type {Agent[]} */ agents: [],
  /** @type {ThreadSummary[]} */ threads: [],
  /** @type {string | null} */ threadId: null,
  /** @type {Message[]} */ messages: [],
  /** 正在生成的文字，按员工 id。 @type {Map<string, string>} */ drafts: new Map(),
  /** 每个对话最近一次和哪个员工说话。 @type {Map<string, string>} */ threadAgent: new Map(),
  /** @type {string} */ agentForNew: '',
  /** 窄屏上对话页显示列表还是对话本身；宽屏两栏都显示，不看这个值。 @type {'list' | 'thread'} */ chatPane: 'list',
  /** @type {SearchHit[] | null} */ searchHits: null,
  /** @type {Map<string, string>} 对话最近一轮的状态说明 */ turnNote: new Map(),
  /** @type {RulesView | null} */ rules: null,
  /** @type {RuleDraft[]} */ ruleDrafts: [],
  /** 正在编辑的规则副本；null 表示只读。 @type {{ spec: RouterSpec, acceptedDraft: string | null, error: string | null } | null} */ ruleEdit: null,
  /** @type {Task[]} */ tasks: [],
  /** @type {Approval[]} */ approvals: [],
  /** @type {{ text: string, decision: Decision } | null} */ routeTry: null,
  /** 今天的模型费用。 @type {SpendToday | null} */ spend: null,
  /** @type {ScheduleView[]} */ schedules: [],
  /** “记忆”页正在看的岗位。 @type {string | null} */ memoryRole: null,
  /** @type {MemoryView | null} */ memory: null,
  /** 关掉了记忆的对话。 @type {string[]} */ memoryOff: [],
  /** 员工写的报告，新改的在前。 @type {ReportInfo[]} */ reports: [],
  /** 这个连接是哪台设备。 @type {WhoAmI | null} */ whoami: null,
  /** 这台设备的通知设置；旧服务没有时为空。 @type {NotifySettings | null} */ notify: null,
  /** 这个浏览器的推送：null 是主机不支持（旧服务）。 @type {'unsupported' | 'off' | 'on' | null} */ push: null,
  /** 配对过的设备（只有共用令牌看得到）。 @type {DeviceInfo[]} */ devices: [],
  /** 刚生成、还没用掉的配对码。 @type {NewPairing | null} */ pairing: null,
  /** 连的是总控时的节点列表，总控自己（local）排第一；单台主机为空（D-68）。 @type {NodeInfo[]} */ nodes: [],
  /** 刚生成的节点加入码，只显示这一次。 @type {NodeInvite | null} */ nodeInvite: null,
  /**
   * 节点页的“全部节点”一览（D-68 第 3 步）：每个节点等审批、卡住的任务、今天花的钱，点“刷新”才重拉。
   * @type {{ at_ms: number, rows: NodeOverviewRow[] } | null}
   */ nodeOverview: null,
  /** 一览正在拉。 */ nodeOverviewLoading: false,
};

// short 是窄屏底部导航栏上的短名字。admin 的页只有“管理”权限才显示（backlog F-8）。
const PAGES = [
  { id: 'inbox', title: '待办', short: '待办' },
  { id: 'chat', title: '对话', short: '对话' },
  { id: 'roles', title: '岗位与员工', short: '岗位' },
  { id: 'tasks', title: '任务', short: '任务' },
  { id: 'approvals', title: '审批', short: '审批' },
  { id: 'router', title: '路由规则', short: '路由', admin: true },
  { id: 'memory', title: '记忆', short: '记忆', admin: true },
  { id: 'devices', title: '设备与通知', short: '设备' },
  { id: 'nodes', title: '节点', short: '节点', hub: true },
];

/** 这个连接有没有“管理”权限。共用令牌是“管理”；旧服务没有 who_am_i，也按“管理”算。 */
function isAdmin() {
  return (state.whoami?.scope ?? 'admin') === 'admin';
}

function visiblePages() {
  return PAGES.filter((p) => (!p.admin || isAdmin()) && (!p.hub || state.nodes.length > 0));
}

/**
 * 地址栏：`#/<页>/...` 是总控自己（或单台主机），`#/n/<节点>/<页>/...` 是总控上的另一个节点（D-68）。
 * @returns {{ node: string | null, path: string[] }}
 */
function route() {
  const parts = location.hash.replace(/^#\/?/, '').split('/');
  if (parts[0] === 'n' && parts[1]) {
    const node = decodeURIComponent(parts[1]);
    return { node: node === 'local' ? null : node, path: parts.slice(2) };
  }
  return { node: null, path: parts };
}

/** 本节点（或指定节点）某一页的地址。 @param {string} pageId @param {string | null} [node] */
function link(pageId, node = client.node) {
  return node ? `#/n/${encodeURIComponent(node)}/${pageId}` : `#/${pageId}`;
}

const root = /** @type {HTMLElement} */ (document.getElementById('app'));

/** 窄屏（手机）。和 style.css 里的断点一致。 */
const narrow = window.matchMedia('(max-width: 720px)');

/** 当前页。地址栏没指定时，手机上先看待办（backlog F-5），宽屏先看对话。 */
function page() {
  const id = route().path[0];
  if (visiblePages().some((p) => p.id === id)) return id;
  return narrow.matches ? 'inbox' : 'chat';
}

/** @param {string} id */
function agentName(id) {
  return state.agents.find((a) => a.id === id)?.name ?? id;
}

function render() {
  const current = page();
  root.replaceChildren(renderHeader(current), h('main', null, renderPage(current)));
  if (current === 'chat') scrollMessages();
}

/** @param {string} current */
function renderHeader(current) {
  return (
    h(
      'header.top',
      null,
      // 名字包一层：窗口不够宽时只留图标，导航不用换行（style.css）。
      h('div.brand', null, h('span', null, 'intelligent-position')),
      h(
        'nav',
        null,
        ...visiblePages().map((p) => {
          const pending =
            p.id === 'approvals' ? state.approvals.filter((a) => a.state.state === 'pending').length : p.id === 'inbox' ? inboxCount() : 0;
          return h(
            'a' + (p.id === current ? '.active' : ''),
            { href: p.hub ? `#/${p.id}` : link(p.id) },
            h('span.long', null, p.title),
            h('span.short', null, p.short),
            pending ? h('span.badge', null, pending) : null,
          );
        }),
      ),
      client.outdated
        ? h('button.ghost.danger', { onclick: () => location.reload(), title: '服务端的协议版本和这个页面不同' }, '服务已更新，点此刷新')
        : h('div.status.' + client.status, { title: '与服务的连接' }, { open: '已连接', connecting: '连接中', closed: '已断开' }[client.status]),
      nodeSwitch(current),
      h('button.ghost', { onclick: askToken, title: '设置访问令牌' }, '令牌'),
    )
  );
}

/** @param {string} id */
function renderPage(id) {
  switch (id) {
    case 'inbox':
      return renderInbox();
    case 'roles':
      return renderRoles();
    case 'tasks':
      return renderTasks();
    case 'approvals':
      return renderApprovals();
    case 'router':
      return renderRouter();
    case 'memory':
      return renderMemory();
    case 'devices':
      return renderDevices();
    case 'nodes':
      return renderNodes();
    default:
      return renderChat();
  }
}

/** @param {string} title @param {string} text */
function placeholder(title, text) {
  return h('section.placeholder', null, h('h2', null, title), h('p', null, text), h('p.muted', null, '这一页还在开发中。'));
}

// ---------- 岗位与员工 ----------

/**
 * 提示词缓存命中率：命中缓存的输入 token 占全部输入 token 的比例。
 * 输入太短（低于服务商的最小可缓存长度）的调用也算在分母里。
 * @param {import('./types/Usage').Usage | undefined} u
 */
function cacheHit(u) {
  if (!u || !u.prompt_tokens) return '还没有调用';
  const rate = Math.round((100 * u.cached_tokens) / u.prompt_tokens);
  return `${rate}%（输入 ${u.prompt_tokens.toLocaleString('en-US')} token，其中命中 ${u.cached_tokens.toLocaleString('en-US')}）`;
}

/** 全部岗位加自动分派合计的缓存命中率，放在费用那一行后面。 @param {SpendToday} spend */
function cacheSummary(spend) {
  let input = spend.routing_tokens.prompt_tokens;
  let cached = spend.routing_tokens.cached_tokens;
  for (const u of Object.values(spend.tokens)) {
    input += u?.prompt_tokens ?? 0;
    cached += u?.cached_tokens ?? 0;
  }
  return input ? `提示词缓存命中 ${Math.round((100 * cached) / input)}%。` : '';
}

function renderRoles() {
  if (!state.roles.length) return h('section.placeholder', null, h('p.muted', null, '还没有岗位。在 ip.yaml 的 roles 里定义。'));
  const spend = state.spend;
  return h(
    'section.roles',
    null,
    spend &&
      h(
        'p.muted.spend',
        null,
        `今天（UTC ${spend.date}）模型费用合计 ${usd(Object.values(spend.roles).reduce((a, b) => a + (b ?? 0), 0) + spend.routing_usd)}`,
        spend.routing_usd > 0 ? `，其中自动分派 ${usd(spend.routing_usd)}` : '',
        '。没在端点 prices 里登记价格的模型不计费。',
        cacheSummary(spend),
      ),
    ...state.roles.map((role) => {
      const agents = state.agents.filter((a) => a.role === role.id);
      const spent = spend?.roles[role.id] ?? 0;
      const limit = role.budget_per_day_usd;
      const over = limit !== null && spent >= limit;
      return h(
        'article.card',
        null,
        h('h3', null, role.name ?? role.id, h('span.muted.mono', null, ` ${role.id}`)),
        h('p', null, role.description),
        h(
          'dl',
          null,
          h('dt', null, '模型'),
          h('dd.mono', null, role.model.default + (role.model.escalate ? ` → ${role.model.escalate}` : '')),
          h('dt', null, '今日费用'),
          h(
            over ? 'dd.over' : 'dd',
            null,
            limit === null ? usd(spent) : `${usd(spent)} / $${limit}`,
            over ? '（已用满，UTC 0 点后恢复）' : '',
          ),
          h('dt', null, '今日缓存命中'),
          h('dd', null, cacheHit(spend?.tokens[role.id])),
        ),
        h(
          'div.agents',
          null,
          agents.length ? null : h('span.muted', null, '这个岗位还没有员工'),
          ...agents.map((a) =>
            h('button', { onclick: () => startChat(a.id) }, `和 ${a.name} 对话`),
          ),
        ),
        roleReports(agents),
      );
    }),
  );
}

/** 岗位卡片里这个岗位员工最近的报告，先列 5 份，其余收起来。 @param {Agent[]} agents */
function roleReports(agents) {
  const ids = new Set(agents.map((a) => a.id));
  const list = state.reports.filter((r) => ids.has(r.agent_id));
  if (!list.length) return null;
  const many = agents.length > 1;
  /** @param {ReportInfo} r */
  const item = (r) => reportItem(r, many);
  const rest = list.slice(5);
  return h(
    'div.reports',
    null,
    h('div.muted.small', null, '最近的报告'),
    h('ul.report-list', null, ...list.slice(0, 5).map(item)),
    rest.length ? h('details', null, h('summary.muted.small', null, `还有 ${rest.length} 份`), h('ul.report-list', null, ...rest.map(item))) : null,
  );
}

/** 报告列表里的一行：文件名（点开看）、谁写的、什么时候改的。 @param {ReportInfo} r @param {boolean} showAgent */
function reportItem(r, showAgent) {
  return h(
    'li',
    null,
    h('button.link.report-link', { type: 'button', onclick: () => openReport(r.path, r.agent_id) }, r.path.replace(/^reports\//, '')),
    h('span.muted.small', null, ` ${showAgent ? `${agentName(r.agent_id)} · ` : ''}${formatTime(r.modified_ms)}`),
  );
}

/** @param {number} n 美元 */
function usd(n) {
  return n > 0 && n < 0.01 ? `$${n.toFixed(4)}` : `$${n.toFixed(2)}`;
}

/** @param {string} agentId */
function startChat(agentId) {
  state.threadId = null;
  state.messages = [];
  state.agentForNew = agentId;
  state.chatPane = 'thread';
  composerEl = null;
  location.hash = link('chat');
  render();
}

/**
 * 按 id 替换或插入。
 * @template {{ id: string }} T
 * @param {T[]} list
 * @param {T} item
 */
function upsert(list, item) {
  const i = list.findIndex((x) => x.id === item.id);
  if (i >= 0) list[i] = item;
  else list.unshift(item);
}

/** 只重绘顶栏（对话页正在输入时不打断）。 */
function renderHeaderOnly() {
  const header = root.querySelector('header.top');
  if (header) header.replaceWith(renderHeader(page()));
  else render();
}

// ---------- 待办（backlog F-5） ----------

/** “最近完成”看多久以内的。 */
const RECENT_MS = 7 * 24 * 3600 * 1000;
/** “最近完成”的任务和报告各列几条。 */
const RECENT_MAX = 10;

/** 等人处理的事：待决定的审批卡片（含员工提问）和受阻的任务。导航栏上的角标用它。 */
function inboxCount() {
  return state.approvals.filter((a) => a.state.state === 'pending').length + state.tasks.filter((t) => t.status === 'blocked').length;
}

function renderInbox() {
  const pending = state.approvals.filter((a) => a.state.state === 'pending');
  const questions = pending.filter((a) => a.subject.kind === 'agent_question');
  const decisions = pending.filter((a) => a.subject.kind !== 'agent_question');
  const blocked = state.tasks.filter((t) => t.status === 'blocked');
  const since = Date.now() - RECENT_MS;
  const done = state.tasks.filter((t) => t.status === 'done' && t.updated_at_ms >= since).slice(0, RECENT_MAX);
  const reports = state.reports.filter((r) => r.modified_ms >= since).slice(0, RECENT_MAX);
  return h(
    'section.inbox',
    null,
    pending.length || blocked.length ? null : h('p.inbox-empty', null, '没有等你处理的事。'),
    questions.length ? h('h2', null, `员工在问你（${questions.length}）`) : null,
    ...questions.map(approvalCard),
    decisions.length ? h('h2', null, `等你决定（${decisions.length}）`) : null,
    ...decisions.map(approvalCard),
    blocked.length ? h('h2', null, `受阻的任务（${blocked.length}）`) : null,
    blocked.length ? h('div.card', null, taskTable(blocked)) : null,
    h('h2', null, '最近 7 天'),
    h('div.card', null, h('h3', null, '完成的任务'), done.length ? h('ul.done-list', null, ...done.map(doneItem)) : h('p.muted', null, '没有。')),
    h(
      'div.card',
      null,
      h('h3', null, '新报告'),
      reports.length ? h('ul.report-list', null, ...reports.map((r) => reportItem(r, true))) : h('p.muted', null, '没有。'),
    ),
  );
}

/** 最近完成的一项任务：标题、谁做的、什么时候，结果收起来。 @param {Task} t */
function doneItem(t) {
  return h(
    'li',
    null,
    h('div', null, t.title),
    h('div.muted.small', null, `${t.assignee ? agentName(t.assignee) : (t.role ?? '—')} · ${formatTime(t.updated_at_ms)}`, ...threadLinks(t)),
    t.result
      ? h(
          'details.task-result',
          null,
          h('summary.muted.small', null, '结果'),
          renderMarkdown(t.result, { onReport: (p) => openReport(p, t.assignee) }),
        )
      : null,
  );
}

// ---------- 任务 ----------

function renderTasks() {
  const title = /** @type {HTMLInputElement} */ (h('input', { placeholder: '新任务标题，例如：写 10 月 CPI 点评' }));
  const desc = /** @type {HTMLTextAreaElement} */ (h('textarea', { placeholder: '说明（可选）', rows: 2 }));
  const who = /** @type {HTMLSelectElement} */ (
    h(
      'select',
      null,
      h('option', { value: '' }, '暂不指定负责人'),
      ...state.agents.map((a) => h('option', { value: a.id }, `${a.name}（${a.role}）`)),
    )
  );
  const due = /** @type {HTMLInputElement} */ (h('input', { type: 'date' }));
  const create = async () => {
    if (!title.value.trim()) return title.focus();
    try {
      await client.request({
        type: 'create_task',
        title: title.value,
        description: desc.value || undefined,
        assignee: who.value || undefined,
        due_ms: due.value ? new Date(`${due.value}T23:59:59`).getTime() : undefined,
        author: store.get(NAME_KEY) ?? undefined,
      });
    } catch (e) {
      alert(`新建失败：${/** @type {Error} */ (e).message}`);
    }
  };
  const open = state.tasks.filter((t) => t.status !== 'done' && t.status !== 'cancelled');
  const closed = state.tasks.filter((t) => t.status === 'done' || t.status === 'cancelled');
  return h(
    'section.tasks',
    null,
    h('div.card', null, h('h3', null, '新任务'), title, desc, h('div.row', null, who, due, h('button.primary', { onclick: create }, '新建'))),
    h('div.card', null, h('h3', null, `未完成（${open.length}）`), open.length ? taskTable(open) : h('p.muted', null, '没有未完成的任务。')),
    closed.length ? h('div.card', null, h('h3', null, `已结束（${closed.length}）`), taskTable(closed)) : null,
    state.schedules.length ? h('div.card', null, h('h3', null, `定时任务（${state.schedules.length}）`), scheduleTable()) : null,
  );
}

function scheduleTable() {
  /** @param {string} id */
  const runNow = async (id) => {
    try {
      const r = /** @type {SendResult} */ (await client.request({ type: 'run_schedule', schedule_id: id }));
      state.schedules = await client.request({ type: 'list_schedules' });
      render();
      if (confirm('已发出。打开这段对话？')) openThread(r.message.thread_id);
    } catch (e) {
      alert(`运行失败：${/** @type {Error} */ (e).message}`);
    }
  };
  return h(
    'table',
    null,
    h(
      'thead',
      null,
      h('tr', null, h('th', null, '定时任务'), h('th', null, '时间'), h('th', null, '发给'), h('th', null, '上次运行'), h('th', null, '')),
    ),
    h(
      'tbody',
      null,
      ...state.schedules.map(({ spec, next_run_ms, last_run }) => {
        const to = spec.to ? roleName(spec.to.role) + (spec.to.agent ? ` · ${agentName(spec.to.agent)}` : '') : '按路由规则';
        const last = last_run;
        return h(
          'tr',
          null,
          h('td', null, h('div', null, spec.description || spec.id), h('div.muted', null, spec.text)),
          h(
            'td',
            { 'data-label': '时间' },
            h('div.mono', null, `${spec.cron}（UTC${spec.utc_offset}）`),
            h('div.muted', null, spec.enabled ? (next_run_ms ? `下次 ${formatTime(next_run_ms)}` : '不会再运行') : '已停用'),
          ),
          h('td', { 'data-label': '发给' }, to),
          h(
            'td',
            { 'data-label': '上次运行' },
            last
              ? h(
                  last.ok ? 'div' : 'div.error',
                  null,
                  `${formatTime(last.at_ms)} ${last.ok ? '' : '失败：'}${last.detail}`,
                  ...(last.thread_id
                    ? [' · ', h('a', { href: link('chat'), onclick: () => openThread(/** @type {string} */ (last.thread_id)) }, '对话')]
                    : []),
                )
              : h('span.muted', null, '还没运行过'),
          ),
          h('td', null, h('button', { onclick: () => runNow(spec.id) }, '立即运行')),
        );
      }),
    ),
  );
}

/**
 * 任务的执行对话和派活对话链接。
 * @param {Task} t
 */
function threadLinks(t) {
  /** @type {(Node | string)[]} */
  const out = [];
  for (const [id, label] of /** @type {[string | null, string][]} */ ([
    [t.thread_id, '执行对话'],
    [t.origin_thread_id, '派活对话'],
  ])) {
    if (!id) continue;
    out.push(' · ', h('a', { href: link('chat'), onclick: () => openThread(id) }, label));
  }
  return out;
}

/** @param {Task[]} tasks */
function taskTable(tasks) {
  return h(
    'table',
    null,
    h('thead', null, h('tr', null, h('th', null, '任务'), h('th', null, '负责人'), h('th', null, '截止'), h('th', null, '状态'))),
    h(
      'tbody',
      null,
      ...tasks.map((t) =>
        h(
          'tr',
          null,
          h(
            'td',
            null,
            h('div', null, t.title),
            t.description ? h('div.muted', null, t.description) : null,
            h(
              'div.muted.small',
              null,
              `由 ${t.created_by.kind === 'human' ? t.created_by.name : t.created_by.kind === 'agent' ? agentName(t.created_by.agent_id) : '系统'} 创建`,
              ...threadLinks(t),
            ),
            t.result
              ? h('div.task-result', null, h('span.muted', null, '结果'), renderMarkdown(t.result, { onReport: (p) => openReport(p, t.assignee) }))
              : null,
          ),
          // data-label：手机上表格竖排、没有表头时，格子前面标上这是什么（style.css）。
          h('td', { 'data-label': '负责人' }, t.assignee ? agentName(t.assignee) : t.role ?? '—'),
          h('td', { 'data-label': '截止' }, t.due_ms ? formatTime(t.due_ms) : '—'),
          h(
            'td',
            { 'data-label': '状态' },
            h(
              'select',
              {
                onchange: (/** @type {Event} */ e) =>
                  client
                    .request({
                      type: 'update_task',
                      task_id: t.id,
                      author: store.get(NAME_KEY) ?? undefined,
                      status: /** @type {TaskStatus} */ (/** @type {HTMLSelectElement} */ (e.target).value),
                    })
                    .catch((err) => alert(err.message)),
              },
              // 等验收（D-41）只由主机设置：显示出来但不能选；改成“已完成”或“进行中”等于在验收卡片上通过或打回。
              t.status === 'pending_approval' ? h('option', { value: 'pending_approval', selected: true, disabled: true }, '待验收') : null,
              ...Object.entries(STATUS_TEXT).map(([v, label]) => h('option', { value: v, selected: v === t.status }, label)),
            ),
          ),
        ),
      ),
    ),
  );
}

// ---------- 审批 ----------

function renderApprovals() {
  const pending = state.approvals.filter((a) => a.state.state === 'pending');
  const done = state.approvals.filter((a) => a.state.state !== 'pending');
  return h(
    'section.approvals',
    null,
    h('h2', null, pending.length ? `待你决定（${pending.length}）` : '没有待决定的事'),
    ...pending.map(approvalCard),
    done.length ? h('h2', null, '已决定') : null,
    ...done.map(approvalCard),
  );
}

/** @param {Approval} a */
function approvalCard(a) {
  const st = a.state;
  const choose = async (/** @type {number} */ i) => {
    try {
      await client.request({ type: 'resolve_approval', approval_id: a.id, choice: i, author: store.get(NAME_KEY) ?? undefined });
      // 人工改派可能生成了新的规则草案（规则草案只给“管理”权限看）。
      if (isAdmin()) state.ruleDrafts = await client.request({ type: 'list_rule_drafts' });
      render();
    } catch (e) {
      alert(`操作失败：${/** @type {Error} */ (e).message}`);
    }
  };
  const subject = a.subject;
  return h(
    'article.card.approval' + (st.state === 'pending' ? '' : '.resolved'),
    null,
    h('h3', null, a.question),
    a.reason ? h('p.muted', null, a.reason) : null,
    subject.kind === 'route_message' || subject.kind === 'agent_question'
      ? h(
          'p',
          null,
          subject.kind === 'agent_question' ? `${agentName(subject.agent_id)} 提问 · ` : null,
          h('a', { href: link('chat'), onclick: () => openThread(subject.thread_id) }, '查看对话'),
        )
      : null,
    subject.kind === 'task_completion'
      ? h(
          'p',
          null,
          `${agentName(subject.agent_id)} 交回的任务，等你验收`,
          subject.thread_id ? ' · ' : null,
          subject.thread_id ? h('a', { href: link('chat'), onclick: () => openThread(/** @type {string} */ (subject.thread_id)) }, '查看对话') : null,
        )
      : null,
    h(
      'div.options',
      null,
      ...a.options.map((o, i) => {
        const chosen = st.state === 'resolved' && st.choice === i;
        return h(
          'button' + (a.recommended === i ? '.recommended' : '') + (chosen ? '.chosen' : ''),
          { onclick: st.state === 'pending' ? () => choose(i) : undefined, disabled: st.state !== 'pending', title: o.consequence },
          // 推荐的那一项除了描边再标两个字，不只靠颜色区分。
          h('strong', null, o.label, a.recommended === i ? h('span.tag', null, '推荐') : null),
          h('span.muted', null, o.consequence),
        );
      }),
    ),
    st.state === 'resolved' ? h('p.muted', null, `${st.by} 于 ${formatTime(st.at_ms)} 选了「${a.options[st.choice]?.label ?? st.choice}」`) : null,
    h('p.muted.small', null, `发起于 ${formatTime(a.created_at_ms)}`),
  );
}

// ---------- 路由规则 ----------

function renderRouter() {
  const view = state.rules;
  if (!view) return placeholder('路由规则', '加载中…');
  const spec = view.spec;
  const input = /** @type {HTMLInputElement} */ (h('input', { placeholder: '输入一句话，看看会分给谁', value: state.routeTry?.text ?? '' }));
  const tryIt = async () => {
    const text = input.value.trim();
    if (!text) return;
    /** @type {Decision} */
    const decision = await client.request({ type: 'route', text, author: store.get(NAME_KEY) ?? undefined });
    state.routeTry = { text, decision };
    render();
  };
  input.addEventListener('keydown', (e) => e.key === 'Enter' && tryIt());
  const d = state.routeTry?.decision;
  return h(
    'section.router',
    null,
    h(
      'div.card',
      null,
      h('h3', null, '试一试'),
      h('div.row', null, input, h('button.primary', { onclick: tryIt }, '路由')),
      d &&
        h(
          'p.decision' + (d.kind === 'routed' ? '' : '.ask'),
          null,
          d.kind === 'routed'
            ? `→ ${roleName(d.role)}${d.agent ? `（${agentName(d.agent)}）` : ''}${d.escalate ? '，用升级模型' : ''}。${d.reason}`
            : `→ 交给人决定${d.suggested ? `（推荐 ${roleName(d.suggested)}）` : ''}。${d.reason}`,
        ),
    ),
    state.ruleDrafts.length && !state.ruleEdit ? renderDrafts() : null,
    state.ruleEdit ? ruleEditor() : renderRules(spec, view.from_console),
  );
}

/** @param {string} id */
function roleName(id) {
  return state.roles.find((r) => r.id === id)?.name ?? id;
}

/** @param {Rule['to']} to */
function describeTarget(to) {
  return `→ ${roleName(to.role)}${to.agent ? `（${agentName(to.agent)}）` : ''}${to.escalate ? '，用升级模型' : ''}`;
}

/**
 * @param {RouterSpec} spec
 * @param {boolean} fromConsole
 */
function renderRules(spec, fromConsole) {
  return h(
    'div.card',
    null,
    h(
      'div.card-head',
      null,
      h('h3', null, `规则（${spec.rules.length} 条，按顺序匹配，第一条命中的生效）`),
      h('button', { onclick: () => startEdit(null) }, '编辑'),
    ),
    spec.rules.length ? null : h('p.muted', null, '还没有规则。'),
    h(
      'ol.rules',
      null,
      ...spec.rules.map((r) =>
        h(
          'li',
          null,
          h('div', null, h('strong', null, r.id), r.description ? h('span.muted', null, ` ${r.description}`) : null),
          h('div.mono', null, describeCondition(r)),
          h('div', null, describeTarget(r.to)),
        ),
      ),
    ),
    spec.semantic
      ? h(
          'p',
          null,
          `规则都没命中时：先用 ${spec.semantic.model} 按岗位职责做语义匹配，把握不低于 ${spec.semantic.min_confidence} 就直接分派，否则把它的判断作为推荐交给兜底。`,
        )
      : h('p.muted', null, '没有开启语义匹配。'),
    h('p', null, '兜底：', spec.fallback === 'ask' ? '交给人决定' : `交给 ${roleName(spec.fallback.role)}`),
    h('p.muted', null, fromConsole ? '当前规则是在控制台保存的，重启后仍然生效（优先于 ip.yaml）。' : '当前规则来自 ip.yaml。在这里保存后，以控制台保存的为准。'),
  );
}

function renderDrafts() {
  return h(
    'div.card.drafts',
    null,
    h('h3', null, `规则草案（${state.ruleDrafts.length}）`),
    h('p.muted', null, '你在审批卡片上给消息选岗位时，系统按消息里的关键词起草规则。草案不会自动生效，采纳前可以修改。'),
    ...state.ruleDrafts.map((dr) =>
      h(
        'div.draft',
        null,
        h('div', null, h('strong', null, dr.rule.id), h('span.muted', null, ` ${dr.source}`)),
        h('div.mono', null, describeCondition(dr.rule)),
        h('div', null, describeTarget(dr.rule.to)),
        h(
          'div.row',
          null,
          h('button.primary', { onclick: () => startEdit(dr) }, '采纳（先编辑）'),
          h(
            'button',
            {
              onclick: async () => {
                state.ruleDrafts = await client.request({ type: 'dismiss_rule_draft', draft_id: dr.id });
                render();
              },
            },
            '忽略',
          ),
        ),
      ),
    ),
  );
}

/** @param {RuleDraft | null} draft */
function startEdit(draft) {
  if (!state.rules) return;
  /** @type {RouterSpec} */
  const spec = JSON.parse(JSON.stringify(state.rules.spec));
  if (draft) spec.rules.push(JSON.parse(JSON.stringify(draft.rule)));
  state.ruleEdit = { spec, acceptedDraft: draft?.id ?? null, error: null };
  editorEl = null;
  render();
}

/** 编辑器的节点跨重绘保留，事件推送时不丢正在输入的内容；增删、移动规则时才重建。 @type {HTMLElement | null} */
let editorEl = null;

/** @param {string} v */
function splitList(v) {
  return v
    .split(/[,，、\n]/)
    .map((x) => x.trim())
    .filter(Boolean);
}

function ruleEditor() {
  const edit = state.ruleEdit;
  if (!edit) return null;
  if (editorEl) return editorEl;
  const spec = edit.spec;
  const rebuild = () => {
    editorEl = null;
    render();
  };
  /**
   * @param {string} value
   * @param {(v: string) => void} set
   * @param {string} [placeholder]
   */
  const field = (value, set, placeholder) => {
    const el = /** @type {HTMLInputElement} */ (h('input', { value, placeholder: placeholder ?? '' }));
    el.addEventListener('input', () => set(el.value));
    return el;
  };
  /** @param {Rule} r */
  const roleSelect = (r) => {
    const el = /** @type {HTMLSelectElement} */ (
      h('select', null, ...state.roles.map((ro) => h('option', { value: ro.id, selected: ro.id === r.to.role }, ro.name ?? ro.id)))
    );
    el.addEventListener('change', () => {
      r.to.role = el.value;
      delete r.to.agent;
      rebuild();
    });
    return el;
  };
  /** @param {Rule} r */
  const agentSelect = (r) => {
    const el = /** @type {HTMLSelectElement} */ (
      h(
        'select',
        null,
        h('option', { value: '' }, '最空闲的员工'),
        ...state.agents.filter((a) => a.role === r.to.role).map((a) => h('option', { value: a.id, selected: a.id === r.to.agent }, a.name)),
      )
    );
    el.addEventListener('change', () => {
      if (el.value) r.to.agent = el.value;
      else delete r.to.agent;
    });
    return el;
  };
  /** @param {Rule} r */
  const escalateBox = (r) => {
    const el = /** @type {HTMLInputElement} */ (h('input', { type: 'checkbox', checked: r.to.escalate }));
    el.addEventListener('change', () => (r.to.escalate = el.checked));
    return h('label.check', null, el, ' 用升级模型');
  };
  /** @param {number} i @param {number} delta */
  const move = (i, delta) => {
    const j = i + delta;
    if (j < 0 || j >= spec.rules.length) return;
    [spec.rules[i], spec.rules[j]] = [spec.rules[j], spec.rules[i]];
    rebuild();
  };
  const fallback = /** @type {HTMLSelectElement} */ (
    h(
      'select',
      null,
      h('option', { value: '', selected: spec.fallback === 'ask' }, '交给人决定'),
      ...state.roles.map((ro) =>
        h('option', { value: ro.id, selected: spec.fallback !== 'ask' && spec.fallback.role === ro.id }, `交给 ${ro.name ?? ro.id}`),
      ),
    )
  );
  fallback.addEventListener('change', () => (spec.fallback = fallback.value ? { role: fallback.value } : 'ask'));
  const semanticOn = /** @type {HTMLInputElement} */ (h('input', { type: 'checkbox', checked: !!spec.semantic }));
  semanticOn.addEventListener('change', () => {
    spec.semantic = semanticOn.checked ? { model: state.roles[0]?.model.default ?? '', min_confidence: 0.7 } : undefined;
    if (!spec.semantic) delete spec.semantic;
    rebuild();
  });
  const sem = spec.semantic;
  const confidence = /** @type {HTMLInputElement} */ (
    h('input', { type: 'number', min: '0', max: '1', step: '0.05', value: String(sem?.min_confidence ?? 0.7) })
  );
  confidence.addEventListener('input', () => sem && (sem.min_confidence = Number(confidence.value)));
  const semanticRow = h(
    'div.row',
    null,
    h('label.check', null, semanticOn, ' 规则都没命中时做语义匹配'),
    sem ? h('label', null, '模型 ', field(sem.model, (v) => (sem.model = v.trim()), '端点/模型')) : null,
    sem ? h('label', null, '把握至少 ', confidence) : null,
  );
  const errorEl = h('p.error', null, edit.error ?? '');
  const save = async () => {
    try {
      const saved = await client.request({ type: 'save_rules', spec, accepted_draft: edit.acceptedDraft ?? undefined });
      state.rules = { spec: saved, from_console: true };
      state.ruleDrafts = await client.request({ type: 'list_rule_drafts' });
      state.ruleEdit = null;
      editorEl = null;
      render();
    } catch (e) {
      edit.error = `没有保存：${/** @type {Error} */ (e).message}`;
      errorEl.textContent = edit.error;
    }
  };
  editorEl = h(
    'div.card.rule-editor',
    null,
    h('h3', null, edit.acceptedDraft ? '采纳草案：改好后保存' : '编辑规则'),
    h('p.muted', null, '关键词用逗号或顿号分开，英文不区分大小写。规则按顺序匹配，第一条命中的生效。'),
    ...spec.rules.map((r, i) =>
      h(
        'div.rule-form',
        null,
        h(
          'div.row',
          null,
          field(r.id, (v) => (r.id = v.trim()), '规则名'),
          field(r.description, (v) => (r.description = v), '说明（可选）'),
          h('button', { onclick: () => move(i, -1), disabled: i === 0, title: '上移' }, '↑'),
          h('button', { onclick: () => move(i, 1), disabled: i === spec.rules.length - 1, title: '下移' }, '↓'),
          h('button.danger', { onclick: () => (spec.rules.splice(i, 1), rebuild()) }, '删除'),
        ),
        h(
          'div.grid',
          null,
          h('label', null, '含任一', field(r.when.any.join('、'), (v) => (r.when.any = splitList(v)))),
          h('label', null, '全部含', field(r.when.all.join('、'), (v) => (r.when.all = splitList(v)))),
          h('label', null, '不含', field(r.when.none.join('、'), (v) => (r.when.none = splitList(v)))),
          h('label', null, '正则', field(r.when.regex ?? '', (v) => (v.trim() ? (r.when.regex = v) : delete r.when.regex))),
          h('label', null, '发送人', field(r.when.from.join('、'), (v) => (r.when.from = splitList(v)))),
        ),
        h('div.row', null, '交给', roleSelect(r), agentSelect(r), escalateBox(r)),
      ),
    ),
    h(
      'div.row',
      null,
      h(
        'button',
        {
          onclick: () => {
            const role = state.roles[0]?.id ?? '';
            spec.rules.push({ id: `规则${spec.rules.length + 1}`, description: '', when: { any: [], all: [], none: [], from: [] }, to: { role, escalate: false } });
            rebuild();
          },
        },
        '+ 新规则',
      ),
    ),
    semanticRow,
    h('div.row', null, h('span.muted', null, '兜底：'), fallback),
    errorEl,
    h(
      'div.row',
      null,
      h('button.primary', { onclick: save }, '保存并生效'),
      h(
        'button',
        {
          onclick: () => {
            state.ruleEdit = null;
            editorEl = null;
            render();
          },
        },
        '取消',
      ),
    ),
  );
  return editorEl;
}

/** @param {Rule} r */
function describeCondition(r) {
  const w = r.when;
  /** @type {string[]} */
  const parts = [];
  if (w.any.length) parts.push(`含任一：${w.any.join('、')}`);
  if (w.all.length) parts.push(`全部含：${w.all.join('、')}`);
  if (w.none.length) parts.push(`不含：${w.none.join('、')}`);
  if (w.regex) parts.push(`正则：${w.regex}`);
  if (w.from.length) parts.push(`发送人：${w.from.join('、')}`);
  return parts.join('；');
}

// ---------- 记忆 ----------

/** 记忆页整块缓存：别的事件触发重绘时不丢正在改的文字。数据变了才重建。 @type {HTMLElement | null} */
let memoryEl = null;
/** 正在加载哪个岗位，防止重复请求。 @type {string | null} */
let memoryLoading = null;
/** 加载失败的岗位和原因。失败后不自动重试，免得断线时反复请求。 @type {{ role: string, error: string } | null} */
let memoryFailed = null;

/** @param {string} role */
async function loadMemory(role) {
  if (memoryLoading === role) return;
  memoryLoading = role;
  try {
    const [view, off] = await Promise.all([
      client.request({ type: 'get_memory', role_id: role }),
      client.request({ type: 'list_memory_off_threads' }),
    ]);
    if (state.memoryRole !== role) return;
    state.memory = view;
    state.memoryOff = off;
    memoryFailed = null;
  } catch (e) {
    memoryFailed = { role, error: /** @type {Error} */ (e).message };
  } finally {
    memoryLoading = null;
  }
  memoryEl = null;
  if (page() === 'memory') render();
}

/**
 * 发一个改记忆的请求，用回复里的新视图重画。
 * @param {import('./types/Request').Request} request
 */
async function memoryAction(request) {
  try {
    state.memory = await client.request(request);
    memoryEl = null;
    render();
  } catch (e) {
    alert(`操作失败：${/** @type {Error} */ (e).message}`);
  }
}

/** @param {string} threadId @param {boolean} enabled */
async function setThreadMemory(threadId, enabled) {
  try {
    state.memoryOff = await client.request({ type: 'set_thread_memory', thread_id: threadId, enabled });
    // 关掉时这个对话已提炼的内容被抹掉了，记忆页要重新取。
    state.memory = null;
    memoryEl = null;
    render();
  } catch (e) {
    alert(`操作失败：${/** @type {Error} */ (e).message}`);
  }
}

/** @param {string} threadId */
function threadLabel(threadId) {
  return state.threads.find((t) => t.thread_id === threadId)?.preview ?? threadId;
}

function renderMemory() {
  if (!state.roles.length) return h('section.placeholder', null, h('p.muted', null, '还没有岗位。在 ip.yaml 的 roles 里定义。'));
  if (!state.memoryRole || !state.roles.some((r) => r.id === state.memoryRole)) state.memoryRole = state.roles[0].id;
  const role = state.memoryRole;
  if (state.memory?.role_id !== role) {
    if (memoryFailed?.role === role) {
      return h(
        'section.placeholder',
        null,
        h('h2', null, '记忆'),
        h('p.error', null, `加载失败：${memoryFailed.error}`),
        h('button', { onclick: () => ((memoryFailed = null), render()) }, '重试'),
      );
    }
    loadMemory(role);
    return h('section.placeholder', null, h('h2', null, '记忆'), h('p.muted', null, '加载中…'));
  }
  memoryEl ??= buildMemory(state.memory);
  return memoryEl;
}

/** @param {MemoryView} view */
function buildMemory(view) {
  const role = view.role_id;
  const picker = h(
    'select',
    {
      onchange: (/** @type {Event} */ e) => {
        state.memoryRole = /** @type {HTMLSelectElement} */ (e.target).value;
        state.memory = null;
        memoryEl = null;
        render();
      },
    },
    ...state.roles.map((r) => h('option', { value: r.id, selected: r.id === role }, `${r.name ?? r.id}（${r.id}）`)),
  );

  /** @param {MemoryLayer} layer @param {string} title @param {string} hint @param {import('./types/MemoryText').MemoryText | null} current */
  const editor = (layer, title, hint, current) => {
    const area = /** @type {HTMLTextAreaElement} */ (h('textarea', { rows: layer === 'notes' ? 5 : 12, value: current?.text ?? '' }));
    return h(
      'div.card',
      null,
      h('h3', null, title),
      h('p.muted', null, hint),
      area,
      h(
        'div.row',
        null,
        h('button.primary', { onclick: () => memoryAction({ type: 'save_memory_text', role_id: role, layer, text: area.value }) }, '保存'),
        h('span.muted.small', null, current ? `上次改动 ${formatTime(current.updated_ms)}` : '还没有内容'),
      ),
    );
  };

  const off = state.memoryOff;
  return h(
    'section.memory',
    null,
    h('div.row', null, h('label', null, '岗位 ', picker), h('button', { onclick: () => loadMemory(role) }, '刷新')),
    view.enabled
      ? h('p.muted', null, '这个岗位开了记忆：闲置下来的对话会被提炼，再合并成岗位记忆摘要，放进这个岗位每位员工的提示词。')
      : h(
          'p.notice',
          null,
          '这个岗位没开记忆（ip.yaml 的 memory.enabled 和 memory.roles）。决策者笔记照常生效；岗位记忆摘要不进提示词，对话也不会被提炼。',
        ),
    editor('notes', '决策者笔记', '你写给这个岗位的话，每位员工每轮都会带上。只有人能改。', view.notes),
    editor(
      'summary',
      '岗位记忆摘要',
      view.summary_from_threads
        ? `这一版基于 ${view.summary_from_threads} 份对话记忆。你可以直接改，下次合并会在你改过的基础上接着改。清空后下次合并会从对话记忆重新生成，想彻底清掉请用页面底部的“清空”。`
        : '还没有合并过，或是人手写的一版。你可以直接改，下次合并会在这一版的基础上接着改。',
      view.summary,
    ),
    h(
      'div.card',
      null,
      h('h3', null, `人要求的更正（${view.corrections.length}）`),
      h('p.muted', null, '有人在对话里明确说“记住……”“以后别……”“忘掉……”时，员工记在这里，下次合并时生效。'),
      view.corrections.length
        ? h(
            'table',
            null,
            h('tbody', null, ...view.corrections.map((n) =>
              h(
                'tr',
                null,
                h('td', null, n.text, h('div.muted', null, `${formatTime(n.created_ms)} · ${n.applied_ms ? '已合并进摘要' : '等下次合并'}`)),
                h(
                  'td.actions',
                  null,
                  n.thread_id ? h('a', { href: link('chat'), onclick: () => openThread(/** @type {string} */ (n.thread_id)) }, '看对话') : null,
                  h('button.danger', { onclick: () => memoryAction({ type: 'delete_memory_note', role_id: role, note_id: n.note_id }) }, '删除'),
                ),
              ),
            )),
          )
        : h('p.muted', null, '没有。'),
    ),
    h(
      'div.card',
      null,
      h('h3', null, `各对话的记忆（${view.threads.length}）`),
      h('p.muted', null, '每个对话提炼出的一段。抹掉以后，下次合并会把摘要里只来自它的内容拿掉；这个对话有新消息后会重新提炼，不想让它再进记忆请同时关掉它的记忆。'),
      view.threads.length
        ? h(
            'table',
            null,
            h('tbody', null, ...view.threads.map((t) =>
              h(
                'tr',
                null,
                h(
                  'td',
                  null,
                  h('strong', null, t.title ?? '（没有标题）'),
                  h('div.memory-text', null, t.summary),
                  h(
                    'div.muted',
                    null,
                    `提炼于 ${formatTime(t.generated_ms)} · 被员工读过 ${t.usage_count} 次${t.last_usage_ms ? `，最近 ${formatTime(t.last_usage_ms)}` : ''}`,
                  ),
                ),
                h(
                  'td.actions',
                  null,
                  h('a', { href: link('chat'), onclick: () => openThread(t.thread_id) }, '看对话'),
                  h('button.danger', { onclick: () => memoryAction({ type: 'forget_thread_memory', role_id: role, thread_id: t.thread_id }) }, '抹掉'),
                  off.includes(t.thread_id) ? null : h('button', { onclick: () => setThreadMemory(t.thread_id, false) }, '抹掉并关掉记忆'),
                ),
              ),
            )),
          )
        : h('p.muted', null, '还没有。'),
    ),
    h(
      'div.card',
      null,
      h('h3', null, `关掉了记忆的对话（${off.length}）`),
      h('p.muted', null, '这些对话不会被提炼，员工也不能在里面记更正。对所有岗位生效。在对话页顶部可以关掉或重新打开。'),
      ...off.map((id) =>
        h(
          'div.row',
          null,
          h('a', { href: link('chat'), onclick: () => openThread(id) }, threadLabel(id)),
          h('button', { onclick: () => setThreadMemory(id, true) }, '重新打开'),
        ),
      ),
    ),
    h(
      'div.card',
      null,
      h('h3', null, '清空这个岗位的记忆'),
      h('p.muted', null, '岗位记忆摘要、各对话的记忆、人要求的更正都清掉，不能恢复。决策者笔记不动。之后的对话照常提炼，记忆从头积累。'),
      h(
        'button.danger',
        {
          onclick: () => {
            if (confirm(`清空「${roleName(role)}」的全部记忆？不能恢复。`)) memoryAction({ type: 'clear_memory', role_id: role });
          },
        },
        '清空',
      ),
    ),
  );
}

// ---------- 对话 ----------

function renderChat() {
  return h('section.chat.pane-' + state.chatPane, null, renderSidebar(), renderThread());
}

/** 搜索框和输入框跨重绘保留，事件推送重绘时不丢正在输入的内容。 @type {HTMLElement | null} */
let searchEl = null;
/** @type {HTMLElement | null} */
let composerEl = null;
/** @type {string | null | undefined} */
let composerFor = undefined;

function renderSidebar() {
  searchEl ??= h('input', {
    type: 'search',
    placeholder: '搜索全部消息',
    onkeydown: (/** @type {KeyboardEvent} */ e) => {
      if (e.key === 'Enter') runSearch(/** @type {HTMLInputElement} */ (e.target).value);
      if (e.key === 'Escape') {
        state.searchHits = null;
        render();
      }
    },
  });
  return h('aside', null, searchEl, renderList());
}

function renderList() {
  const list = state.searchHits
    ? h(
        'div.list',
        null,
        h('div.list-head', null, `找到 ${state.searchHits.length} 条`, h('button.link', { onclick: () => ((state.searchHits = null), render()) }, '清除')),
        ...state.searchHits.map((hit) =>
          h(
            'button.item',
            { onclick: () => openThread(hit.thread_id) },
            h('div.preview', null, hit.text),
            h('div.meta', null, formatTime(hit.at_ms)),
          ),
        ),
      )
    : h(
        'div.list',
        null,
        h('button.item.new' + (state.threadId === null ? '.active' : ''), { onclick: () => startChat(state.agentForNew) }, '+ 新对话'),
        ...state.threads.map((t) =>
          h(
            'button.item' + (t.thread_id === state.threadId ? '.active' : ''),
            { onclick: () => openThread(t.thread_id) },
            h('div.preview', null, t.preview ?? '（无文字）'),
            h('div.meta', null, `${formatTime(t.last_at_ms)} · ${t.message_count} 条`),
          ),
        ),
      );
  list.id = 'thread-list';
  return list;
}

function renderThread() {
  const msgs = h('div.messages', { id: 'messages' }, ...messageNodes());
  if (!composerEl || composerFor !== state.threadId) {
    composerEl = renderComposer();
    composerFor = state.threadId;
  }
  return h('div.thread', null, threadHead(), threadMemoryBar(), msgs, composerEl);
}

/** 窄屏上对话顶部的返回栏（宽屏用 CSS 隐藏）。 */
function threadHead() {
  const agent = currentAgent();
  const title = state.threadId ? agentName(state.threadAgent.get(state.threadId) ?? agent) : '新对话';
  return h(
    'div.thread-head',
    null,
    h('button.link', { onclick: () => ((state.chatPane = 'list'), render()), 'aria-label': '返回对话列表' }, '‹ 对话列表'),
    h('span', null, title),
  );
}

/** 对话页顶部的一行：这个对话进不进岗位记忆。 */
function threadMemoryBar() {
  const id = state.threadId;
  if (!id) return null;
  const off = state.memoryOff.includes(id);
  return h(
    'div.thread-memory',
    null,
    off ? '这个对话不进岗位记忆。' : '岗位开了记忆时，这个对话闲置后会被提炼进岗位记忆。',
    // 开关记忆要“管理”权限。
    isAdmin() ? h('button.link', { onclick: () => setThreadMemory(id, off) }, off ? '重新打开' : '不让它进记忆') : null,
  );
}

/** @returns {HTMLElement[]} */
function messageNodes() {
  /** @type {HTMLElement[]} */
  const msgs = [];
  if (!state.threadId && !state.messages.length) {
    msgs.push(h('div.empty', null, state.agents.length ? '选一位员工，开始新对话。' : '没有数字员工。在 ip.yaml 的 agents 里添加。'));
  }
  for (const m of state.messages) msgs.push(renderMessage(m));
  for (const [id, text] of state.drafts) {
    if (state.threadId && state.threadAgent.get(state.threadId) !== id) continue;
    msgs.push(
      h(
        'div.msg.agent.draft',
        null,
        h('div.who', null, agentName(id), h('span.muted', null, ' 正在输入…')),
        h('div.text.md-text', null, renderMarkdown(text, { onReport: (p) => openReport(p, id) })),
      ),
    );
  }
  const note = state.threadId ? state.turnNote.get(state.threadId) : undefined;
  if (note) msgs.push(h('div.turn-note', null, note));
  return msgs;
}

function renderComposer() {
  const agentId = currentAgent();

  const input = /** @type {HTMLTextAreaElement} */ (
    h('textarea', { placeholder: 'Enter 发送，Shift+Enter 换行', rows: 3 })
  );
  const select = /** @type {HTMLSelectElement} */ (
    h(
      'select',
      { onchange: (/** @type {Event} */ e) => (state.agentForNew = /** @type {HTMLSelectElement} */ (e.target).value) },
      h('option', { value: AUTO, selected: agentId === AUTO }, '自动分派（按路由规则）'),
      ...state.agents.map((a) => h('option', { value: a.id, selected: a.id === agentId }, `${a.name}（${a.role}）`)),
    )
  );
  const send = async () => {
    const text = input.value.trim();
    if (!text || !select.value) return;
    input.value = '';
    try {
      /** @type {SendResult} */
      const res = await client.request({
        type: 'send',
        agent_id: select.value === AUTO ? undefined : select.value,
        thread_id: state.threadId ?? undefined,
        text,
        author: store.get(NAME_KEY) ?? undefined,
      });
      const m = res.message;
      if (res.agent_id) {
        state.threadAgent.set(m.thread_id, res.agent_id);
        // 自动分派后，这个对话后续默认继续找同一位员工。
        select.value = res.agent_id;
      }
      if (res.decision?.kind === 'routed' && res.agent_id) {
        state.turnNote.set(m.thread_id, `自动分派给 ${agentName(res.agent_id)}。${res.decision.reason}`);
      } else if (res.approval_id) {
        state.turnNote.set(m.thread_id, '路由拿不准，已在“审批”页发起决策卡片，选定岗位后员工会接着处理。');
      }
      if (!state.threadId) {
        state.threadId = m.thread_id;
        composerFor = m.thread_id;
        if (!state.messages.some((x) => x.id === m.id)) state.messages.push(m);
        render();
      }
    } catch (e) {
      input.value = text;
      alert(`发送失败：${/** @type {Error} */ (e).message}`);
    }
  };
  input.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && !e.shiftKey && !e.isComposing) {
      e.preventDefault();
      send();
    }
  });
  return h('div.composer', null, select, input, h('button.primary', { onclick: send }, '发送'));
}

/** 只更新消息区和对话列表，不动输入框。 */
function updateChat() {
  const msgs = document.getElementById('messages');
  const list = document.getElementById('thread-list');
  if (page() !== 'chat' || !msgs || !list) return render();
  const atBottom = msgs.scrollHeight - msgs.scrollTop - msgs.clientHeight < 40;
  msgs.replaceChildren(...messageNodes());
  list.replaceWith(renderList());
  if (atBottom) scrollMessages();
}

function currentAgent() {
  if (state.threadId) {
    const a = state.threadAgent.get(state.threadId);
    if (a) return a;
  }
  return state.agentForNew || state.agents[0]?.id || '';
}

/**
 * 渲染过的消息按 id 缓存：消息写进存储后不再变，流式输出时每来一段文字就重绘整个消息区，
 * 不缓存的话每次都要把整段对话的 Markdown 重新解析一遍。
 * @type {Map<string, HTMLElement>}
 */
const messageCache = new Map();

/** @param {Message} m */
function renderMessage(m) {
  const who =
    m.author.kind === 'human' ? m.author.name : m.author.kind === 'agent' ? agentName(m.author.agent_id) : '系统';
  // 员工名单晚于消息加载时显示名会变，所以名字也算进缓存的键。
  const key = `${m.id}\u0000${who}`;
  const hit = messageCache.get(key);
  if (hit) return hit;
  if (messageCache.size > 2000) messageCache.clear();
  const el = buildMessage(m, who);
  messageCache.set(key, el);
  return el;
}

/** @param {Message} m @param {string} who */
function buildMessage(m, who) {
  const cls = m.author.kind === 'human' ? '.human' : m.author.kind === 'agent' ? '.agent' : '.system';
  const head = h('div.who', null, who, h('span.muted', null, ` ${formatTime(m.at_ms)}`));
  const hint = m.author.kind === 'agent' ? m.author.agent_id : null;
  switch (m.body.kind) {
    case 'text':
      // 人写的消息照原样显示；员工和系统的消息按 Markdown 渲染（backlog F-3），里面提到的报告可以点开（F-4）。
      // 人随消息发的附件（D-51）列在下面。
      if (m.author.kind === 'human')
        return h('div.msg' + cls, null, head, h('div.text', null, m.body.text), renderAttachments(m.body.attachments));
      return h(
        'div.msg' + cls,
        null,
        head,
        h('div.text.md-text', null, renderMarkdown(m.body.text, { onReport: (p) => openReport(p, hint) })),
        renderAttachments(m.body.attachments),
      );
    case 'tool_call':
      return h(
        'details.tool',
        null,
        h('summary', null, `调用工具 ${m.body.name}`),
        h('pre', null, typeof m.body.input === 'string' ? m.body.input : JSON.stringify(m.body.input, null, 2)),
      );
    case 'tool_result':
      return h(
        'details.tool' + (m.body.ok ? '' : '.failed'),
        null,
        h('summary', null, m.body.ok ? '工具结果' : '工具失败'),
        h('pre', null, m.body.output),
      );
    case 'summary':
      return h(
        'details.tool.summary',
        null,
        h('summary', null, '较早的对话已压缩成摘要'),
        h('div.text', null, m.body.text),
      );
  }
}

/**
 * 消息下面的附件（D-51）：文件名、类型、大小。内容不随历史下发，点了才经 `read_attachment` 取：
 * 图片能预览，所有附件都能下载。
 * @param {Attachment[] | undefined} list
 */
function renderAttachments(list) {
  if (!list || list.length === 0) return null;
  return h('div.attachments', null, ...list.map(attachmentChip));
}

/** 知道已经删掉了的附件（D-61）：收到 `attachment_deleted`、或者读的时候主机说删了。 */
const deletedAttachments = new Set();

/** 删掉了的附件只留名字（D-61）。 @param {Attachment} a */
function deletedChip(a) {
  return h('div.attachment.deleted', { 'data-attachment-id': a.id }, h('span.attachment-name', null, `📎 ${a.name} · 附件已删除`));
}

/** 页面上这个附件都换成“已删除”（消息节点有缓存，就地换掉）。 @param {string} id */
function markAttachmentDeleted(id) {
  deletedAttachments.add(id);
  for (const el of document.querySelectorAll('.attachment[data-attachment-id]')) {
    if (el.getAttribute('data-attachment-id') !== id || el.classList.contains('deleted')) continue;
    const name = el.getAttribute('data-attachment-name') ?? '';
    el.replaceWith(deletedChip({ id, name, mime: '', bytes: 0 }));
  }
}

/** @param {Attachment} a */
function attachmentChip(a) {
  if (deletedAttachments.has(a.id)) return deletedChip(a);
  const status = h('span.muted.small', null);
  const preview = h('div.attachment-preview', null);
  /** @param {string} label @param {(r: AttachmentData) => void} use */
  const action = (label, use) => {
    const btn = /** @type {HTMLButtonElement} */ (h('button.ghost.small', { type: 'button' }, label));
    btn.addEventListener('click', async () => {
      btn.disabled = true;
      status.textContent = '正在读取…';
      try {
        /** @type {AttachmentData} */
        const r = await client.request({ type: 'read_attachment', attachment_id: a.id });
        use(r);
        status.textContent = '';
      } catch (err) {
        const text = err instanceof Error ? err.message : String(err);
        if (text.includes('已删除')) return markAttachmentDeleted(a.id);
        status.textContent = text;
      } finally {
        btn.disabled = false;
      }
    });
    return btn;
  };
  const buttons = [];
  if (isPreviewImage(a.mime)) {
    const show = action('预览', (r) => {
      const url = imageDataUrl(r.attachment.mime, r.data_base64);
      if (url) preview.replaceChildren(h('img', { src: url, alt: a.name }));
      show.remove();
    });
    buttons.push(show);
  }
  buttons.push(action('下载', (r) => downloadAttachment(r.attachment.name, r.data_base64)));
  // 管理权限能删（D-61）：主机上只留说明，员工工作目录里的副本也删掉。
  if (isAdmin()) {
    const del = /** @type {HTMLButtonElement} */ (h('button.ghost.small.danger', { type: 'button' }, '删除'));
    del.addEventListener('click', async () => {
      if (!confirm(`删掉「${a.name}」？主机上的内容和转出来的文字都会清掉，员工工作目录里的副本也删掉，消息里只留文件名。删了找不回来。`)) return;
      del.disabled = true;
      try {
        await client.request({ type: 'delete_attachment', attachment_id: a.id });
        markAttachmentDeleted(a.id);
      } catch (err) {
        status.textContent = err instanceof Error ? err.message : String(err);
        del.disabled = false;
      }
    });
    buttons.push(del);
  }
  return h(
    'div.attachment',
    { 'data-attachment-id': a.id, 'data-attachment-name': a.name },
    h('span.attachment-name', null, '📎 ', describe(a)),
    ...buttons,
    status,
    preview,
  );
}

/**
 * 存成文件。一律当二进制交给浏览器（不按原类型），免得 HTML 之类的被当页面打开。
 * @param {string} name @param {string} b64
 */
function downloadAttachment(name, b64) {
  const url = URL.createObjectURL(new Blob([decodeBase64(b64)], { type: 'application/octet-stream' }));
  const link = /** @type {HTMLAnchorElement} */ (h('a', { href: url }));
  link.download = name;
  document.body.append(link);
  link.click();
  // 等浏览器开始下载以后再收回临时地址。
  setTimeout(() => {
    link.remove();
    URL.revokeObjectURL(url);
  }, 10_000);
}

function scrollMessages() {
  const el = document.getElementById('messages');
  if (el) el.scrollTop = el.scrollHeight;
}

/** @param {string} threadId */
async function openThread(threadId) {
  state.threadId = threadId;
  state.chatPane = 'thread';
  state.messages = [];
  render();
  await loadThread();
}

async function loadThread() {
  const id = state.threadId;
  if (!id) return;
  /** @type {Message[]} */
  const messages = await client.request({ type: 'history', thread_id: id, limit: 200 });
  if (state.threadId !== id) return;
  state.messages = messages;
  const lastAgent = [...messages].reverse().find((m) => m.author.kind === 'agent');
  if (lastAgent && lastAgent.author.kind === 'agent' && state.threadAgent.get(id) !== lastAgent.author.agent_id) {
    state.threadAgent.set(id, lastAgent.author.agent_id);
    composerEl = null; // 员工下拉框要换成这个对话的员工
  }
  render();
}

/** @param {string} query */
async function runSearch(query) {
  if (!query.trim()) return;
  state.searchHits = await client.request({ type: 'search', query, limit: 50 });
  render();
}

let threadsTimer = 0;
let spendTimer = 0;
/** 一轮结束后刷新今天的费用（合并短时间内的多次）。 */
function refreshSpendSoon() {
  clearTimeout(spendTimer);
  spendTimer = window.setTimeout(async () => {
    state.spend = await client.request({ type: 'spend_today' });
    if (page() === 'roles') render();
  }, 500);
}

function refreshThreadsSoon() {
  clearTimeout(threadsTimer);
  threadsTimer = window.setTimeout(async () => {
    state.threads = await client.request({ type: 'list_threads', limit: 100 });
    if (page() === 'chat') updateChat();
  }, 300);
}

/** @param {RuntimeEvent} e */
function onEvent(e) {
  switch (e.type) {
    case 'delta': {
      if (e.thread_id !== state.threadId) return;
      state.drafts.set(e.agent_id, (state.drafts.get(e.agent_id) ?? '') + e.text);
      break;
    }
    case 'message': {
      const m = e.message;
      if (m.thread_id === state.threadId) {
        if (m.author.kind === 'agent') state.drafts.delete(m.author.agent_id);
        if (!state.messages.some((x) => x.id === m.id)) state.messages.push(m);
      }
      refreshThreadsSoon();
      break;
    }
    case 'turn_started':
      state.turnNote.set(e.thread_id, `${agentName(e.agent_id)} 开始处理…`);
      if (e.thread_id !== state.threadId) return;
      break;
    case 'turn_finished': {
      state.drafts.delete(e.agent_id);
      refreshSpendSoon();
      refreshReportsSoon();
      const tokens = e.usage.prompt_tokens + e.usage.completion_tokens;
      const cached = e.usage.prompt_tokens ? Math.round((100 * e.usage.cached_tokens) / e.usage.prompt_tokens) : 0;
      state.turnNote.set(
        e.thread_id,
        `${agentName(e.agent_id)} 完成：${e.steps} 步，${(e.elapsed_ms / 1000).toFixed(1)} 秒，${tokens} tokens（缓存命中 ${cached}%）${e.cost_usd > 0 ? `，约 $${e.cost_usd.toFixed(4)}` : ''}`,
      );
      if (e.thread_id !== state.threadId) return;
      break;
    }
    case 'turn_failed':
      state.drafts.delete(e.agent_id);
      refreshSpendSoon();
      state.turnNote.set(e.thread_id, `${agentName(e.agent_id)} 这轮失败：${e.error}`);
      if (e.thread_id !== state.threadId) return;
      break;
    case 'task_changed':
      upsert(state.tasks, e.task);
      state.tasks.sort((a, b) => b.updated_at_ms - a.updated_at_ms);
      // 待办的角标在顶栏，对话页也要更新。
      if (page() !== 'chat') return render();
      return renderHeaderOnly();
    case 'approval_changed':
      upsert(state.approvals, e.approval);
      state.approvals.sort((a, b) => b.created_at_ms - a.created_at_ms);
      // 角标在顶栏，所有页面都要更新。
      if (page() !== 'chat') return render();
      return renderHeaderOnly();
    case 'org_changed':
      // 在线改了组织（D-42）：换上新的岗位和员工。
      state.roles = e.roles;
      state.agents = e.agents;
      return render();
    case 'attachment_deleted':
      // 管理设备删掉了一个附件（D-61）：消息里换成“已删除”。
      return markAttachmentDeleted(e.attachment_id);
  }
  if (page() === 'chat') updateChat();
}

// ---------- 设备（backlog F-7） ----------

let pairingTimer = 0;

async function loadWhoAmI() {
  try {
    state.whoami = await client.request({ type: 'who_am_i' });
  } catch {
    /* 旧服务没有这个请求 */
    state.whoami = null;
  }
}

async function loadDevices() {
  try {
    state.devices = isAdmin() ? await client.request({ type: 'list_devices' }) : [];
  } catch {
    /* 旧服务没有这个请求 */
  }
}

const SCOPE_TEXT = /** @type {Record<Scope, string>} */ ({ daily: '日常', admin: '管理' });

function renderDevices() {
  const me = state.whoami;
  if (!me) return h('section.placeholder', null, h('p.muted', null, '正在读取…'));
  const mine = me.device
    ? h(
        'div.card',
        null,
        h('h3', null, `这台设备：${me.device.name}`),
        h('p', null, `${formatTime(me.device.paired_at_ms)} 配对，权限“${SCOPE_TEXT[me.scope]}”。用这台设备发的消息、做的审批都署这个名字。`),
        me.scope === 'admin'
          ? null
          : h('p.muted', null, '“日常”权限能对话、审批、处理任务、看报告；路由规则、定时任务、记忆和设备管理要“管理”权限，请用共用令牌或有“管理”权限的设备在这一页给。改了权限后刷新一下页面。'),
      )
    : null;
  if (me.scope !== 'admin') return h('section.devices', null, mine, notifyCard());
  const name = /** @type {HTMLInputElement} */ (h('input', { placeholder: '设备名，例如：张三的手机', maxlength: 40 }));
  const create = async () => {
    if (!name.value.trim()) return name.focus();
    try {
      state.pairing = await client.request({ type: 'create_pairing', name: name.value, link_base: hostUrl });
      watchPairing();
      render();
    } catch (e) {
      alert(`生成配对码失败：${/** @type {Error} */ (e).message}`);
    }
  };
  return h(
    'section.devices',
    null,
    mine,
    notifyCard(),
    state.pairing ? pairingCard(state.pairing) : h('div.card', null, h('h3', null, '添加设备'), h('div.row', null, name, h('button.primary', { onclick: create }, '生成配对码'))),
    h(
      'div.card',
      null,
      h('h3', null, `配对过的设备（${state.devices.length}）`),
      state.devices.length ? deviceTable() : h('p.muted', null, '还没有。'),
      h(
        'p.muted.small',
        null,
        '新配对的设备是“日常”权限：对话、审批、处理任务、看报告。“管理”另外能改路由规则、定时任务、记忆，管理设备。',
        '手机要能访问这台主机：用公网 HTTPS 或 Tailscale，见部署文档。',
      ),
    ),
  );
}

/** @param {NewPairing} p */
function pairingCard(p) {
  return h(
    'div.card.pairing',
    null,
    h('h3', null, `给「${p.name}」配对`),
    h('div.pair-code', null, p.code),
    h('p.muted', null, `${new Date(Number(p.expires_ms)).toLocaleTimeString('zh-CN')} 前有效，只能用一次。在那台设备上打开控制台，点“令牌”输入这 6 位数字；或者用相机扫下面的二维码。`),
    p.qr ? qrCanvas(p.qr) : null,
    p.link ? h('p.mono.muted', null, p.link) : null,
    h('button', { onclick: () => endPairing() }, '完成'),
  );
}

/** 把二维码画到画布上：黑块白底，四周留 4 格白边，深色主题下也能扫。 @param {string[]} rows */
function qrCanvas(rows) {
  const cell = 6;
  const quiet = 4;
  const n = rows.length + quiet * 2;
  const canvas = /** @type {HTMLCanvasElement} */ (h('canvas.qr', { width: n * cell, height: n * cell, 'aria-label': '配对二维码' }));
  const ctx = canvas.getContext('2d');
  if (!ctx) return canvas;
  ctx.fillStyle = '#ffffff';
  ctx.fillRect(0, 0, n * cell, n * cell);
  ctx.fillStyle = '#000000';
  rows.forEach((row, y) => {
    for (let x = 0; x < row.length; x++) if (row[x] === '1') ctx.fillRect((x + quiet) * cell, (y + quiet) * cell, cell, cell);
  });
  return canvas;
}

/** 配对码有效期间每 3 秒看一次设备列表，那台设备配上了就收起配对码。 */
function watchPairing() {
  clearInterval(pairingTimer);
  const before = new Set(state.devices.map((d) => d.id));
  pairingTimer = window.setInterval(async () => {
    const p = state.pairing;
    if (!p || Date.now() > Number(p.expires_ms)) return endPairing();
    await loadDevices();
    if (state.devices.some((d) => !before.has(d.id))) return endPairing();
    if (page() === 'devices') render();
  }, 3000);
}

function endPairing() {
  clearInterval(pairingTimer);
  state.pairing = null;
  loadDevices().then(() => page() === 'devices' && render());
}

function deviceTable() {
  return h(
    'table',
    null,
    h('thead', null, h('tr', null, h('th', null, '设备'), h('th', null, '权限'), h('th', null, '状态'), h('th', null, '配对时间'), h('th', null, ''))),
    h(
      'tbody',
      null,
      ...state.devices.map((d) =>
        h(
          'tr',
          null,
          h('td', null, d.name, d.id === state.whoami?.device?.id ? h('span.muted', null, '（这台）') : null),
          h('td', { 'data-label': '权限' }, scopeSelect(d)),
          h('td', { 'data-label': '状态' }, d.online ? h('span.online', null, '在线') : h('span.muted', null, `最后在线 ${formatTime(Number(d.last_seen_ms))}`)),
          h('td', { 'data-label': '配对时间' }, formatTime(Number(d.paired_at_ms))),
          h(
            'td.actions',
            null,
            h('button.link', { onclick: () => renameDevice(d) }, '改名'),
            h('button.link.danger', { onclick: () => revokeDevice(d) }, '吊销'),
          ),
        ),
      ),
    ),
  );
}

/** @param {DeviceInfo} d */
function scopeSelect(d) {
  const select = /** @type {HTMLSelectElement} */ (
    h(
      'select',
      { 'aria-label': `「${d.name}」的权限` },
      ...Object.entries(SCOPE_TEXT).map(([value, text]) => h('option', { value, selected: value === d.scope }, text)),
    )
  );
  select.onchange = async () => {
    const scope = /** @type {Scope} */ (select.value);
    if (scope === 'admin' && !confirm(`给「${d.name}」“管理”权限？它就能改路由规则、定时任务、记忆，管理所有设备。`)) {
      select.value = d.scope;
      return;
    }
    try {
      state.devices = await client.request({ type: 'set_device_scope', device_id: d.id, scope });
      // 改的是这台自己：权限跟着变。
      if (d.id === state.whoami?.device?.id) await loadWhoAmI();
      render();
    } catch (e) {
      select.value = d.scope;
      alert(`改权限失败：${/** @type {Error} */ (e).message}`);
    }
  };
  return select;
}

/** @param {DeviceInfo} d */
async function renameDevice(d) {
  const name = prompt('新的设备名', d.name);
  if (!name || name.trim() === d.name) return;
  try {
    state.devices = await client.request({ type: 'rename_device', device_id: d.id, name });
    render();
  } catch (e) {
    alert(`改名失败：${/** @type {Error} */ (e).message}`);
  }
}

/** @param {DeviceInfo} d */
async function revokeDevice(d) {
  if (!confirm(`吊销「${d.name}」？它的连接会立即断开，要再用得重新配对。`)) return;
  try {
    state.devices = await client.request({ type: 'revoke_device', device_id: d.id });
    render();
  } catch (e) {
    alert(`吊销失败：${/** @type {Error} */ (e).message}`);
  }
}

// ---------- 节点（多节点第 2 步，docs/ip/multi-node.md 第 7 节） ----------

const NODE_STATE_TEXT = { online: '在线', offline: '离线', incompatible: '版本不兼容' };
/** 状态多久没更新就算旧了（节点 15 秒报一次）。 */
const STATUS_STALE_MS = 60_000;

async function loadNodes() {
  try {
    state.nodes = await client.request({ type: 'list_nodes' });
  } catch {
    /* 旧服务没有这个请求 */
    state.nodes = [];
  }
}

/** 节点的显示名。 @param {string | null} id */
function nodeName(id) {
  const key = id ?? 'local';
  return state.nodes.find((n) => n.id === key)?.name ?? key;
}

/**
 * 换到另一个节点：地址已经改了，请求从此带上它，事件只收它的；这个节点上的东西整个重新拉。
 * @param {string | null} node
 */
function switchNode(node) {
  client.node = node;
  Object.assign(state, {
    roles: [], agents: [], threads: [], threadId: null, messages: [], searchHits: null,
    rules: null, ruleDrafts: [], ruleEdit: null, tasks: [], approvals: [], routeTry: null,
    spend: null, schedules: [], memoryRole: null, memory: null, memoryOff: [], reports: [], agentForNew: '',
  });
  state.drafts.clear();
  state.threadAgent.clear();
  state.turnNote.clear();
  messageCache.clear();
  composerEl = null;
  composerFor = undefined;
  searchEl = null;
  render();
  if (client.status === 'open') loadAll().catch((e) => console.error(e));
}

/** @param {import('./client.js').NodeFrame} f */
function onNodeFrame(f) {
  if (f.type === 'node_changed') {
    const known = state.nodes.findIndex((n) => n.id === f.node.id);
    if (f.removed) {
      if (known >= 0) state.nodes.splice(known, 1);
    } else if (known >= 0) {
      // node_changed 不带状态，留着上一次的。
      state.nodes[known] = { ...f.node, status: f.node.status ?? state.nodes[known].status };
    } else {
      state.nodes.push(f.node);
    }
  } else {
    const n = state.nodes.find((x) => x.id === f.node);
    if (!n) return;
    n.status = f.status;
    // 状态 15 秒一次，只在看节点页时重绘整页。
    if (page() !== 'nodes') return;
  }
  if (page() === 'nodes') render();
  else renderHeaderOnly();
}

/** 顶栏的节点切换：连的是总控、而且不止总控自己时才有。 @param {string} current */
function nodeSwitch(current) {
  if (state.nodes.length < 2) return null;
  const here = client.node ?? 'local';
  const select = /** @type {HTMLSelectElement} */ (
    h(
      'select.node-switch',
      { 'aria-label': '看哪个节点', title: '看哪个节点上的员工、对话和任务' },
      ...state.nodes.map((n) =>
        h('option', { value: n.id, selected: n.id === here }, n.state === 'online' ? n.name : `${n.name}（${NODE_STATE_TEXT[n.state]}）`),
      ),
      // 地址里的节点不在列表里（被吊销了、或者手打错了）：也列出来，免得看上去在别的节点上。
      state.nodes.some((n) => n.id === here) ? null : h('option', { value: here, selected: true }, `${here}（没有这个节点）`),
    )
  );
  select.onchange = () => {
    const target = select.value === 'local' ? null : select.value;
    // 节点页是总控的页，换节点后留在原页；其余页换到那个节点的同一页。
    if (current === 'nodes') switchNode(target);
    else location.hash = link(current, target);
  };
  return select;
}

/** @param {number | undefined} n */
function bytes(n) {
  if (n === undefined) return '';
  const gb = n / 2 ** 30;
  return gb >= 100 ? `${Math.round(gb)} GB` : gb >= 1 ? `${gb.toFixed(1)} GB` : `${Math.round(n / 2 ** 20)} MB`;
}

/** 一项用量：已用 / 总共（百分比），读不到时空着。 @param {number | undefined} used @param {number | undefined} total */
function usage(used, total) {
  if (used === undefined || total === undefined || total <= 0) return '—';
  return `${bytes(used)} / ${bytes(total)}（${Math.round((used / total) * 100)}%）`;
}

/** @param {NodeInfo} n */
function statusCells(n) {
  const s = n.status;
  if (!s || n.state !== 'online') return [h('td', { 'data-label': 'CPU' }, '—'), h('td', { 'data-label': '内存' }, '—'), h('td', { 'data-label': '磁盘' }, '—')];
  const stale = Date.now() - Number(s.at_ms) > STATUS_STALE_MS;
  const tag = stale ? 'td.muted' : 'td';
  const title = `${formatTime(Number(s.at_ms))} 的数${stale ? '，已经有一阵没更新了' : ''}`;
  const cpu = s.cpu_percent === undefined ? '—' : `${s.cpu_percent}%${s.cpus ? `（${s.cpus} 核）` : ''}`;
  return [
    h(tag, { 'data-label': 'CPU', title }, cpu),
    h(tag, { 'data-label': '内存', title }, usage(s.mem_used_bytes, s.mem_total_bytes)),
    h(tag, { 'data-label': '磁盘', title: `${title}；数据目录所在的磁盘` }, usage(s.disk_used_bytes, s.disk_total_bytes)),
  ];
}

/**
 * @typedef {{ node: string, error: string | null, approvals: number | null, open: number | null, blocked: number | null, usd: number | null }} NodeOverviewRow
 */

/** 一份回复里的 data；那个节点没回成功就是 null。 @param {NodeReply[]} replies @param {string} node @returns {any} */
function replyData(replies, node) {
  const r = replies.find((x) => x.node === node);
  return r?.ok ? r.data : null;
}

/** 今天一共花了多少美元：各岗位加上语义分派。 @param {SpendToday} s */
function spendTotal(s) {
  return Object.values(s.roles).reduce((a, b) => a + (b ?? 0), 0) + s.routing_usd;
}

/** 拉“全部节点”一览：三个只读请求各发一次 node:"*"，总控替我们问每个节点。 */
async function loadNodeOverview() {
  if (state.nodeOverviewLoading) return;
  state.nodeOverviewLoading = true;
  if (page() === 'nodes') render();
  try {
    const [approvals, tasks, spend] = await Promise.all([
      client.requestAll({ type: 'list_approvals', pending_only: true, limit: 200 }),
      client.requestAll({ type: 'list_tasks', open_only: true, limit: 500 }),
      client.requestAll({ type: 'spend_today' }),
    ]);
    const all = [...approvals, ...tasks, ...spend];
    const ids = [...new Set(all.map((r) => r.node))];
    state.nodeOverview = {
      at_ms: Date.now(),
      rows: ids.map((node) => {
        /** @type {Approval[] | null} */ const a = replyData(approvals, node);
        /** @type {Task[] | null} */ const t = replyData(tasks, node);
        /** @type {SpendToday | null} */ const sp = replyData(spend, node);
        const failed = all.find((r) => r.node === node && !r.ok);
        return {
          node,
          error: failed ? (failed.error ?? '没有回复') : null,
          approvals: a ? a.length : null,
          open: t ? t.length : null,
          blocked: t ? t.filter((x) => x.status === 'blocked').length : null,
          usd: sp ? spendTotal(sp) : null,
        };
      }),
    };
  } catch (e) {
    // 旧总控不认 node:"*"：一览留空，节点表照常能用。
    console.warn('拉全部节点一览失败', e);
    state.nodeOverview = { at_ms: Date.now(), rows: [] };
  } finally {
    state.nodeOverviewLoading = false;
  }
  if (page() === 'nodes') render();
}

/** 一个数，读不到时是横线。 @param {number | null} n */
function countCell(n) {
  return n === null ? '—' : String(n);
}

/** 节点 id 转成地址和切换用的写法：总控自己是 null。 @param {string} id */
function nodeParam(id) {
  return id === 'local' ? null : id;
}

/** 节点页的“全部节点”一览。第一次打开时自己去拉。 */
function nodeOverviewCard() {
  const o = state.nodeOverview;
  if (!o && !state.nodeOverviewLoading) queueMicrotask(loadNodeOverview);
  const rows = o?.rows ?? [];
  const sum = (/** @type {(r: NodeOverviewRow) => number | null} */ f) => rows.reduce((a, r) => a + (f(r) ?? 0), 0);
  const head = ['节点', '等审批', '没做完的任务', '卡住', '今天花费'];
  return h(
    'div.card',
    null,
    h(
      'div.row',
      null,
      h('h3', null, '全部节点'),
      h('button.ghost', { onclick: loadNodeOverview, disabled: state.nodeOverviewLoading }, state.nodeOverviewLoading ? '正在拉…' : '刷新'),
    ),
    !rows.length
      ? h('p.muted', null, state.nodeOverviewLoading ? '正在问每个节点…' : '还没有数。')
      : h(
          'table.node-overview',
          null,
          h('thead', null, h('tr', null, ...head.map((x) => h('th', null, x)))),
          h(
            'tbody',
            null,
            ...rows.map((r) =>
              h(
                'tr',
                null,
                h(
                  'td',
                  { 'data-label': head[0] },
                  h('a', { href: link('approvals', nodeParam(r.node)) }, nodeName(nodeParam(r.node))),
                  r.error ? h('span.muted.small', null, `（${r.error}）`) : null,
                ),
                h('td', { 'data-label': head[1] }, countCell(r.approvals)),
                h('td', { 'data-label': head[2] }, countCell(r.open)),
                h('td', { 'data-label': head[3] }, countCell(r.blocked)),
                h('td', { 'data-label': head[4] }, r.usd === null ? '—' : `$${r.usd.toFixed(2)}`),
              ),
            ),
            h(
              'tr.total',
              null,
              h('td', { 'data-label': head[0] }, '合计'),
              h('td', { 'data-label': head[1] }, String(sum((r) => r.approvals))),
              h('td', { 'data-label': head[2] }, String(sum((r) => r.open))),
              h('td', { 'data-label': head[3] }, String(sum((r) => r.blocked))),
              h('td', { 'data-label': head[4] }, `$${sum((r) => r.usd).toFixed(2)}`),
            ),
          ),
        ),
    h('p.muted.small', null, o ? `${formatTime(o.at_ms)} 拉的。点节点名去它的审批页；没回成功的节点那一行是横线。` : '总控一次问完每个节点。'),
  );
}

function renderNodes() {
  const admin = isAdmin();
  const name = /** @type {HTMLInputElement} */ (h('input', { placeholder: '节点名，例如：北京一号', maxlength: 40 }));
  const labels = /** @type {HTMLInputElement} */ (h('input', { placeholder: '标签，逗号分开，可不填，例如：region=北京, gpu' }));
  const invite = async () => {
    if (!name.value.trim()) return name.focus();
    try {
      state.nodeInvite = await client.request({ type: 'create_node_invite', name: name.value, labels: splitList(labels.value) });
      render();
    } catch (e) {
      alert(`生成加入码失败：${/** @type {Error} */ (e).message}`);
    }
  };
  return h(
    'section.nodes',
    null,
    h(
      'div.card',
      null,
      h('h3', null, `节点（${state.nodes.length}）`),
      nodeTable(admin),
      h(
        'p.muted.small',
        null,
        '每个节点上的员工、对话、任务和记忆都留在那台主机上；顶栏选一个节点，其余页面看的就是它。',
        'CPU、内存、磁盘约 15 秒更新一次，磁盘是数据目录所在的那块。',
      ),
    ),
    state.nodes.length > 1 ? nodeOverviewCard() : null,
    !admin
      ? null
      : state.nodeInvite
        ? inviteCard(state.nodeInvite)
        : h(
            'div.card',
            null,
            h('h3', null, '加一台主机'),
            h('div.row', null, name, labels, h('button.primary', { onclick: invite }, '生成加入码')),
            h('p.muted.small', null, '在那台主机上运行 ip node join <总控地址> <加入码>。加入码 10 分钟内有效，只能用一次。'),
          ),
  );
}

/** @param {NodeInvite} inv */
function inviteCard(inv) {
  const command = inv.command ?? `ip node join <总控地址> ${inv.code}`;
  return h(
    'div.card.pairing',
    null,
    h('h3', null, `「${inv.name}」的加入码`),
    h('p', null, '在那台主机上运行：'),
    h('pre', null, h('code', null, command)),
    h('p.muted.small', null, `${formatTime(Number(inv.expires_ms))} 前有效，只能用一次。离开这一页就不再显示。`),
    h(
      'div.row',
      null,
      h('button', { onclick: () => navigator.clipboard?.writeText(command) }, '复制命令'),
      h(
        'button.ghost',
        {
          onclick: () => {
            state.nodeInvite = null;
            render();
          },
        },
        '好了',
      ),
    ),
  );
}

/** @param {boolean} admin */
function nodeTable(admin) {
  return h(
    'table',
    null,
    h(
      'thead',
      null,
      h('tr', null, ...['节点', '状态', '主机', '员工', 'CPU', '内存', '磁盘', ''].map((t) => h('th', null, t))),
    ),
    h(
      'tbody',
      null,
      ...state.nodes.map((n) => {
        const here = (client.node ?? 'local') === n.id;
        return h(
          'tr',
          null,
          h(
            'td',
            null,
            h('a', { href: link('chat', n.id === 'local' ? null : n.id), title: '看这个节点' }, n.name),
            n.is_hub ? h('span.muted', null, '（总控）') : null,
            here ? h('span.muted', null, '（正在看）') : null,
            n.labels.length ? h('div.muted.small', null, n.labels.join(' · ')) : null,
          ),
          h(
            'td',
            { 'data-label': '状态' },
            n.state === 'online'
              ? h('span.online', null, '在线')
              : h('span' + (n.state === 'incompatible' ? '.danger' : '.muted'), null, n.state === 'offline' ? `离线，最后在线 ${formatTime(Number(n.last_seen_ms))}` : NODE_STATE_TEXT[n.state]),
          ),
          h('td', { 'data-label': '主机' }, [n.hostname, n.version ? `v${n.version}` : null].filter(Boolean).join(' · ') || '—'),
          h('td', { 'data-label': '员工' }, n.agents ?? '—'),
          ...statusCells(n),
          h(
            'td.actions',
            null,
            ...(admin && !n.is_hub
              ? [
                  h('button.link', { onclick: () => renameNode(n) }, '改名'),
                  h('button.link', { onclick: () => relabelNode(n) }, '标签'),
                  h('button.link.danger', { onclick: () => revokeNode(n) }, '吊销'),
                ]
              : []),
          ),
        );
      }),
    ),
  );
}

/** @param {NodeInfo} n */
async function renameNode(n) {
  const name = prompt('新的节点名', n.name);
  if (!name || name.trim() === n.name) return;
  try {
    state.nodes = await client.request({ type: 'rename_node', node_id: n.id, name });
    render();
  } catch (e) {
    alert(`改名失败：${/** @type {Error} */ (e).message}`);
  }
}

/** @param {NodeInfo} n */
async function relabelNode(n) {
  const text = prompt('标签，逗号分开（清空就是不要标签）', n.labels.join(', '));
  if (text === null) return;
  try {
    state.nodes = await client.request({ type: 'set_node_labels', node_id: n.id, labels: splitList(text) });
    render();
  } catch (e) {
    alert(`改标签失败：${/** @type {Error} */ (e).message}`);
  }
}

/** @param {NodeInfo} n */
async function revokeNode(n) {
  if (!confirm(`吊销「${n.name}」？它的连接会立即断开，节点令牌作废，要再接入得重新生成加入码。那台主机上的员工和数据不受影响。`)) return;
  try {
    state.nodes = await client.request({ type: 'revoke_node', node_id: n.id });
    render();
  } catch (e) {
    alert(`吊销失败：${/** @type {Error} */ (e).message}`);
  }
}

// ---------- 通知（backlog F-9） ----------

/** 没有 Service Worker 时用 new Notification 弹的通知，按标签记着，撤的时候关掉。 @type {Map<string, Notification>} */
const shownAlerts = new Map();

const LEVEL_TEXT = /** @type {Record<NotifyLevel, string>} */ ({ needs_me: '只通知要我处理的', all: '全部', off: '不通知' });

async function loadNotify() {
  try {
    state.notify = await client.request({ type: 'get_notify_settings' });
  } catch {
    /* 旧服务没有这个请求 */
    state.notify = null;
  }
}

/** 页面在前台时界面自己会更新，不弹通知（apps-plan.md 5.2）。 */
function pageInFront() {
  return document.visibilityState === 'visible' && document.hasFocus();
}

/** 服务端已按这台设备的设置筛过；这里只管弹不弹、怎么弹。 @param {Alert} alert */
async function showAlert(alert) {
  // 开了推送时由主机推送、Service Worker 弹，这里再弹就重复了。
  if (state.push === 'on' || pageInFront() || !('Notification' in window) || Notification.permission !== 'granted') return;
  /** @type {NotificationOptions} */
  const options = {
    body: alert.body,
    tag: alert.tag,
    icon: '/assets/icon-192.png',
    data: { thread_id: alert.thread_id ?? null, node: alert.node ?? null },
  };
  try {
    // 手机上的浏览器只认 Service Worker 弹的通知。
    const reg = await navigator.serviceWorker?.getRegistration();
    if (reg) {
      await reg.showNotification(alert.title, options);
      return;
    }
    const n = new Notification(alert.title, options);
    n.onclick = () => {
      window.focus();
      openAlert(alert.thread_id ?? null, alert.node ?? null, alert.tag);
      n.close();
    };
    shownAlerts.get(alert.tag)?.close();
    shownAlerts.set(alert.tag, n);
  } catch (e) {
    console.warn('弹通知失败', e);
  }
}

/** 审批在别处处理过了：撤掉这台设备上同一标签的通知。 @param {string} tag */
async function dismissAlert(tag) {
  shownAlerts.get(tag)?.close();
  shownAlerts.delete(tag);
  try {
    const reg = await navigator.serviceWorker?.getRegistration();
    for (const n of (await reg?.getNotifications({ tag })) ?? []) n.close();
  } catch {
    /* 不支持就算了 */
  }
}

/**
 * 点开通知：有对话去那个对话，没有去待办；总控发的“节点离线”（标签 node:<id>:offline）去节点页。
 * @param {string | null} threadId @param {string | null} node @param {string | null} tag
 */
function openAlert(threadId, node = null, tag = null) {
  if (!threadId && !node && tag?.startsWith('node:') && tag.endsWith(':offline')) {
    location.hash = '#/nodes';
    return;
  }
  if (!threadId) {
    location.hash = link('inbox', node);
    return;
  }
  // 总控转来的节点通知（D-68 第 3 步）：先换到那个节点，再打开对话。
  history.replaceState(null, '', `${location.pathname}${link('chat', node)}`);
  if (node !== client.node) switchNode(node);
  openThread(threadId);
}

/** 地址是 #/chat/<对话 id> 或 #/n/<节点>/chat/<对话 id>（通知点开的新窗口）时打开那个对话，地址改回对话页。 */
function openLinkedThread() {
  const { path } = route();
  const id = path[0] === 'chat' && path.length === 2 ? path[1] : null;
  if (!id) return false;
  history.replaceState(null, '', `${location.pathname}${link('chat')}`);
  openThread(decodeURIComponent(id));
  return true;
}

function nextMorning() {
  const d = new Date();
  d.setHours(8, 0, 0, 0);
  if (d.getTime() <= Date.now()) d.setDate(d.getDate() + 1);
  return d.getTime();
}

function permissionLine() {
  if (!('Notification' in window)) return h('p.muted', null, '这个浏览器不支持系统通知。iPhone 要先“添加到主屏幕”，再从主屏幕打开。');
  if (Notification.permission === 'granted') return h('p', null, '浏览器通知：已允许。');
  if (Notification.permission === 'denied') return h('p.muted', null, '浏览器通知被拒绝了，要在浏览器的网站设置里重新允许。');
  return h('p', null, h('button', { onclick: () => Notification.requestPermission().then(() => render()) }, '允许浏览器通知'));
}

// ---------- 推送（backlog F-10） ----------

/** 要 Service Worker、PushManager 和安全来源（HTTPS 或本机地址）。iPhone 要先添加到主屏幕才有 PushManager。 */
function pushSupported() {
  return 'serviceWorker' in navigator && 'PushManager' in window && window.isSecureContext;
}

/** @param {string} text */
function fromBase64Url(text) {
  const bin = atob(text.replace(/-/g, '+').replace(/_/g, '/') + '='.repeat((4 - (text.length % 4)) % 4));
  return Uint8Array.from(bin, (c) => c.charCodeAt(0));
}

/** @param {ArrayBuffer | null} a @param {Uint8Array} b */
function sameBytes(a, b) {
  if (!a || a.byteLength !== b.length) return false;
  const x = new Uint8Array(a);
  return x.every((v, i) => v === b[i]);
}

/** 把浏览器的订阅登记到主机。 @param {PushSubscription} sub */
function registerPush(sub) {
  const keys = sub.toJSON().keys ?? {};
  return client.request({ type: 'subscribe_push', endpoint: sub.endpoint, p256dh: keys.p256dh ?? '', auth: keys.auth ?? '' });
}

/** 打开控制台时看这个浏览器订阅过没有。订阅过就再登记一次：主机换了密钥时换个新订阅，主机删了订阅时补上。 */
async function checkPush() {
  /** @type {import('./types/VapidKey').VapidKey} */
  let key;
  try {
    key = await client.request({ type: 'push_key' });
  } catch {
    state.push = null; // 旧服务
    return;
  }
  if (!pushSupported()) {
    state.push = 'unsupported';
    return;
  }
  try {
    const reg = await navigator.serviceWorker.getRegistration();
    let sub = await reg?.pushManager.getSubscription();
    if (!reg || !sub || Notification.permission !== 'granted') {
      state.push = 'off';
      return;
    }
    const serverKey = fromBase64Url(key.public_key);
    if (!sameBytes(sub.options.applicationServerKey, serverKey)) {
      await sub.unsubscribe();
      sub = await reg.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: serverKey });
    }
    await registerPush(sub);
    state.push = 'on';
  } catch (e) {
    console.warn('恢复推送订阅失败', e);
    state.push = 'off';
  }
}

async function enablePush() {
  try {
    if ((await Notification.requestPermission()) !== 'granted') {
      render();
      return;
    }
    /** @type {import('./types/VapidKey').VapidKey} */
    const key = await client.request({ type: 'push_key' });
    const reg = await navigator.serviceWorker.ready;
    const sub = await reg.pushManager.subscribe({ userVisibleOnly: true, applicationServerKey: fromBase64Url(key.public_key) });
    try {
      await registerPush(sub);
    } catch (e) {
      // 主机不收（比如推送服务不在白名单里）：浏览器这边也退掉，免得两边对不上。
      await sub.unsubscribe();
      throw e;
    }
    state.push = 'on';
    reportPresence();
  } catch (e) {
    alert(`开启推送失败：${/** @type {Error} */ (e).message}`);
  }
  render();
}

async function disablePush() {
  try {
    const reg = await navigator.serviceWorker.getRegistration();
    const sub = await reg?.pushManager.getSubscription();
    if (sub) {
      await client.request({ type: 'unsubscribe_push', endpoint: sub.endpoint });
      await sub.unsubscribe();
    }
    state.push = 'off';
  } catch (e) {
    alert(`关闭推送失败：${/** @type {Error} */ (e).message}`);
  }
  render();
}

/** 告诉主机页面在不在前台：在前台时主机不给这台设备推送，界面自己会更新（apps-plan.md 5.2）。 */
function reportPresence() {
  if (state.push === null || client.status !== 'open') return;
  client.request({ type: 'presence', active: pageInFront() }).catch(() => {
    /* 报不上就算了，主机 30 秒后当作不在前台 */
  });
}

function pushLine() {
  switch (state.push) {
    case null:
      return null;
    case 'unsupported':
      return h('p.muted', null, '这个浏览器收不到推送：控制台要用 HTTPS 打开；iPhone 要 iOS 16.4 以上，先“添加到主屏幕”，再从主屏幕打开。');
    case 'on':
      return h('div.row', null, h('span', null, '推送：已开启，页面关着也能收到。'), h('button.link', { onclick: disablePush }, '关闭推送'));
    default:
      return h('div.row', null, h('span', null, '推送：没开。'), h('button', { onclick: enablePush }, '开启推送'));
  }
}

function notifyCard() {
  const s = state.notify;
  if (!s) return null;
  /** @param {Partial<NotifySettings>} change */
  const save = async (change) => {
    try {
      state.notify = await client.request({ type: 'set_notify_settings', settings: { ...s, ...change } });
    } catch (e) {
      alert(`保存通知设置失败：${/** @type {Error} */ (e).message}`);
    }
    render();
  };
  const level = /** @type {HTMLSelectElement} */ (
    h('select', { 'aria-label': '通知哪些事' }, ...Object.entries(LEVEL_TEXT).map(([value, text]) => h('option', { value, selected: value === s.level }, text)))
  );
  level.onchange = () => save({ level: /** @type {NotifyLevel} */ (level.value) });
  const preview = /** @type {HTMLInputElement} */ (h('input', { type: 'checkbox', checked: s.preview }));
  preview.onchange = () => save({ preview: preview.checked });
  const now = Date.now();
  const until = s.mute_until_ms;
  const mute =
    until !== null && until > now
      ? [h('span', null, `静音到 ${formatTime(until)}`), h('button.link', { onclick: () => save({ mute_until_ms: null }) }, '取消静音')]
      : [
          h('button.link', { onclick: () => save({ mute_until_ms: now + 60 * 60 * 1000 }) }, '静音 1 小时'),
          h('button.link', { onclick: () => save({ mute_until_ms: nextMorning() }) }, '静音到明早 8 点'),
        ];
  const roles = state.roles.map((r) => {
    const box = /** @type {HTMLInputElement} */ (h('input', { type: 'checkbox', checked: !s.muted_roles.includes(r.id) }));
    box.onchange = () => save({ muted_roles: box.checked ? s.muted_roles.filter((id) => id !== r.id) : [...s.muted_roles, r.id] });
    return h('label.check', null, box, ` ${r.name ?? r.id}`);
  });
  return h(
    'div.card.notify',
    null,
    h('h3', null, state.whoami?.device ? '这台设备的通知' : '通知'),
    permissionLine(),
    pushLine(),
    h('div.row', null, h('span', null, '通知哪些事'), level),
    h('label.check', null, preview, ' 通知里显示内容预览（密钥会打码）'),
    h('div.row', null, ...mute),
    roles.length ? h('div.row', null, h('span', null, '这些岗位的事要通知：'), ...roles) : null,
    h(
      'p.muted.small',
      null,
      '要我处理的：审批卡、员工提问、一轮失败、任务受阻。“全部”另外包括员工回复和任务完成。',
      '页面在前台时不弹；开了推送，页面关着也能收到，不开推送时只有页面开着才弹。',
      state.whoami?.device ? '' : '用共用令牌打开的控制台共用这一份设置。',
    ),
  );
}

// ---------- 配对（backlog F-7） ----------

/** 用 6 位配对码换这台设备的令牌，存好后重新打开控制台。 @param {string} code */
async function pairDevice(code) {
  const status = h('p.muted', null, '正在用配对码换这台设备的令牌…');
  root.replaceChildren(h('section.placeholder', null, h('h2', null, '配对这台设备'), status));
  try {
    const res = await fetch('/pair', { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify({ code }) });
    const body = await res.json().catch(() => ({}));
    if (!res.ok) throw new Error(body.error ?? `配对失败（${res.status}）`);
    const claimed = /** @type {Claimed} */ (body);
    store.set(TOKEN_KEY, claimed.token);
    store.set(NAME_KEY, claimed.device.name);
    history.replaceState(null, '', `${location.pathname}#/inbox`);
    location.reload();
  } catch (e) {
    status.replaceWith(
      h('p.error', null, e instanceof Error ? e.message : String(e)),
      h('p', null, h('a', { href: link('inbox'), onclick: () => setTimeout(() => location.reload()) }, '回到控制台')),
    );
  }
}

// ---------- 报告（backlog F-4） ----------

/** 正在看的报告的遮罩层。 @type {HTMLElement | null} */
let reportEl = null;
/** 打开报告前有焦点的元素，关掉后把焦点还给它。 @type {Element | null} */
let reportFocus = null;
let reportsTimer = 0;

async function refreshReports() {
  try {
    state.reports = await client.request({ type: 'list_reports', limit: 200 });
  } catch {
    /* 读不了就先用旧的 */
  }
}

/** 一轮结束后员工可能写了新报告，刷新列表（合并短时间内的多次）。 */
function refreshReportsSoon() {
  clearTimeout(reportsTimer);
  reportsTimer = window.setTimeout(async () => {
    await refreshReports();
    if (page() === 'roles' || page() === 'inbox') render();
  }, 800);
}

/**
 * 报告是谁写的。先在报告列表里找这个路径，找不到就用 hint（比如写这条消息的员工）。
 * 协调员转述研究员的报告时 hint 是协调员，列表里能找到真正写报告的人。
 * @param {string} path
 * @param {string | null | undefined} hint
 */
function reportOwner(path, hint) {
  const found = state.reports.filter((r) => r.path === path);
  if (hint && found.some((r) => r.agent_id === hint)) return hint;
  return found[0]?.agent_id ?? hint ?? null;
}

/**
 * 在遮罩层里打开一份报告。手机上按返回键也能关掉。
 * @param {string} path 形如 `reports/2026-11-16-cpi.md`
 * @param {string | null} [hint] 可能写了这份报告的员工
 */
async function openReport(path, hint) {
  const nested = reportEl !== null;
  closeReport(true);
  reportFocus = document.activeElement;
  const title = h('div.report-title', null, h('strong', null, path.replace(/^reports\//, '')));
  const body = h('div.report-body', null, h('p.muted', null, '正在读取…'));
  const close = h('button.ghost', { type: 'button', onclick: () => closeReport() }, '关闭');
  const el = h(
    'div.overlay',
    { onclick: (/** @type {Event} */ e) => e.target === el && closeReport() },
    h('div.report-view', { role: 'dialog', 'aria-modal': 'true', 'aria-label': `报告 ${path}` }, h('header', null, title, close), body),
  );
  reportEl = el;
  document.body.append(el);
  document.body.classList.add('report-open');
  if (!nested) history.pushState({ ipReport: true }, '');
  close.focus();
  try {
    if (!state.reports.some((r) => r.path === path)) await refreshReports();
    const agent = reportOwner(path, hint);
    if (!agent) throw new Error(`找不到报告 ${path}`);
    /** @type {ReportText} */
    const r = await client.request({ type: 'read_report', agent_id: agent, path });
    if (reportEl !== el) return;
    title.append(h('div.muted.small', null, `${agentName(agent)} · ${formatTime(r.modified_ms)}`));
    body.replaceChildren(
      ...(r.truncated ? [h('p.notice', null, '报告太长，只显示前 1 MB。')] : []),
      renderMarkdown(r.text, { onReport: (p) => openReport(p, agent) }),
    );
  } catch (err) {
    if (reportEl === el) body.replaceChildren(h('p.error', null, err instanceof Error ? err.message : String(err)));
  }
}

/** @param {boolean} [keepHistory] 返回键触发的、或者马上要打开另一份时，不再退一步历史记录 */
function closeReport(keepHistory = false) {
  if (!reportEl) return;
  reportEl.remove();
  reportEl = null;
  document.body.classList.remove('report-open');
  if (!keepHistory && history.state?.ipReport) history.back();
  if (reportFocus instanceof HTMLElement && reportFocus.isConnected) reportFocus.focus();
  reportFocus = null;
}

document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && reportEl) closeReport();
});
window.addEventListener('popstate', () => {
  if (reportEl) closeReport(true);
});

function askToken() {
  const t = prompt('访问令牌（服务配置了 auth_token_env 时需要），或者 6 位配对码', store.get(TOKEN_KEY) ?? '');
  if (t === null) return;
  if (/^\d{6}$/.test(t.trim())) return pairDevice(t.trim());
  store.set(TOKEN_KEY, t.trim());
  const n = prompt('你的名字（显示在消息上）', store.get(NAME_KEY) ?? '');
  if (n !== null && n.trim()) store.set(NAME_KEY, n.trim());
  location.reload();
}

async function loadAll() {
  // 先知道自己的权限，“日常”设备不发只给“管理”的请求。
  await loadWhoAmI();
  const admin = isAdmin();
  [state.roles, state.agents, state.threads] = await Promise.all([
    client.request({ type: 'list_roles' }),
    client.request({ type: 'list_agents' }),
    client.request({ type: 'list_threads', limit: 100 }),
  ]);
  [state.rules, state.ruleDrafts, state.tasks, state.approvals] = await Promise.all([
    client.request({ type: 'list_rules' }),
    admin ? client.request({ type: 'list_rule_drafts' }) : [],
    client.request({ type: 'list_tasks', limit: 200 }),
    client.request({ type: 'list_approvals', limit: 50 }),
  ]);
  [state.spend, state.schedules, state.memoryOff] = await Promise.all([
    client.request({ type: 'spend_today' }),
    admin ? client.request({ type: 'list_schedules' }) : [],
    client.request({ type: 'list_memory_off_threads' }),
    refreshReports(),
    loadDevices(),
    loadNodes(),
    loadNotify(),
    checkPush(),
  ]);
  reportPresence();
  state.memory = null;
  memoryEl = null;
  memoryFailed = null;
  // 配了路由规则时，新对话默认自动分派。
  if (!state.agentForNew) state.agentForNew = state.rules?.spec.rules.length ? AUTO : (state.agents[0]?.id ?? '');
  composerEl = null;
  if (openLinkedThread()) return;
  await loadThread();
  render();
}

client.onStatus((s) => {
  // 重连时服务端补发了断开期间的事件，界面已经跟上，不用整个重新拉（backlog F-6）。
  if (s === 'open' && !client.resumed) loadAll().catch((e) => console.error(e));
  render();
});
client.onEvent(onEvent);
client.onAlert((a) => void showAlert(a));
// 前台状态一变就报；在前台时每 20 秒再报一次，主机那边 30 秒没收到就当作不在前台（backlog F-10）。
document.addEventListener('visibilitychange', reportPresence);
window.addEventListener('focus', reportPresence);
window.addEventListener('blur', () => setTimeout(reportPresence, 0));
setInterval(() => {
  if (pageInFront()) reportPresence();
}, 20_000);
client.onDismiss((tag) => void dismissAlert(tag));
// 补不上断开期间或跟不上时漏掉的事件：整个重新拉。
client.onLagged(() => {
  loadAll().catch((e) => console.error(e));
});
window.addEventListener('hashchange', () => {
  // 节点页是总控自己的页，地址里不带节点；去那里不换节点。
  const r = route();
  if (r.path[0] !== 'nodes' && r.node !== client.node) return switchNode(r.node);
  if (!openLinkedThread()) render();
});
client.onNode(onNodeFrame);
// 地址栏没指定页面时，窗口跨过窄屏断点要换默认页。
narrow.addEventListener('change', () => {
  const id = route().path[0];
  if (!PAGES.some((p) => p.id === id)) render();
});
// 扫配对二维码打开的地址是 #/pair/<6 位配对码>：先换令牌，不连 /ws。
const pairCode = /^#\/pair\/(\d{6})$/.exec(location.hash)?.[1];
if (pairCode) pairDevice(pairCode);
else {
  client.node = route().node;
  client.connect();
}

// 注册 Service Worker，浏览器才会提供“安装应用”（backlog F-2）。只在 HTTPS 或本机地址上可用，失败不影响控制台。
if ('serviceWorker' in navigator) {
  navigator.serviceWorker.register('/sw.js').catch(() => {
    /* 忽略：比如用 http:// 连非本机地址 */
  });
  // 点了 Service Worker 弹的通知，它把要打开的对话发过来（sw.js 的 notificationclick）。
  navigator.serviceWorker.addEventListener('message', (e) => {
    if (e.data?.type === 'open-alert') openAlert(e.data.thread_id ?? null, e.data.node ?? null, e.data.tag ?? null);
  });
}
if (!pairCode) render();
