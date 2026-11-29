// 组长行星麾下的「执行小兵（卫星 Bot）」模型、生命周期、折叠步骤记录与后端预留接口（2026-11-27）。
//
// 宇宙层级架构（与 orbit.dart / planet_importance.dart 构成三层体系）：
//   - 太阳（Sun）        = 幕僚长（总协调中枢）
//   - 行星（Planet）     = 组长级 Bot（沿内/中/外三条主轨道绕太阳公转，滚轮可调重要度）
//   - 石雕卫星（Moon）   = 执行小兵 Bot（沿极细微缩副轨道环绕所属组长行星公转，可爱石雕月牙/星星质感）
//
// =============================================================================
// 【后端协议与运行空缺说明（BACKEND / WIRE GAP）—— 后端暂不执行，接口先行预留】
// =============================================================================
// 1. 现状与已有复用点（`rust/crates/ip-runtime/src/work.rs`）：
//    - 后端运行时已经具备 `max_delegation_depth = 3` 的多层任务委派、`Task.depth`、
//      `origin_thread_id` 与「同组多子任务全部做完后再一次性叫醒派活组长」机制；
//    - 但 `rust/crates/ip-core/src/org.rs` 的 `Agent` 目前完全扁平，尚未表达“组长 → 小兵”的从属关系、
//      常驻/临时生命周期、隔离小兵会话以及可爱石雕外观字段。
//
// 2. 建议后端扩展的 `Agent` / `SubAgent` 字段（`rust/crates/ip-core/src/org.rs` & `ip-server/src/config.rs`）：
//    - `parent_agent_id: Option<AgentId>`     // 所属组长行星的 AgentId（null 表示顶层太阳或组长）
//    - `agent_tier: "lead" | "worker"`        // 区分组长行星与执行小兵卫星
//    - `lifecycle: "persistent" | "ephemeral"`// 常驻编制小兵（持续绕行）或任务临时小兵（做完收起）
//    - `charm_style: "crescent" | "starlet" | "comet" | "cloud"` // 可爱石雕卫星外观形态
//    - `charm_tone: "stone" | "gold"`         // 石雕材质配色（白石 / 鎏金）
//    - `inherit_parent_budget: bool`          // 默认 true：共享并受限于组长日预算与重要度顺位传导
//
// 3. 建议后端开放的 WS RPC（`rust/crates/ip-server/src/protocol.rs` & `ws.rs`，由 [SubAgentSyncPort] 调用）：
//    - `spawn_sub_agent`  ：{ parent_agent_id, id, name, specialty, lifecycle, charm_style, charm_tone, model?, tools? } -> SubAgent
//    - `update_sub_agent` ：{ sub_agent_id, name?, specialty?, charm_style?, charm_tone?, status?, model?, tools? } -> SubAgent
//    - `steer_sub_agent`  ：{ sub_agent_id, text } -> Message（人类直接在小兵面板插话纠偏，不污染组长主聊）
//    - `stop_sub_agent`   ：{ sub_agent_id } -> null（单独中止小兵；中止组长时级联中止其活跃小兵）
//    - `delete_sub_agent` ：{ sub_agent_id } -> null
//
// 4. 建议新增的实时广播事件（`ip-runtime` `RuntimeEvent`）：
//    - `SubAgentSpawned` / `SubAgentStatusChanged` / `SubAgentStepRecorded` / `SubAgentRetired`
//    - 后端接入后，将 [AppState.subAgentSyncPort] 替换为真实 WS 实现即可无缝切换，UI 零重构。
// =============================================================================

import 'package:flutter/foundation.dart';

import '../../l10n/l10n.dart';

/// 小兵卫星的可爱石雕外观形态（文艺复兴暖白石灰岩 3D 厚切浮雕 + 极克制阴刻微笑，一眼与 9 大彩色组长行星区分开）。
enum StoneCharmStyle {
  /// 石弯月（外背饱满、两头保留尖角的弯弯新月 + 闭眼浅笑阴刻）
  crescent('石弯月', 'crescent'),

  /// 胖石星（圆鼓鼓的五角石雕星 + 小豆眼微笑）
  starlet('胖石星', 'starlet'),

  /// 石彗星（圆润石核拖着双簇雕尾 + 小豆眼微笑）
  comet('石彗星', 'comet'),

  /// 石小云（三瓣软萌石雕小云 + 小豆眼微笑）
  cloud('石小云', 'cloud');

  const StoneCharmStyle(this._label, this.wireId);

  final String _label;

  /// 显示用的名字（跟着界面语言）。
  String get label => tr(_label);
  final String wireId;

  static StoneCharmStyle fromWire(String? raw) {
    for (final v in values) {
      if (v.wireId == raw || v.name == raw) return v;
    }
    return switch (raw) {
      'sparkle' => StoneCharmStyle.comet,
      'pebble_moon' || 'pebbleMoon' => StoneCharmStyle.cloud,
      _ => StoneCharmStyle.crescent,
    };
  }
}

/// 小兵卫星的石雕材质配色（暖白石灰岩 vs 文艺复兴古法鎏金）。
enum StoneCharmTone {
  /// 白石：温润暖象牙白石灰岩 3D 浮雕
  stone('白石', 'stone'),

  /// 鎏金：文艺复兴古法鎏金 3D 浮雕
  gold('鎏金', 'gold');

  const StoneCharmTone(this._label, this.wireId);

  final String _label;

  /// 显示用的名字（跟着界面语言）。
  String get label => tr(_label);
  final String wireId;

  static StoneCharmTone fromWire(String? raw) {
    for (final v in values) {
      if (v.wireId == raw || v.name == raw) return v;
    }
    return StoneCharmTone.stone;
  }
}

/// 小兵的生命周期类型（Q1 = C：常驻编制 + 任务临时分身混合态）。
enum SubAgentLifecycle {
  /// 常驻小兵：长期编配在组长行星旁环绕，可复用配置与指令。
  persistent('常驻', 'persistent'),

  /// 临时任务兵：组长拆活时临时派出的执行分身，完成后可收起归档，视觉更轻透。
  ephemeral('临时', 'ephemeral');

  const SubAgentLifecycle(this._label, this.wireId);

  final String _label;

  /// 显示用的名字（跟着界面语言）。
  String get label => tr(_label);
  final String wireId;
}

/// 小兵当前的隔离运行状态（支持单兵容错隔离：单个小兵失败不拖垮同组其他小兵）。
enum SubAgentStatus {
  running('执行中'),
  idle('待命'),
  waiting('等确认'),
  done('已完成'),
  paused('已暂停'),
  failed('异常');

  const SubAgentStatus(this._label);

  final String _label;

  /// 显示用的名字（跟着界面语言）。
  String get label => tr(_label);

  bool get isActive => this == SubAgentStatus.running || this == SubAgentStatus.waiting;
}

/// 小兵执行流中的单条折叠步骤/工具记录（参考 duskbot `ActivityRun`：平时收起为安静摘要，点开看详情）。
@immutable
class SubAgentStep {
  const SubAgentStep({
    required this.id,
    required this.title,
    required this.detail,
    required this.atMs,
    this.kind = SubAgentStepKind.tool,
    this.completed = true,
  });

  final String id;
  final String title;
  final String detail;
  final int atMs;
  final SubAgentStepKind kind;
  final bool completed;
}

enum SubAgentStepKind {
  /// 工具调用 / 沙箱动作（默认折叠在活动摘要内，不污染主视线）。
  tool,

  /// 小兵向组长汇报的阶段性结论或产物摘要。
  report,

  /// 人类在小兵面板里直接发出的插话纠偏指令（上下文隔离于组长主聊）。
  humanSteer,
}

/// 一名环绕在某颗组长行星旁边的执行小兵（卫星 Bot）。
@immutable
class SubAgentRecord {
  const SubAgentRecord({
    required this.id,
    required this.parentAgentId,
    required this.name,
    required this.specialty,
    required this.charm,
    this.tone = StoneCharmTone.stone,
    required this.lifecycle,
    required this.status,
    required this.currentAction,
    this.model,
    this.tools = true,
    this.inheritParentBudget = true,
    this.tokenEstimate = 0,
    this.createdAtMs = 0,
    this.steps = const [],
  });

  final String id;

  /// 所属组长行星的 `Agent.id`。
  final String parentAgentId;

  /// 小兵名称（如「检索兵」「核对兵」「速查兵」）。
  final String name;

  /// 职责分工与隔离提示词摘要。
  final String specialty;

  /// 可爱石雕卫星形态（石弯月 / 胖石星 / 石彗星 / 石小云）。
  final StoneCharmStyle charm;

  /// 石雕材质配色（白石 / 鎏金）。
  final StoneCharmTone tone;

  /// 常驻编制小兵 vs 临时任务分身。
  final SubAgentLifecycle lifecycle;

  /// 独立运行状态。
  final SubAgentStatus status;

  /// 当前一句精简动作（用于天穹悬停微标与组长左栏概览）。
  final String currentAction;

  /// 覆盖模型；为空时默认继承组长岗位的轻量模型。
  final String? model;

  /// 是否允许调用沙箱工具。
  final bool tools;

  /// 是否共享并受限于组长日预算与重要度顺位传导。
  final bool inheritParentBudget;

  /// 预估本轮已消耗 Token（供右栏 Inspector 监控）。
  final int tokenEstimate;

  final int createdAtMs;

  /// 隔离在当前小兵会话内的执行步骤与人工纠偏记录。
  final List<SubAgentStep> steps;

  SubAgentRecord copyWith({
    String? name,
    String? specialty,
    StoneCharmStyle? charm,
    StoneCharmTone? tone,
    SubAgentLifecycle? lifecycle,
    SubAgentStatus? status,
    String? currentAction,
    String? model,
    bool clearModel = false,
    bool? tools,
    bool? inheritParentBudget,
    int? tokenEstimate,
    List<SubAgentStep>? steps,
  }) => SubAgentRecord(
    id: id,
    parentAgentId: parentAgentId,
    name: name ?? this.name,
    specialty: specialty ?? this.specialty,
    charm: charm ?? this.charm,
    tone: tone ?? this.tone,
    lifecycle: lifecycle ?? this.lifecycle,
    status: status ?? this.status,
    currentAction: currentAction ?? this.currentAction,
    model: clearModel ? null : (model ?? this.model),
    tools: tools ?? this.tools,
    inheritParentBudget: inheritParentBudget ?? this.inheritParentBudget,
    tokenEstimate: tokenEstimate ?? this.tokenEstimate,
    createdAtMs: createdAtMs,
    steps: steps ?? this.steps,
  );

  /// 预留给未来后端 `spawn_sub_agent` RPC 的建议载荷结构（当前不发送）。
  Map<String, Object?> toPlannedWireJson() => {
    'type': 'spawn_sub_agent',
    'parent_agent_id': parentAgentId,
    'id': id,
    'name': name,
    'specialty': specialty,
    'agent_tier': 'worker',
    'lifecycle': lifecycle.wireId,
    'charm_style': charm.wireId,
    'charm_tone': tone.wireId,
    if (model != null && model!.trim().isNotEmpty) 'model': model!.trim(),
    'tools': tools,
    'inherit_parent_budget': inheritParentBudget,
  };
}

/// 在组长面板里添加小兵时的草稿输入。
@immutable
class CreateSubAgentDraft {
  const CreateSubAgentDraft({
    required this.parentAgentId,
    required this.name,
    required this.charm,
    this.tone = StoneCharmTone.stone,
    this.specialty = '',
    this.lifecycle = SubAgentLifecycle.persistent,
    this.model,
    this.tools = true,
  });

  final String parentAgentId;
  final String name;
  final StoneCharmStyle charm;
  final StoneCharmTone tone;
  final String specialty;
  final SubAgentLifecycle lifecycle;
  final String? model;
  final bool tools;
}

// =============================================================================
// 预留同步接口：小兵生命周期与人类插话纠偏同步端口（当前默认空实现，后端暂不执行）
// =============================================================================

/// 面向未来后端 `spawn_sub_agent` / `update_sub_agent` / `steer_sub_agent` / `delete_sub_agent` 的同步端口。
abstract interface class SubAgentSyncPort {
  Future<void> syncSpawned(SubAgentRecord subAgent);
  Future<void> syncUpdated(SubAgentRecord subAgent);
  Future<void> syncSteered(String subAgentId, String instruction);
  Future<void> syncRemoved(String subAgentId);

  /// 暂停或恢复（m2-spec D-57）。
  Future<void> syncPaused(String subAgentId, {required bool paused});
}

/// 当前阶段默认空实现：所有小兵操作先在前端本地闭环生效，不向主机发未实现的 RPC。
class NoopSubAgentSyncPort implements SubAgentSyncPort {
  const NoopSubAgentSyncPort();

  @override
  Future<void> syncSpawned(SubAgentRecord subAgent) async {}

  @override
  Future<void> syncUpdated(SubAgentRecord subAgent) async {}

  @override
  Future<void> syncSteered(String subAgentId, String instruction) async {}

  @override
  Future<void> syncRemoved(String subAgentId) async {}

  @override
  Future<void> syncPaused(String subAgentId, {required bool paused}) async {}
}
