// `/ws` 协议里 App 用到的类型：给界面用的样子（整数、默认值、方便的 getter）。
// JSON 的解析交给从 Rust 生成的 `wire.dart`（backlog F-20），这里只从生成的类型转过来，
// 所以 Rust 那边改了字段、重新生成后，这里用到的地方会编不过。
//
// 认不出的事件、帧和消息内容给一个 Unknown，不抛错（生成的类型已经这样做）。协议只有不兼容的改动才升版本号，
// 服务端新加的事件类型不该让旧 App 断线。

import '../l10n/l10n.dart';
import 'wire.dart' as w;

typedef Json = Map<String, dynamic>;

int? _intOrNull(num? v) => v?.toInt();

// ---------- 服务端发来的帧 ----------

sealed class ServerFrame {
  const ServerFrame();

  factory ServerFrame.fromJson(Json j) => switch (w.ServerFrame.fromJson(j)) {
    w.ServerFrameHello f => HelloFrame(
      protocol: f.protocol.toInt(),
      epoch: f.epoch,
      seq: f.seq.toInt(),
      resumed: f.resumed,
    ),
    w.ServerFrameReply f => ReplyFrame(id: f.id, ok: f.ok, data: f.data, error: f.error),
    w.ServerFrameEvent f => EventFrame(seq: f.seq.toInt(), event: RuntimeEvent.fromWire(f.event), node: f.node),
    w.ServerFrameLagged f => LaggedFrame(skipped: f.skipped.toInt()),
    w.ServerFrameAlert f => AlertFrame(Alert.fromWire(f.alert)),
    w.ServerFrameDismiss f => DismissFrame(f.tag),
    // 多节点的帧（m2-spec D-68）只有连总控时才有。
    w.ServerFrameNodeChanged f => NodeChangedFrame(f.node, removed: f.removed),
    w.ServerFrameNodeResync f => NodeResyncFrame(f.node),
    w.ServerFrameNodeStatus f => NodeStatusFrame(f.node, f.status),
    w.ServerFrameUnknown() => UnknownFrame('${j['type']}'),
  };
}

/// 连上后的第一帧（m2-spec D-29）。收到它才算连上。
class HelloFrame extends ServerFrame {
  const HelloFrame({required this.protocol, required this.epoch, required this.seq, required this.resumed});
  final int protocol;
  final String epoch;
  final int seq;

  /// 是否补发了断开期间的事件。为 false 时要重新拉列表。
  final bool resumed;
}

class ReplyFrame extends ServerFrame {
  const ReplyFrame({required this.id, required this.ok, this.data, this.error});
  final Object? id;
  final bool ok;
  final Object? data;
  final String? error;
}

class EventFrame extends ServerFrame {
  const EventFrame({required this.seq, required this.event, this.node});
  final int seq;
  final RuntimeEvent event;

  /// 连的是总控时，总控转来的节点事件带着节点 id；总控自己的、单台主机的没有（m2-spec D-68）。
  final String? node;
}

class LaggedFrame extends ServerFrame {
  const LaggedFrame({required this.skipped});
  final int skipped;
}

class AlertFrame extends ServerFrame {
  const AlertFrame(this.alert);
  final Alert alert;
}

class DismissFrame extends ServerFrame {
  const DismissFrame(this.tag);
  final String tag;
}

/// 节点加入、上下线、改名、改标签、吊销（[removed]）（m2-spec D-68）。
class NodeChangedFrame extends ServerFrame {
  const NodeChangedFrame(this.node, {required this.removed});
  final w.NodeInfo node;
  final bool removed;
}

/// 这个节点的事件断过，要重新拉它的列表。
class NodeResyncFrame extends ServerFrame {
  const NodeResyncFrame(this.node);
  final String node;
}

/// 一个节点的 CPU、内存、磁盘，约 15 秒一次。
class NodeStatusFrame extends ServerFrame {
  const NodeStatusFrame(this.node, this.status);
  final String node;
  final w.HostStatus status;
}

class UnknownFrame extends ServerFrame {
  const UnknownFrame(this.type);
  final String type;
}

// ---------- 运行时事件 ----------

sealed class RuntimeEvent {
  const RuntimeEvent();

  factory RuntimeEvent.fromJson(Json j) => RuntimeEvent.fromWire(w.RuntimeEvent.fromJson(j));

  factory RuntimeEvent.fromWire(w.RuntimeEvent e) => switch (e) {
    w.RuntimeEventTurnStarted e => TurnStarted(e.agentId, e.threadId),
    w.RuntimeEventDelta e => Delta(e.agentId, e.threadId, e.text),
    w.RuntimeEventMessage e => MessageEvent(Message.fromWire(e.message)),
    w.RuntimeEventTurnFinished e => TurnFinished(
      agentId: e.agentId,
      threadId: e.threadId,
      steps: e.steps.toInt(),
      usage: Usage.fromWire(e.usage),
      costUsd: e.costUsd.toDouble(),
      elapsedMs: e.elapsedMs.toInt(),
    ),
    w.RuntimeEventTurnFailed e => TurnFailed(e.agentId, e.threadId, e.error),
    w.RuntimeEventTurnCancelled e => TurnCancelled(e.agentId, e.threadId, e.by, paused: e.paused ?? false),
    w.RuntimeEventAgentPauseChanged e => AgentPauseChanged(e.agentId, e.pausedBy),
    w.RuntimeEventTaskChanged e => TaskChanged(Task.fromWire(e.task)),
    w.RuntimeEventApprovalChanged e => ApprovalChanged(Approval.fromWire(e.approval)),
    w.RuntimeEventOrbitPinsChanged e => OrbitPinsChanged([for (final p in e.pins) PinnedOrbit.fromWire(p)]),
    w.RuntimeEventOrgChanged e => OrgChanged(
      roles: [for (final r in e.roles) Role.fromWire(r)],
      agents: [for (final a in e.agents) Agent.fromWire(a)],
    ),
    w.RuntimeEventAgentImportanceChanged e => AgentImportanceChanged([
      for (final i in e.importance) HostImportance.fromWire(i),
    ]),
    w.RuntimeEventResourceContention e => ContentionChanged(Contention.fromWire(e.contention)),
    w.RuntimeEventSpendChanged e => SpendChanged(SpendToday.fromWire(e.spend)),
    w.RuntimeEventReportsChanged e => ReportsChanged(e.agentId, [for (final r in e.reports) ReportInfo.fromWire(r)]),
    w.RuntimeEventSchedulesChanged() => const SchedulesChanged(),
    w.RuntimeEventAttachmentDeleted e => AttachmentDeleted(e.attachmentId),
    w.RuntimeEventUnknown e => UnknownEvent('${(e.json as Map?)?['type']}'),
  };
}

/// 今天的费用变了（m2-spec D-52）：一轮结束（在结束事件之前）、语义分派之后推，是整张表。
class SpendChanged extends RuntimeEvent {
  const SpendChanged(this.spend);
  final SpendToday spend;
}

/// 一位员工的报告列表变了（m2-spec D-52）：`reports` 是他现在的全部报告。
class ReportsChanged extends RuntimeEvent {
  const ReportsChanged(this.agentId, this.reports);
  final String agentId;
  final List<ReportInfo> reports;
}

/// 定时任务新建、改了、启停、删了或跑了一次（m2-spec D-52），不带内容，各端自己重拉。
class SchedulesChanged extends RuntimeEvent {
  const SchedulesChanged();
}

/// 星图上人固定了轨道的一位员工（m2-spec D-40）。
class PinnedOrbit {
  const PinnedOrbit({required this.agentId, required this.track, required this.pinnedAtMs});

  factory PinnedOrbit.fromJson(Json j) => PinnedOrbit.fromWire(w.OrbitPin.fromJson(j));

  factory PinnedOrbit.fromWire(w.OrbitPin p) =>
      PinnedOrbit(agentId: p.agentId, track: p.orbitTrack.toInt(), pinnedAtMs: p.orbitPinnedAt.toInt());

  final String agentId;

  /// 0 内环、1 中环、2 外环。
  final int track;

  /// 放上这条轨道的时间（Unix 毫秒），满环挤人时排先后。
  final int pinnedAtMs;
}

/// 主机上的星图轨道表改了（别的设备拖了员工，或者这台自己的改动生效了）。`pins` 是整张表。
class OrbitPinsChanged extends RuntimeEvent {
  const OrbitPinsChanged(this.pins);
  final List<PinnedOrbit> pins;
}

/// 人在主机上给一位员工调的重要度（星球大小，m2-spec D-47）。没调过的员工不在表里。
class HostImportance {
  const HostImportance({required this.agentId, required this.importance, required this.updatedAtMs});

  factory HostImportance.fromJson(Json j) => HostImportance.fromWire(w.AgentImportance.fromJson(j));

  factory HostImportance.fromWire(w.AgentImportance i) =>
      HostImportance(agentId: i.agentId, importance: i.importance.toDouble(), updatedAtMs: i.updatedAtMs.toInt());

  final String agentId;

  /// 0.0..1.0。
  final double importance;

  /// 人最后一次调的时间（Unix 毫秒）。
  final int updatedAtMs;
}

/// 主机上的重要度表改了（别的设备调了，或者这台自己的改动生效了）。`importance` 是整张表。
class AgentImportanceChanged extends RuntimeEvent {
  const AgentImportanceChanged(this.importance);
  final List<HostImportance> importance;
}

/// 模型端点满了时的队伍（m2-spec D-47）：先列正在用的，再按放行顺序列排队的；`queue` 为空表示不挤了。
class Contention {
  const Contention({
    required this.kind,
    required this.endpoint,
    required this.capacity,
    required this.occurredAtMs,
    required this.summary,
    required this.queue,
  });

  factory Contention.fromJson(Json j) => Contention.fromWire(w.ResourceContention.fromJson(j));

  factory Contention.fromWire(w.ResourceContention c) => Contention(
    kind: c.kind.wire,
    endpoint: c.endpoint,
    capacity: c.capacity.toInt(),
    occurredAtMs: c.occurredAtMs.toInt(),
    summary: c.summary,
    queue: [
      for (final e in c.queue)
        ContentionSlot(
          agentId: e.agentId,
          rank: e.rank.toInt(),
          effectiveImportance: e.effectiveImportance.toDouble(),
          running: e.disposition == w.QueueDisposition.prioritized,
          paused: e.disposition == w.QueueDisposition.paused,
          disposition: e.disposition.wire,
          waitingBehindAgentId: e.waitingBehindAgentId,
          reason: e.reason,
        ),
    ],
  );

  /// 争的是什么：`concurrency_cap`（模型端点的并发上限，D-47）、`role_budget_cap`（岗位今天的预算用满了，D-55）、
  /// `rate_limited`（模型端点限流了，D-62）或 `budget_downgrade`（岗位预算紧张、这一轮退回默认模型，D-62）。
  final String kind;

  /// 争的是哪一份资源：`concurrency_cap`、`rate_limited` 时是模型端点名，`role_budget_cap`、`budget_downgrade` 时是岗位 id。
  final String endpoint;
  final int capacity;
  final int occurredAtMs;

  /// 主机写好的一句话，直接给人看。
  final String summary;
  final List<ContentionSlot> queue;
}

/// 队伍里的一位员工。
class ContentionSlot {
  const ContentionSlot({
    required this.agentId,
    required this.rank,
    required this.effectiveImportance,
    required this.running,
    this.paused = false,
    this.disposition = '',
    this.waitingBehindAgentId,
    required this.reason,
  });

  final String agentId;

  /// 排第几（从 1 起），正在用的在前。
  final int rank;
  final double effectiveImportance;

  /// true 是正在用，false 是在排队。
  final bool running;

  /// 停着：岗位预算用满了（D-55）。
  final bool paused;

  /// 主机给的处境：`prioritized`、`queued`、`paused`、`retrying`（等着重试，D-62）、`downgraded`（这一轮退回默认模型，
  /// D-62）；这个版本不认识的是空字符串。
  final String disposition;
  final String? waitingBehindAgentId;
  final String reason;
}

/// 某个模型端点的队伍变了（m2-spec D-47）。
class ContentionChanged extends RuntimeEvent {
  const ContentionChanged(this.contention);
  final Contention contention;
}

/// 主机上的组织在线改了（m2-spec D-42）：改完后的全部岗位和员工，直接换上。
class OrgChanged extends RuntimeEvent {
  const OrgChanged({required this.roles, required this.agents});
  final List<Role> roles;
  final List<Agent> agents;
}

class TurnStarted extends RuntimeEvent {
  const TurnStarted(this.agentId, this.threadId);
  final String agentId;
  final String threadId;
}

/// 流式输出的一段文字。
class Delta extends RuntimeEvent {
  const Delta(this.agentId, this.threadId, this.text);
  final String agentId;
  final String threadId;
  final String text;
}

class MessageEvent extends RuntimeEvent {
  const MessageEvent(this.message);
  final Message message;
}

class TurnFinished extends RuntimeEvent {
  const TurnFinished({
    required this.agentId,
    required this.threadId,
    required this.steps,
    required this.usage,
    required this.costUsd,
    required this.elapsedMs,
  });
  final String agentId;
  final String threadId;
  final int steps;
  final Usage usage;
  final double costUsd;
  final int elapsedMs;
}

class TurnFailed extends RuntimeEvent {
  const TurnFailed(this.agentId, this.threadId, this.error);
  final String agentId;
  final String threadId;
  final String error;
}

/// 人叫停了这一轮（m2-spec D-49）。叫停的这一轮不再有 `TurnFinished`、`TurnFailed`。
class TurnCancelled extends RuntimeEvent {
  const TurnCancelled(this.agentId, this.threadId, this.by, {this.paused = false});
  final String agentId;
  final String threadId;

  /// 谁叫停的。
  final String by;

  /// 是暂停停下的（m2-spec D-57）：这一轮恢复后接着做。
  final bool paused;
}

/// 管理设备删掉了一个附件（m2-spec D-61）：引用它的消息里显示成“已删除”。
class AttachmentDeleted extends RuntimeEvent {
  const AttachmentDeleted(this.attachmentId);
  final String attachmentId;
}

/// 员工被暂停或恢复了（m2-spec D-57）。`pausedBy` 是谁暂停的，恢复时为空。
class AgentPauseChanged extends RuntimeEvent {
  const AgentPauseChanged(this.agentId, this.pausedBy);
  final String agentId;
  final String? pausedBy;
}

class TaskChanged extends RuntimeEvent {
  const TaskChanged(this.task);
  final Task task;
}

class ApprovalChanged extends RuntimeEvent {
  const ApprovalChanged(this.approval);
  final Approval approval;
}

class UnknownEvent extends RuntimeEvent {
  const UnknownEvent(this.type);
  final String type;
}

class Usage {
  const Usage({this.promptTokens = 0, this.completionTokens = 0, this.cachedTokens = 0, this.cacheWriteTokens = 0});

  factory Usage.fromJson(Json j) => Usage.fromWire(w.Usage.fromJson(j));

  factory Usage.fromWire(w.Usage u) => Usage(
    promptTokens: u.promptTokens.toInt(),
    completionTokens: u.completionTokens.toInt(),
    cachedTokens: u.cachedTokens.toInt(),
    cacheWriteTokens: u.cacheWriteTokens.toInt(),
  );

  final int promptTokens;
  final int completionTokens;
  final int cachedTokens;
  final int cacheWriteTokens;
}

// ---------- 消息 ----------

class Message {
  const Message({
    required this.id,
    required this.threadId,
    required this.atMs,
    required this.author,
    required this.body,
    this.notice,
  });

  factory Message.fromJson(Json j) => Message.fromWire(w.Message.fromJson(j));

  factory Message.fromWire(w.Message m) => Message(
    id: m.id,
    threadId: m.threadId,
    atMs: m.atMs.toInt(),
    author: Author.fromWire(m.author),
    body: Body.fromWire(m.body),
    notice: m.notice?.wire,
  );

  final String id;
  final String threadId;
  final int atMs;
  final Author author;
  final Body body;

  /// 系统消息的类型（m2-spec D-26）；人和员工的消息没有。
  final String? notice;
}

sealed class Author {
  const Author();

  factory Author.fromJson(Json j) => Author.fromWire(w.Author.fromJson(j));

  factory Author.fromWire(w.Author a) => switch (a) {
    w.AuthorHuman a => HumanAuthor(a.name, channel: a.via?.channel),
    w.AuthorAgent a => AgentAuthor(a.agentId),
    w.AuthorSystem() || w.AuthorUnknown() => const SystemAuthor(),
  };
}

class HumanAuthor extends Author {
  const HumanAuthor(this.name, {this.channel});
  final String name;

  /// 从外部渠道来的人才有，如 `slack`。
  final String? channel;
}

class AgentAuthor extends Author {
  const AgentAuthor(this.agentId);
  final String agentId;
}

class SystemAuthor extends Author {
  const SystemAuthor();
}

sealed class Body {
  const Body();

  factory Body.fromJson(Json j) => Body.fromWire(w.Body.fromJson(j));

  factory Body.fromWire(w.Body b) => switch (b) {
    w.BodyText b => TextBody(
      b.text,
      attachments: [for (final a in b.attachments ?? const <w.Attachment>[]) Attachment.fromWire(a)],
    ),
    w.BodyToolCall b => ToolCallBody(b.callId, b.name, b.input),
    w.BodyToolResult b => ToolResultBody(b.callId, b.ok, b.output),
    w.BodySummary b => SummaryBody(b.text),
    w.BodyUnknown b => UnknownBody('${(b.json as Map?)?['kind']}'),
  };
}

class TextBody extends Body {
  const TextBody(this.text, {this.attachments = const []});
  final String text;

  /// 人随消息发的附件（m2-spec D-51）。
  final List<Attachment> attachments;
}

/// 消息带的一个附件（m2-spec D-51）：只是说明，内容用 `read_attachment` 取。
class Attachment {
  const Attachment({required this.id, required this.name, required this.mime, required this.bytes});

  factory Attachment.fromJson(Json j) => Attachment.fromWire(w.Attachment.fromJson(j));

  factory Attachment.fromWire(w.Attachment a) =>
      Attachment(id: a.id, name: a.name, mime: a.mime, bytes: a.bytes.toInt());

  final String id;
  final String name;

  /// 主机按内容认出来的类型，如 `image/png`、`text/plain`。
  final String mime;
  final int bytes;

  bool get isImage => mime.startsWith('image/');
  bool get isText => mime.startsWith('text/') || mime == 'application/json';

  /// 给人看的大小。
  String get size {
    if (bytes < 1024) return tr('{n} 字节', {'n': bytes});
    if (bytes < 1024 * 1024) return '${(bytes / 1024).ceil()} KB';
    return '${(bytes / 1024 / 1024).toStringAsFixed(1)} MB';
  }
}

class ToolCallBody extends Body {
  const ToolCallBody(this.callId, this.name, this.input);
  final String callId;
  final String name;
  final Object? input;
}

class ToolResultBody extends Body {
  const ToolResultBody(this.callId, this.ok, this.output);
  final String callId;
  final bool ok;
  final String output;
}

/// 较早的对话压缩成的摘要。
class SummaryBody extends Body {
  const SummaryBody(this.text);
  final String text;
}

class UnknownBody extends Body {
  const UnknownBody(this.kind);
  final String kind;
}

class ThreadSummary {
  const ThreadSummary({
    required this.threadId,
    required this.lastAtMs,
    required this.messageCount,
    this.preview,
    this.lastAgentId,
    this.kind,
  });

  factory ThreadSummary.fromJson(Json j) {
    final t = w.ThreadSummary.fromJson(j);
    return ThreadSummary(
      threadId: t.threadId,
      lastAtMs: t.lastAtMs.toInt(),
      messageCount: t.messageCount.toInt(),
      preview: t.preview,
      lastAgentId: t.lastAgentId,
      kind: t.kind?.wire,
    );
  }

  final String threadId;
  final int lastAtMs;
  final int messageCount;

  /// 最后一条文字消息的开头。
  final String? preview;

  /// 最后回复的员工；员工还没说过话，或主机太旧（没有这一项）时为空。
  final String? lastAgentId;

  /// 对话从哪来（m2-spec D-54）：`direct`、`task`、`schedule`、`sub_agent`；主机太旧时为空。
  final String? kind;
}

// ---------- 岗位和员工 ----------

class Role {
  const Role({
    required this.id,
    this.name,
    this.squadName,
    required this.description,
    this.budgetPerDayUsd,
    this.model = '',
    this.escalateModel,
    this.coordinator = false,
    this.approveCompletion = false,
    this.reportPlan = false,
    this.spawnSubAgents = false,
    this.maxSubAgents,
  });

  factory Role.fromJson(Json j) => Role.fromWire(w.Role.fromJson(j));

  factory Role.fromWire(w.Role r) {
    return Role(
      id: r.id,
      name: r.name,
      squadName: r.squadName,
      description: r.description,
      budgetPerDayUsd: r.budgetPerDayUsd?.toDouble(),
      model: r.model.defaultValue,
      escalateModel: r.model.escalate,
      coordinator: r.coordinator ?? false,
      approveCompletion: r.approveCompletion ?? false,
      reportPlan: r.reportPlan ?? false,
      spawnSubAgents: r.spawnSubAgents ?? false,
      maxSubAgents: r.maxSubAgents?.toInt(),
    );
  }

  /// 发给主机的整个岗位（`update_role`，m2-spec D-44）。
  w.Role toWire() => w.Role(
    id: id,
    name: name,
    squadName: squadName,
    description: description,
    model: w.ModelSlot(defaultValue: model, escalate: escalateModel),
    budgetPerDayUsd: budgetPerDayUsd,
    coordinator: coordinator ? true : null,
    approveCompletion: approveCompletion ? true : null,
    reportPlan: reportPlan ? true : null,
    spawnSubAgents: spawnSubAgents ? true : null,
    maxSubAgents: maxSubAgents,
  );

  Role copyWith({
    String? name,
    String? Function()? squadName,
    String? description,
    String? model,
    String? Function()? escalateModel,
    double? Function()? budgetPerDayUsd,
    bool? coordinator,
    bool? approveCompletion,
    bool? reportPlan,
    bool? spawnSubAgents,
  }) => Role(
    id: id,
    name: name ?? this.name,
    squadName: squadName == null ? this.squadName : squadName(),
    description: description ?? this.description,
    model: model ?? this.model,
    escalateModel: escalateModel == null ? this.escalateModel : escalateModel(),
    budgetPerDayUsd: budgetPerDayUsd == null ? this.budgetPerDayUsd : budgetPerDayUsd(),
    coordinator: coordinator ?? this.coordinator,
    approveCompletion: approveCompletion ?? this.approveCompletion,
    reportPlan: reportPlan ?? this.reportPlan,
    spawnSubAgents: spawnSubAgents ?? this.spawnSubAgents,
    maxSubAgents: maxSubAgents,
  );

  /// 派给这个岗位员工的任务做完要人验收（`approve_completion`，m2-spec D-41）。
  final bool approveCompletion;

  /// 这个岗位的员工开工先列计划、做一步报一步（`report_plan`，m2-spec D-45）。旧主机没有这一项，都是 false。
  final bool reportPlan;

  /// 这个岗位的组长能自己派临时小兵（`spawn_sub_agents`，m2-spec D-59）。旧主机没有这一项，都是 false。
  final bool spawnSubAgents;

  /// 每位组长同时最多几个临时小兵；没写时主机按 3 个算。App 只原样带回去，不改。
  final int? maxSubAgents;

  /// 主机明确标了这是协调岗位（`ip.yaml` 里 `coordinator: true`，最多一个）。旧主机没有这一项，都是 false。
  final bool coordinator;

  /// 岗位用的模型，`<端点>/<模型>`。
  final String model;

  /// 高难度或高风险任务升级到的模型；没设时为空。
  final String? escalateModel;

  final String id;
  final String? name;

  /// 小组的正式名称（`squad_name`，m2-spec D-60），顶部小组卷帘用；没写或旧主机时为空，卷帘用显示名加“组”。
  final String? squadName;
  final String description;

  /// 每日模型费用上限（美元）；没设时为空。
  final double? budgetPerDayUsd;

  String get displayName => name ?? id;
}

class Agent {
  const Agent({
    required this.id,
    required this.role,
    required this.name,
    this.celestialStyle,
    this.lead,
    this.ephemeral = false,
    this.specialty,
    this.charmStyle,
    this.charmTone,
    this.model,
    this.toolsEnabled = false,
    this.engineKind,
    this.mcpServers = const [],
  });

  factory Agent.fromJson(Json j) => Agent.fromWire(w.Agent.fromJson(j));

  factory Agent.fromWire(w.Agent a) => Agent(
    id: a.id,
    role: a.role,
    name: a.name,
    celestialStyle: a.celestialStyle,
    lead: a.lead,
    ephemeral: a.lifecycle == w.Lifecycle.ephemeral,
    specialty: a.specialty,
    charmStyle: a.charmStyle,
    charmTone: a.charmTone,
    model: a.model,
    toolsEnabled: a.toolsEnabled ?? false,
    engineKind: a.engineKind,
    mcpServers: a.mcpServers ?? const [],
  );

  final String id;
  final String role;
  final String name;

  /// 星图上用哪种天体画他（`mercury`…`neptune`、`star`，m2-spec D-42）；没设时按 id 自己挑。
  final String? celestialStyle;

  /// 归哪位组长管（m2-spec D-50）。有值的是组长麾下的小兵，星图上画成组长旁的石雕卫星，不是行星。
  final String? lead;

  /// 临时小兵（做完就收起）；常驻的是 false。
  final bool ephemeral;

  /// 小兵的专项职责。
  final String? specialty;

  /// 小兵的石雕形态（crescent、starlet、comet、cloud）和材质（stone、gold）。
  final String? charmStyle;
  final String? charmTone;

  /// 小兵换掉岗位默认模型时的模型（`<端点>/<模型>`）。
  final String? model;

  /// 主机按他实际拿到的填的只读能力（m2-spec D-53）：有没有 shell 和文件工具、每一轮交给哪种外部引擎、
  /// 岗位能用的 MCP 服务器。旧主机不带，这时都是“没有”。
  final bool toolsEnabled;
  final String? engineKind;
  final List<String> mcpServers;

  bool get isSubAgent => lead != null;
}

// ---------- 审批和任务 ----------

class ApprovalOption {
  const ApprovalOption(this.label, this.consequence);

  factory ApprovalOption.fromWire(w.ApprovalOption o) => ApprovalOption(o.label, o.consequence);

  final String label;

  /// 选了会发生什么。
  final String consequence;
}

class Approval {
  const Approval({
    required this.id,
    required this.question,
    required this.options,
    this.recommended,
    required this.reason,
    required this.subjectKind,
    this.subjectThreadId,
    this.subjectAgentId,
    this.subjectTaskId,
    this.subjectTool,
    this.resolution,
    required this.createdAtMs,
  });

  factory Approval.fromJson(Json j) => Approval.fromWire(w.Approval.fromJson(j));

  factory Approval.fromWire(w.Approval a) {
    final (kind, threadId, agentId) = switch (a.subject) {
      w.ApprovalSubjectRouteMessage s => ('route_message', s.threadId, null),
      w.ApprovalSubjectAgentQuestion s => ('agent_question', s.threadId, s.agentId),
      w.ApprovalSubjectTaskCompletion s => ('task_completion', s.threadId, s.agentId),
      w.ApprovalSubjectActionApproval s => ('action_approval', s.threadId, s.agentId),
      w.ApprovalSubjectQuestion() => ('question', null, null),
      w.ApprovalSubjectUnknown s => ('${(s.json as Map?)?['kind']}', null, null),
    };
    return Approval(
      id: a.id,
      question: a.question,
      options: [for (final o in a.options) ApprovalOption.fromWire(o)],
      recommended: _intOrNull(a.recommended),
      reason: a.reason,
      subjectKind: kind,
      subjectThreadId: threadId,
      subjectAgentId: agentId,
      subjectTaskId: switch (a.subject) {
        w.ApprovalSubjectTaskCompletion s => s.taskId,
        _ => null,
      },
      subjectTool: switch (a.subject) {
        w.ApprovalSubjectActionApproval s => s.tool,
        _ => null,
      },
      resolution: switch (a.state) {
        w.ApprovalStateResolved s => Resolution(choice: s.choice.toInt(), by: s.by, atMs: s.atMs.toInt()),
        _ => null,
      },
      createdAtMs: a.createdAtMs.toInt(),
    );
  }

  final String id;
  final String question;
  final List<ApprovalOption> options;

  /// 推荐的选项序号。
  final int? recommended;

  /// 推荐理由或背景。
  final String reason;

  /// `route_message`（路由拿不准）、`agent_question`（员工中途提问）、`task_completion`
  /// （员工交回了要验收的任务，m2-spec D-41：选项 0 通过、1 打回修改）、`action_approval`
  /// （员工要做高危操作，这一轮停着等你，m2-spec D-67：选项 0 批准、1 拒绝）或 `question`。
  /// 这个版本不认识的种类原样留着，不解析员工和对话。
  final String subjectKind;
  final String? subjectThreadId;
  final String? subjectAgentId;

  /// 验收卡片（`task_completion`）验收的任务。
  final String? subjectTaskId;

  /// 高危操作卡片（`action_approval`）拦下的工具名，如 `shell`、`codex.shell`（m2-spec D-67）。
  final String? subjectTool;

  /// 选定了才有。
  final Resolution? resolution;
  final int createdAtMs;

  bool get pending => resolution == null;

  /// 员工在等你答复：中途提问，或高危操作停着等你批准（D-67）。两种都是员工这一轮卡住了，放在一起（红灯、内环）。
  bool get isAgentQuestion => subjectKind == 'agent_question' || subjectKind == 'action_approval';

  /// 高危操作等你批准（m2-spec D-67）。
  bool get isActionApproval => subjectKind == 'action_approval';

  /// 是否为「任务完成待审批」类型（与 `agent_question` 员工中途提问解耦，供左中下待审批停泊区消费）。
  bool get isTaskCompletion => subjectKind == 'task_completion' || subjectKind == 'task_approval';
}

class Resolution {
  const Resolution({required this.choice, required this.by, required this.atMs});
  final int choice;
  final String by;
  final int atMs;
}

class Task {
  const Task({
    required this.id,
    required this.title,
    required this.description,
    required this.status,
    this.role,
    this.assignee,
    this.threadId,
    this.result,
    this.createdByAgent,
    this.createdByName,
    this.originThreadId,
    this.dueMs,
    this.blockedSinceMs,
    required this.createdAtMs,
    required this.updatedAtMs,
  });

  factory Task.fromJson(Json j) => Task.fromWire(w.Task.fromJson(j));

  factory Task.fromWire(w.Task t) => Task(
    id: t.id,
    title: t.title,
    description: t.description,
    status: t.status.wire,
    role: t.role,
    assignee: t.assignee,
    threadId: t.threadId,
    result: t.result,
    createdByAgent: switch (t.createdBy) {
      w.AuthorAgent a => a.agentId,
      _ => null,
    },
    createdByName: switch (t.createdBy) {
      w.AuthorHuman a => a.name,
      _ => null,
    },
    originThreadId: t.originThreadId,
    dueMs: _intOrNull(t.dueMs),
    blockedSinceMs: _intOrNull(t.blockedSinceMs),
    createdAtMs: t.createdAtMs.toInt(),
    updatedAtMs: t.updatedAtMs.toInt(),
  );

  final String id;
  final String title;
  final String description;

  /// `open`、`in_progress`、`blocked`、`pending_approval`（已完成、等人验收，m2-spec D-41）、`done`、`cancelled`；
  /// 这个版本不认识的状态是空字符串。`pending_approval` 只由主机设置：改成 done 等于验收通过，改成 in_progress 等于打回。
  final String status;
  final String? role;
  final String? assignee;
  final String? threadId;

  /// 交回的结果或受阻原因。
  final String? result;

  /// 员工派给员工的任务才有：派活的员工。人派的任务为空。
  final String? createdByAgent;

  /// 人派的任务才有：派活的人。
  final String? createdByName;

  /// 派活的对话：任务的结果写回这里。
  final String? originThreadId;

  /// 截止时间；没设时为空。
  final int? dueMs;

  /// 从什么时候开始受阻（主机的时钟，m2-spec D-48）；没受阻或旧主机时为空。
  final int? blockedSinceMs;
  final int createdAtMs;
  final int updatedAtMs;

  /// 还没结束（没完成也没取消）。
  bool get isOpen => status != 'done' && status != 'cancelled';

  /// 是否处于「已完成、等待人工审批」状态（后端协议补齐 `pending_approval` / `awaiting_approval` 后自动命中）。
  bool get isPendingApproval => status == 'pending_approval' || status == 'awaiting_approval';
}

// ---------- 发消息 ----------

class SendResult {
  const SendResult({required this.message, this.agentId, this.routedReason, this.approvalId});

  factory SendResult.fromJson(Json j) {
    final r = w.SendResult.fromJson(j);
    return SendResult(
      message: Message.fromWire(r.message),
      agentId: r.agentId,
      routedReason: switch (r.decision) {
        w.DecisionRouted d => d.reason,
        _ => null,
      },
      approvalId: r.approvalId,
    );
  }

  final Message message;

  /// 实际接手的员工；路由拿不准、等人决定时为空。
  final String? agentId;

  /// 由路由规则分派时的理由。
  final String? routedReason;

  /// 路由拿不准时新建的审批卡片。
  final String? approvalId;
}

// ---------- 设备 ----------

enum Scope {
  daily,
  admin;

  static Scope parse(Object? v) => v == 'admin' ? Scope.admin : Scope.daily;

  static Scope fromWire(w.Scope s) => s == w.Scope.admin ? Scope.admin : Scope.daily;

  w.Scope toWire() => this == Scope.admin ? w.Scope.admin : w.Scope.daily;

  String get label => this == Scope.admin ? tr('管理') : tr('日常');
}

class DeviceInfo {
  const DeviceInfo({
    required this.id,
    required this.name,
    required this.scope,
    this.pairedAtMs,
    this.lastSeenMs,
    this.online = false,
  });

  factory DeviceInfo.fromJson(Json j) => DeviceInfo.fromWire(w.DeviceInfo.fromJson(j));

  factory DeviceInfo.fromWire(w.DeviceInfo d) => DeviceInfo(
    id: d.id,
    name: d.name,
    scope: Scope.fromWire(d.scope),
    pairedAtMs: d.pairedAtMs.toInt(),
    lastSeenMs: d.lastSeenMs.toInt(),
    online: d.online,
  );

  final String id;
  final String name;
  final Scope scope;

  /// 配对、最后在线的时间。主机总会给；可空只是为了测试里少写几个字段。
  final int? pairedAtMs;
  final int? lastSeenMs;

  /// 现在有没有连着。
  final bool online;
}

// ---------- 记忆（“管理”权限，F-18） ----------

/// 人能直接改的两层：决策者笔记、岗位记忆摘要。
enum MemoryLayer {
  notes,
  summary;

  w.MemoryLayer toWire() => this == notes ? w.MemoryLayer.notes : w.MemoryLayer.summary;
}

/// 一段记忆文字和最后改动时间。
class MemoryText {
  const MemoryText({required this.text, required this.updatedMs});

  factory MemoryText.fromWire(w.MemoryText m) => MemoryText(text: m.text, updatedMs: m.updatedMs.toInt());

  final String text;
  final int updatedMs;
}

/// 一个对话提炼出的记忆（`ThreadMemoryView`）。
class ThreadMemory {
  const ThreadMemory({
    required this.threadId,
    this.title,
    required this.summary,
    required this.generatedMs,
    required this.usageCount,
    this.lastUsageMs,
  });

  factory ThreadMemory.fromWire(w.ThreadMemoryView t) => ThreadMemory(
    threadId: t.threadId,
    title: t.title,
    summary: t.summary,
    generatedMs: t.generatedMs.toInt(),
    usageCount: t.usageCount.toInt(),
    lastUsageMs: _intOrNull(t.lastUsageMs),
  );

  final String threadId;
  final String? title;
  final String summary;
  final int generatedMs;

  /// 被员工读过几次。
  final int usageCount;
  final int? lastUsageMs;
}

/// 人要求的一条更正（`CorrectionView`）。
class MemoryCorrection {
  const MemoryCorrection({
    required this.noteId,
    required this.text,
    required this.createdMs,
    this.threadId,
    this.appliedMs,
  });

  factory MemoryCorrection.fromWire(w.CorrectionView c) => MemoryCorrection(
    noteId: c.noteId.toInt(),
    text: c.text,
    createdMs: c.createdMs.toInt(),
    threadId: c.threadId,
    appliedMs: _intOrNull(c.appliedMs),
  );

  final int noteId;
  final String text;
  final int createdMs;
  final String? threadId;

  /// 哪次合并用上了它；还没用上为空。
  final int? appliedMs;
}

/// `get_memory` 等请求的回复：一个岗位的记忆全貌（`MemoryView`）。
class MemoryView {
  const MemoryView({
    required this.roleId,
    required this.enabled,
    this.notes,
    this.summary,
    required this.summaryFromThreads,
    required this.threads,
    required this.corrections,
  });

  factory MemoryView.fromJson(Json j) {
    final m = w.MemoryView.fromJson(j);
    return MemoryView(
      roleId: m.roleId,
      enabled: m.enabled,
      notes: m.notes == null ? null : MemoryText.fromWire(m.notes!),
      summary: m.summary == null ? null : MemoryText.fromWire(m.summary!),
      summaryFromThreads: m.summaryFromThreads.toInt(),
      threads: [for (final t in m.threads) ThreadMemory.fromWire(t)],
      corrections: [for (final c in m.corrections) MemoryCorrection.fromWire(c)],
    );
  }

  final String roleId;

  /// 这个岗位开没开记忆。没开时摘要不进提示词，也不提炼。
  final bool enabled;
  final MemoryText? notes;
  final MemoryText? summary;

  /// 岗位记忆摘要这一版由多少份对话摘要合并而成；人手写的是 0。
  final int summaryFromThreads;

  /// 各对话的记忆，最近生成的在前。
  final List<ThreadMemory> threads;

  /// 人要求的更正，旧的在前。
  final List<MemoryCorrection> corrections;

  MemoryText? layer(MemoryLayer l) => l == MemoryLayer.notes ? notes : summary;
}

/// 定时任务发给谁（`Target`）。
class ScheduleTarget {
  const ScheduleTarget({required this.role, this.agent, this.escalate = false});

  factory ScheduleTarget.fromWire(w.Target t) => ScheduleTarget(role: t.role, agent: t.agent, escalate: t.escalate);

  final String role;

  /// 指定某个员工；为空时在岗位里挑当前最空闲的。
  final String? agent;

  /// 用岗位配置里的升级模型处理。
  final bool escalate;
}

/// `list_schedules` 的一项（`ScheduleView`）：配置、下次运行时间、上次运行结果。
class Schedule {
  const Schedule({
    required this.id,
    required this.description,
    required this.cron,
    required this.utcOffset,
    this.to,
    required this.text,
    required this.enabled,
    this.retries,
    this.nextRunMs,
    this.lastRun,
    this.avgDurationMs,
    this.todayRuns,
  });

  factory Schedule.fromJson(Json j) {
    final v = w.ScheduleView.fromJson(j);
    final spec = v.spec;
    return Schedule(
      id: spec.id,
      description: spec.description,
      cron: spec.cron,
      utcOffset: spec.utcOffset,
      to: spec.to == null ? null : ScheduleTarget.fromWire(spec.to!),
      text: spec.text,
      enabled: spec.enabled,
      retries: _intOrNull(spec.retries),
      nextRunMs: _intOrNull(v.nextRunMs),
      lastRun: v.lastRun == null ? null : LastRun.fromWire(v.lastRun!),
      avgDurationMs: _intOrNull(v.avgDurationMs),
      todayRuns: v.todayRuns == null ? null : [for (final r in v.todayRuns!) LastRun.fromWire(r)],
    );
  }

  final String id;
  final String description;

  /// 五段 cron：分 时 日 月 周。
  final String cron;

  /// 按哪个时区解读 cron，如 `+08:00`。
  final String utcOffset;

  /// 为空时按路由规则分派。
  final ScheduleTarget? to;

  /// 到点发出的消息。
  final String text;
  final bool enabled;

  /// 这一轮失败时最多重试几次；为空是主机的默认（3 次）。App 不改它，保存时原样带回。
  final int? retries;

  /// 下次运行的时间；停用或 cron 永远不会命中时为空。
  final int? nextRunMs;
  final LastRun? lastRun;

  /// 最近 20 次里成功、做完的那几次用时的中位数（m2-spec D-48，主机叫 avg）；还没有这样的运行或旧主机时为空。
  final int? avgDurationMs;

  /// 今天的运行，新的在前；“今天”按这条定时任务自己的时区算。旧主机为空（不是空列表），这时只能看 [lastRun]。
  final List<LastRun>? todayRuns;

  /// 发给主机的配置（`save_schedule`，m2-spec D-46）。
  w.ScheduleSpec toWire() => w.ScheduleSpec(
    id: id,
    description: description,
    cron: cron,
    utcOffset: utcOffset,
    to: to == null ? null : w.Target(role: to!.role, agent: to!.agent, escalate: to!.escalate),
    text: text,
    enabled: enabled,
    retries: retries,
  );
}

/// 定时任务的一次运行。
class LastRun {
  const LastRun({
    required this.atMs,
    required this.ok,
    required this.detail,
    this.threadId,
    this.durationMs,
    this.running = false,
  });

  factory LastRun.fromWire(w.LastRun l) => LastRun(
    atMs: l.atMs.toInt(),
    ok: l.ok,
    detail: l.detail,
    threadId: l.threadId,
    durationMs: _intOrNull(l.durationMs),
    running: l.running ?? false,
  );

  final int atMs;
  final bool ok;

  /// 成功时是新对话的 id，失败时是原因。
  final String detail;
  final String? threadId;

  /// 从触发到这段对话里最后一轮做完用了多久（m2-spec D-48）；失败的、还在跑的、旧主机时为空。
  final int? durationMs;

  /// 这段对话还有轮次在跑或排队（m2-spec D-48）。
  final bool running;
}

/// `create_pairing` 的回复：配对码只在这里出现一次。
class NewPairing {
  const NewPairing({required this.code, required this.name, required this.expiresMs, this.link, this.qr});

  factory NewPairing.fromJson(Json j) {
    final p = w.NewPairing.fromJson(j);
    return NewPairing(code: p.code, name: p.name, expiresMs: p.expiresMs.toInt(), link: p.link, qr: p.qr);
  }

  /// 6 位数字。
  final String code;
  final String name;
  final int expiresMs;

  /// 扫码打开的地址（`<控制台地址>/#/pair/<配对码>`）。
  final String? link;

  /// `link` 的二维码，每行一串 `1`（黑）和 `0`（白），不含四周留白。
  final List<String>? qr;
}

/// `POST /pair` 成功时的回复：令牌只出现这一次。
class Claimed {
  const Claimed(this.token, this.device);

  factory Claimed.fromJson(Json j) {
    final c = w.Claimed.fromJson(j);
    return Claimed(c.token, DeviceInfo.fromWire(c.device));
  }

  final String token;
  final DeviceInfo device;
}

/// `who_am_i` 的回复。
class WhoAmI {
  const WhoAmI({this.device, required this.scope});

  factory WhoAmI.fromJson(Json j) {
    final me = w.WhoAmI.fromJson(j);
    return WhoAmI(device: me.device == null ? null : DeviceInfo.fromWire(me.device!), scope: Scope.fromWire(me.scope));
  }

  /// 用设备令牌连上时是这台设备。
  final DeviceInfo? device;
  final Scope scope;
}

// ---------- 通知 ----------

/// 服务端按这台设备的通知设置筛过的一条通知（m2-spec D-32）。
class Alert {
  const Alert({
    required this.kind,
    required this.level,
    required this.title,
    required this.body,
    required this.tag,
    this.threadId,
    this.roleId,
    required this.atMs,
    this.node,
  });

  factory Alert.fromJson(Json j) => Alert.fromWire(w.Alert.fromJson(j));

  factory Alert.fromWire(w.Alert a) => Alert(
    kind: a.kind.wire,
    level: a.level.wire,
    title: a.title,
    body: a.body,
    tag: a.tag,
    threadId: a.threadId,
    roleId: a.roleId,
    atMs: a.atMs.toInt(),
    node: a.node,
  );

  final String kind;
  final String level;
  final String title;
  final String body;
  final String tag;

  /// 点开去哪个对话；没有时去“待办”。
  final String? threadId;
  final String? roleId;
  final int atMs;

  /// 总控转来的节点通知是哪个节点的（m2-spec D-68）：点开时先换到那个节点。
  final String? node;
}

/// 通知哪些事（`NotifyLevel`）。
enum NotifyLevel {
  off('off', '不通知'),
  needsMe('needs_me', '只通知要我处理的'),
  all('all', '全部');

  const NotifyLevel(this.wire, this._label);
  final String wire;
  final String _label;

  /// 显示用的名字（跟着界面语言）。
  String get label => tr(_label);

  static NotifyLevel parse(Object? v) => values.firstWhere((l) => l.wire == v, orElse: () => needsMe);

  w.NotifyLevel toWire() => w.NotifyLevel.fromJson(wire);
}

/// 这台设备的通知设置（m2-spec D-32 的 `NotifySettings`），服务端按它筛 `alert`。
class NotifySettings {
  const NotifySettings({
    this.level = NotifyLevel.needsMe,
    this.mutedRoles = const [],
    this.muteUntilMs,
    this.preview = true,
  });

  factory NotifySettings.fromJson(Json j) {
    final n = w.NotifySettings.fromJson(j);
    return NotifySettings(
      level: NotifyLevel.parse(n.level.wire),
      mutedRoles: n.mutedRoles,
      muteUntilMs: _intOrNull(n.muteUntilMs),
      preview: n.preview,
    );
  }

  final NotifyLevel level;

  /// 这些岗位的事不通知。
  final List<String> mutedRoles;

  /// 这个时间之前都不通知。
  final int? muteUntilMs;

  /// 通知里带不带预览文字。
  final bool preview;

  /// `clearMute` 为 true 时取消静音。
  NotifySettings copyWith({
    NotifyLevel? level,
    List<String>? mutedRoles,
    int? muteUntilMs,
    bool clearMute = false,
    bool? preview,
  }) => NotifySettings(
    level: level ?? this.level,
    mutedRoles: mutedRoles ?? this.mutedRoles,
    muteUntilMs: clearMute ? null : muteUntilMs ?? this.muteUntilMs,
    preview: preview ?? this.preview,
  );

  w.NotifySettings toWire() =>
      w.NotifySettings(level: level.toWire(), mutedRoles: mutedRoles, muteUntilMs: muteUntilMs, preview: preview);

  Json toJson() => toWire().toJson();
}

// ---------- 报告 ----------

/// `list_reports` 的一项：员工工作目录 `reports/` 下的一份报告。
class ReportInfo {
  const ReportInfo({required this.agentId, required this.path, required this.bytes, required this.modifiedMs});

  factory ReportInfo.fromJson(Json j) => ReportInfo.fromWire(w.ReportInfo.fromJson(j));

  factory ReportInfo.fromWire(w.ReportInfo r) =>
      ReportInfo(agentId: r.agentId, path: r.path, bytes: r.bytes.toInt(), modifiedMs: r.modifiedMs.toInt());

  final String agentId;

  /// 相对员工工作目录的路径，形如 `reports/2026-11-16-cpi.md`。
  final String path;
  final int bytes;
  final int modifiedMs;

  /// 去掉 `reports/` 的文件名。
  String get fileName => path.replaceFirst(RegExp(r'^reports/'), '');
}

/// `read_report` 的回复。
class ReportText {
  const ReportText({
    required this.agentId,
    required this.path,
    required this.text,
    required this.modifiedMs,
    required this.truncated,
  });

  factory ReportText.fromJson(Json j) {
    final r = w.ReportText.fromJson(j);
    return ReportText(
      agentId: r.agentId,
      path: r.path,
      text: r.text,
      modifiedMs: r.modifiedMs.toInt(),
      truncated: r.truncated,
    );
  }

  final String agentId;
  final String path;
  final String text;
  final int modifiedMs;

  /// 文件超过 1 MB 时只给了前 1 MB。
  final bool truncated;
}

// ---------- 花费 ----------

/// `spend_today` 的回复：今天（UTC 自然日）的模型费用。
class SpendToday {
  const SpendToday({
    required this.date,
    required this.roles,
    required this.routingUsd,
    required this.tokens,
    required this.routingTokens,
    this.byAgent = const {},
  });

  factory SpendToday.fromJson(Json j) => SpendToday.fromWire(w.SpendToday.fromJson(j));

  factory SpendToday.fromWire(w.SpendToday s) {
    return SpendToday(
      date: s.date,
      roles: s.roles.map((k, v) => MapEntry(k, v.toDouble())),
      routingUsd: s.routingUsd.toDouble(),
      tokens: s.tokens.map((k, v) => MapEntry(k, Usage.fromWire(v))),
      routingTokens: Usage.fromWire(s.routingTokens),
      byAgent: (s.byAgent ?? const {}).map((k, v) => MapEntry(k, AgentSpend.fromWire(v))),
    );
  }

  /// `YYYY-MM-DD`。
  final String date;

  /// 岗位 id → 美元。今天还没花钱的岗位不在里面。
  final Map<String, double> roles;

  /// 语义分派调用模型花的美元，不占岗位预算。
  final double routingUsd;

  /// 岗位 id → 今天的 token 用量。
  final Map<String, Usage> tokens;
  final Usage routingTokens;

  /// 员工 id（含小兵）→ 今天他自己的轮次花的钱和 token（m2-spec D-53）。今天没干过活的员工、旧主机都没有。
  final Map<String, AgentSpend> byAgent;

  double get totalUsd => roles.values.fold(routingUsd, (a, b) => a + b);

  /// 全部岗位加自动分派合计的提示词缓存命中率；还没调过模型时为空。
  double? get cacheHitRate {
    var input = routingTokens.promptTokens;
    var cached = routingTokens.cachedTokens;
    for (final u in tokens.values) {
      input += u.promptTokens;
      cached += u.cachedTokens;
    }
    return input == 0 ? null : cached / input;
  }
}

/// 一位员工今天的费用和 token（m2-spec D-53）。
class AgentSpend {
  const AgentSpend({required this.usd, required this.tokens});

  factory AgentSpend.fromWire(w.AgentSpend a) => AgentSpend(usd: a.usd.toDouble(), tokens: Usage.fromWire(a.tokens));

  /// 美元；没登记价格的模型不计。
  final double usd;
  final Usage tokens;
}

/// 主机配的一个模型端点和能填的模型（`list_model_slots`，m2-spec D-53）。不带地址和密钥。
class ModelEndpoint {
  const ModelEndpoint({required this.name, required this.images, this.maxConcurrency, required this.models});

  factory ModelEndpoint.fromJson(Json j) => ModelEndpoint.fromWire(w.ModelEndpoint.fromJson(j));

  factory ModelEndpoint.fromWire(w.ModelEndpoint e) => ModelEndpoint(
    name: e.name,
    images: e.images,
    maxConcurrency: e.maxConcurrency?.toInt(),
    models: e.models.map(ModelSlotInfo.fromWire).toList(),
  );

  final String name;

  /// 能看图（ip.yaml 的 `images: true`）。
  final bool images;

  /// 同时最多几个请求在跑。
  final int? maxConcurrency;
  final List<ModelSlotInfo> models;
}

/// 端点里能填的一个模型：配了价格的，和岗位、小兵现在用着的。
class ModelSlotInfo {
  const ModelSlotInfo({required this.model, required this.priced, this.roles = const [], this.agents = const []});

  factory ModelSlotInfo.fromWire(w.ModelSlotInfo m) =>
      ModelSlotInfo(model: m.model, priced: m.priced, roles: m.roles, agents: m.agents);

  /// `<端点>/<模型>`，照抄进岗位或小兵的模型。
  final String model;

  /// 配了价格。设了每日预算的岗位只能用配了价格的模型。
  final bool priced;

  /// 拿它做默认或升级模型的岗位。
  final List<String> roles;

  /// 换成它的小兵。
  final List<String> agents;
}

/// 总控自己在节点列表里的 id（m2-spec D-68）。
const kLocalNode = 'local';
