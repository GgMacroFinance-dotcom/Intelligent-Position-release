// 星球重要度缩放、AI 资源分配顺位，和模型端点满了时谁先用的反馈（2026-11-27 预留，2026-11-28 接上主机）。
//
// =============================================================================
// 【和主机的对接（m2-spec D-47，backlog F-23 ④）】
// =============================================================================
// 1. 交互与物理维度（与 orbit.dart 的三条轨道正交）：
//    - 离太阳远近（轨道 0/1/2）= 紧急度（何时做）；
//    - 星球体积大小（滚轮缩放 / 三栏左栏调节）= 重要度权重（0.0..1.0，冲突时谁先上）。
//    - 太阳（幕僚长）是总调度中枢，不参与普通员工之间的大小缩放与顺位竞争。
//
// 2. 已接上：
//    - 人调的重要度存在主机上（`list_agent_importance`、`set_agent_importance`、`clear_agent_importance`，
//      事件 `agent_importance_changed`），各设备共用、重启后还在；旧主机没有这些请求时只留在本机。
//      [ImportanceSyncPort] 的真实现在 `app_state.dart`。
//    - 主机上每个模型端点满了时按重要度排队：协调员先，等了两分钟的其次，再按重要度，最后先来后到；
//      人没调过的按 50% 算（这里按任务负荷算出的“自动大小”只在星图上用，主机不知道）。
//    - 协调员的同事名单里写上人调过的重要度（取整到 10%），派活时参考。
//    - 排队的样子以 `resource_contention` 事件推来（`list_resource_contention` 连上时拉一次），
//      [LiveContentionFeed] 收着，天穹顶上和员工三栏窗口的重要度卡片里显示。
//
// 3. 第二步（主机已做，m2-spec D-55）：
//    - 岗位今天花到每日预算的 80% 算紧张：要升级的那一轮，只有协调员和重要度 ≥ 70% 的员工还用升级模型，
//      其余退回默认模型（主机自己按人调的重要度判断，App 不用发什么）；
//    - 岗位预算用满时主机推 `role_budget_cap`，这个岗位的员工都是 [ResourceQueueDisposition.paused]，
//      天穹顶上的提示条写“停着：…”，员工三栏窗口的重要度卡片写停下的原因；预算又够用时主机推空队伍收起。
//
// 4. 第三步（主机已做，m2-spec D-62）：
//    - 模型端点限流（429）时主机推 `rate_limited`（这里叫 [ResourceContentionKind.modelRateLimit]），等着重试的
//      员工是 [ResourceQueueDisposition.retrying]；拿到回复就收起。
//    - 预算紧张、这一轮退回默认模型时推 `budget_downgrade`，被退回的员工是 [ResourceQueueDisposition.downgraded]，
//      这一轮结束就收起。
//
// 5. 还没做：共享预算见底、共享工具争用的反馈（[ResourceContentionKind] 里已经留了名字）。
// =============================================================================

import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';

import '../../l10n/l10n.dart';
import '../../star_map.dart' show BotBody;

/// 轨道上单颗员工星球的最小/最大逻辑球径（太阳为 50px，放大到顶 48px 仍克制在太阳之下）。
const double planetMinOrbitRadius = 18.0;
const double planetMaxOrbitRadius = 48.0;

/// 将重要度（0.0..1.0）映射为天穹轨道上的统一球体逻辑半径（18px..48px）。
///
/// 系统自动算出的重要度与用户手动滚轮/按钮调节共用同一条严格单调曲线，保证首次缩放零跳变。
double planetOrbitRadius(double importance) =>
    planetMinOrbitRadius + importance.clamp(0.0, 1.0) * (planetMaxOrbitRadius - planetMinOrbitRadius);

/// 将 0.0..1.0 重要度换算为整数百分比（0..100），供微提示与三栏左侧控件展示。
int importancePercent(double importance) => (importance.clamp(0.0, 1.0) * 100).round();

/// 某位员工被用户手动调节重要度（放大/缩小星球）的覆盖记录。
@immutable
class PlanetImportanceOverride {
  const PlanetImportanceOverride({required this.agentId, required this.importance, required this.updatedAtMs});

  final String agentId;

  /// 手动重要度权重（0.0 = 最小/低优 .. 1.0 = 最大/最高优）。
  final double importance;

  /// 最近一次手动调节的毫秒时间戳（Unix ms），用于同权重时的确定性顺位裁决。
  final int updatedAtMs;

  int get percent => importancePercent(importance);

  PlanetImportanceOverride copyWith({double? importance, int? updatedAtMs}) => PlanetImportanceOverride(
    agentId: agentId,
    importance: (importance ?? this.importance).clamp(0.0, 1.0),
    updatedAtMs: updatedAtMs ?? this.updatedAtMs,
  );

  Map<String, Object?> toJson() => {
    'agent_id': agentId,
    'importance': double.parse(importance.toStringAsFixed(4)),
    'updated_at_ms': updatedAtMs,
  };

  /// `set_agent_importance` 请求的样子（真的请求由 `protocol/client.dart` 拼）。
  Map<String, Object?> toPlannedWireJson() => {
    'type': 'set_agent_importance',
    'agent_id': agentId,
    'importance': double.parse(importance.toStringAsFixed(4)),
    'updated_at_ms': updatedAtMs,
  };

  static PlanetImportanceOverride? fromJson(Map<String, Object?> json) {
    final id = json['agent_id'];
    final raw = json['importance'];
    if (id is! String || id.isEmpty || raw is! num || raw.isNaN) return null;
    final at = json['updated_at_ms'];
    return PlanetImportanceOverride(
      agentId: id,
      importance: raw.toDouble().clamp(0.0, 1.0),
      updatedAtMs: at is int ? at : 0,
    );
  }

  @override
  bool operator ==(Object other) =>
      other is PlanetImportanceOverride &&
      other.agentId == agentId &&
      (other.importance - importance).abs() < 1e-6 &&
      other.updatedAtMs == updatedAtMs;

  @override
  int get hashCode => Object.hash(agentId, importance.toStringAsFixed(4), updatedAtMs);
}

/// 重要度档位（供未来 AI 配额倾斜、模型升级准入与界面状态说明统一引用）。
enum PriorityTier {
  /// 核心最高优（>= 75%）：资源争用时最先拿槽位，优先保留 `model.escalate` 资格。
  critical('核心优先'),

  /// 重点保障（45%..74%）：常规高优执行，预算紧张时优先保障。
  elevated('重点保障'),

  /// 标准均衡（20%..44%）：按默认策略分配算力与预算。
  standard('标准分配'),

  /// 后台顺延（< 20%）：资源充足时照常运行，冲突时优先让位于大星球。
  deferred('紧张时退让');

  const PriorityTier(this._label);

  final String _label;

  /// 显示用的名字（跟着界面语言）。
  String get label => tr(_label);

  static PriorityTier fromImportance(double importance) {
    final v = importance.clamp(0.0, 1.0);
    if (v >= 0.75) return PriorityTier.critical;
    if (v >= 0.45) return PriorityTier.elevated;
    if (v >= 0.20) return PriorityTier.standard;
    return PriorityTier.deferred;
  }
}

/// 单颗星球经 [PriorityAllocator] 计算后的实时顺位与预留 AI 配额分配结果。
@immutable
class PriorityAllocation {
  const PriorityAllocation({
    required this.agentId,
    required this.rank,
    required this.effectiveImportance,
    required this.manual,
    required this.orbitTrackId,
    required this.resourceShare,
    required this.tier,
  });

  final String agentId;

  /// 全队资源优先顺位（从 1 开始，#1 最优先）。
  final int rank;

  /// 当前生效的综合重要度（0.0..1.0；手动覆盖优先于系统自动计算）。
  final double effectiveImportance;

  /// true 表示由用户手动放大/缩小指定；false 表示系统按任务负荷与预算自动推算。
  final bool manual;

  /// 所在轨道编号（0 内环 / 1 中环 / 2 外环），同重要度时作为次级破平维度。
  final int orbitTrackId;

  /// 归一化后的理论资源配额占比（全队之和为 1.0，供未来预算池与并发槽加权分配消费）。
  final double resourceShare;

  /// 对应的资源分配策略档位。
  final PriorityTier tier;
}

/// 全队所有非太阳星球在某一时刻的确定性顺位快照。
@immutable
class PrioritySnapshot {
  const PrioritySnapshot({required this.ordered, required this.byAgent});

  /// 按资源优先顺位从高到低（#1 -> #N）排列的完整列表。
  final List<PriorityAllocation> ordered;

  /// 按 `agentId` 快速查表。
  final Map<String, PriorityAllocation> byAgent;

  PriorityAllocation? of(String agentId) => byAgent[agentId];
}

/// 预留的 AI 资源分配与先后顺位计算器（纯函数、无副作用、确定性可复现）。
///
/// 排序破平优先级（从高到低）：
/// 1. 有效重要度 `effectiveImportance` 更高（放大后的星球直接跃升顺位）；
/// 2. 所在轨道更靠内（0 内环 > 1 中环 > 2 外环）；
/// 3. 手动调权优先于自动计算；同为手动调权时，最近一次调权（`updatedAtMs` 更新）优先；
/// 4. 实时紧急度 `urgency` 更高；
/// 5. `agent.id` 字典序兜底，保证跨端结果绝对一致。
class PriorityAllocator {
  const PriorityAllocator._();

  /// 保底权重系数，避免 0% 重要度星球在资源宽松时分到 0 算力。
  static const double _weightFloor = 0.15;

  static PrioritySnapshot compute({
    required List<BotBody> bodies,
    Map<String, int> trackByAgent = const {},
    Map<String, PlanetImportanceOverride> overrides = const {},
  }) {
    if (bodies.isEmpty) {
      return const PrioritySnapshot(ordered: [], byAgent: {});
    }

    final entries =
        <({BotBody body, double imp, bool manual, int trackId, int updatedAtMs})>[
          for (final b in bodies)
            () {
              final ov = overrides[b.agent.id];
              final imp = (ov?.importance ?? b.importance).clamp(0.0, 1.0);
              return (
                body: b,
                imp: imp,
                manual: ov != null,
                trackId: (trackByAgent[b.agent.id] ?? 2).clamp(0, 2),
                updatedAtMs: ov?.updatedAtMs ?? 0,
              );
            }(),
        ]..sort((a, b) {
          final impDiff = b.imp - a.imp;
          if (impDiff.abs() > 1e-4) return impDiff > 0 ? 1 : -1;
          final trackCmp = a.trackId.compareTo(b.trackId);
          if (trackCmp != 0) return trackCmp;
          if (a.manual != b.manual) return a.manual ? -1 : 1;
          final atCmp = b.updatedAtMs.compareTo(a.updatedAtMs);
          if (atCmp != 0) return atCmp;
          final urgCmp = b.body.urgency.compareTo(a.body.urgency);
          if (urgCmp != 0) return urgCmp;
          return a.body.agent.id.compareTo(b.body.agent.id);
        });

    // 柔和非线性加权（1.25 次幂）：让放大的高优星球更清晰地获得资源倾斜，同时保留保底权重。
    final rawWeights = [for (final e in entries) _weightFloor + math.pow(e.imp, 1.25).toDouble()];
    final totalWeight = rawWeights.fold<double>(0.0, (sum, w) => sum + w);

    final ordered = <PriorityAllocation>[];
    final byAgent = <String, PriorityAllocation>{};
    for (var i = 0; i < entries.length; i++) {
      final e = entries[i];
      final alloc = PriorityAllocation(
        agentId: e.body.agent.id,
        rank: i + 1,
        effectiveImportance: e.imp,
        manual: e.manual,
        orbitTrackId: e.trackId,
        resourceShare: totalWeight > 0 ? rawWeights[i] / totalWeight : 1.0 / entries.length,
        tier: PriorityTier.fromImportance(e.imp),
      );
      ordered.add(alloc);
      byAgent[alloc.agentId] = alloc;
    }
    return PrioritySnapshot(ordered: List.unmodifiable(ordered), byAgent: Map.unmodifiable(byAgent));
  }
}

// =============================================================================
// 传导接口 1：重要度同步端口（真实现在 app_state.dart，m2-spec D-47）
// =============================================================================

/// 把人调的重要度交给主机（`set_agent_importance` / `clear_agent_importance`）的同步接口。
abstract interface class ImportanceSyncPort {
  /// 用户通过滚轮（防抖停手后）或三栏左侧控件调整了某颗星球的重要度。
  Future<void> syncOverride(PlanetImportanceOverride override);

  /// 用户点击复位，恢复由系统按任务负荷与预算自动计算该星球重要度。
  Future<void> clearOverride(String agentId);
}

/// 空实现：不向主机发送任何请求，只留在本机（测试用）。
class NoopImportanceSyncPort implements ImportanceSyncPort {
  const NoopImportanceSyncPort();

  @override
  Future<void> syncOverride(PlanetImportanceOverride override) async {}

  @override
  Future<void> clearOverride(String agentId) async {}
}

// =============================================================================
// 反馈接口 2：资源争用时的先后顺序（主机 `resource_contention` 推送，m2-spec D-47）
// =============================================================================

/// 触发资源先后顺序调度的冲突类型。主机推 [concurrencyCap]、[roleBudgetCap]、[modelRateLimit]、[budgetDowngrade]，
/// 其余的名字先留着。
enum ResourceContentionKind {
  /// 全局并发执行槽位已满。
  concurrencyCap,

  /// 上游模型接口触发速率限制（429 / RPM / TPM）。
  modelRateLimit,

  /// 团队共享日预算池紧张。
  sharedBudgetPool,

  /// 单个岗位每日预算触顶。
  roleBudgetCap,

  /// 共享工具（如浏览器/MCP 会话）并发争用。
  sharedToolSlot,

  /// 岗位预算紧张，要升级的这一轮退回默认模型（m2-spec D-62）。
  budgetDowngrade,
}

/// 资源冲突发生时，队列中单颗星球的裁决结果。
enum ResourceQueueDisposition {
  /// 高顺位：优先放行执行或保留强模型资格。
  prioritized,

  /// 排队等待：因顺位靠后暂缓执行，待前序星球释放资源。
  queued,

  /// 降级执行：退回默认轻量模型或收紧上下文配额以继续运行。
  downgraded,

  /// 暂停：预算见底或显式让行。
  paused,

  /// 等着重试：模型端点限流了（m2-spec D-62）。
  retrying,
}

/// 冲突队列中的单条员工记录（解释“排第几位、让给了谁、为什么”）。
@immutable
class ResourceQueueEntry {
  const ResourceQueueEntry({
    required this.agentId,
    required this.rank,
    required this.effectiveImportance,
    required this.disposition,
    this.waitingBehindAgentId,
    required this.reason,
  });

  final String agentId;
  final int rank;
  final double effectiveImportance;
  final ResourceQueueDisposition disposition;
  final String? waitingBehindAgentId;
  final String reason;
}

/// 一次资源分配冲突的完整反馈快照（天穹顶上的排队提示和员工三栏窗口的重要度卡片用）。
@immutable
class ResourceContentionSnapshot {
  const ResourceContentionSnapshot({
    required this.kind,
    required this.occurredAtMs,
    required this.summary,
    required this.queue,
    this.source = '',
  });

  final ResourceContentionKind kind;

  /// 争的是哪一份资源，如模型端点名；同一份资源的新快照换掉旧的。
  final String source;
  final int occurredAtMs;
  final String summary;
  final List<ResourceQueueEntry> queue;
}

/// 接主机 `resource_contention` 推送的反馈订阅端口。
abstract interface class ContentionFeedbackPort {
  /// 当前正在发生的资源冲突快照；无冲突时为 null。
  ResourceContentionSnapshot? get current;

  /// 资源冲突状态变更流（WebSocket 事件推送）。
  Stream<ResourceContentionSnapshot?> get updates;
}

/// 按来源（模型端点）记着现在有人排队的快照（m2-spec D-47）。新快照换掉同一来源的旧快照，
/// `queue` 为空的快照表示这个来源不挤了。
class LiveContentionFeed implements ContentionFeedbackPort {
  final _bySource = <String, ResourceContentionSnapshot>{};
  final _updates = StreamController<ResourceContentionSnapshot?>.broadcast();

  /// 现在有人排队的全部来源，最近变的在前。
  List<ResourceContentionSnapshot> get active =>
      _bySource.values.toList()..sort((a, b) => b.occurredAtMs.compareTo(a.occurredAtMs));

  /// 最近变的那个来源；都不挤时为 null。
  @override
  ResourceContentionSnapshot? get current {
    final all = active;
    return all.isEmpty ? null : all.first;
  }

  @override
  Stream<ResourceContentionSnapshot?> get updates => _updates.stream;

  /// 这位员工在哪个来源的队伍里排队（不含正在用的），找不到时为 null。
  ({ResourceContentionSnapshot snapshot, ResourceQueueEntry entry})? queuedFor(String agentId) {
    for (final s in active) {
      for (final e in s.queue) {
        if (e.agentId == agentId && e.disposition == ResourceQueueDisposition.queued) {
          return (snapshot: s, entry: e);
        }
      }
    }
    return null;
  }

  /// 这位员工因为哪个来源停着（岗位预算用满，D-55），找不到时为 null。
  ({ResourceContentionSnapshot snapshot, ResourceQueueEntry entry})? pausedFor(String agentId) =>
      _find(agentId, {ResourceQueueDisposition.paused});

  /// 这位员工这一轮受了什么影响：端点限流在等重试，或者预算紧张退回默认模型（D-62）；没有时为 null。
  ({ResourceContentionSnapshot snapshot, ResourceQueueEntry entry})? affectedFor(String agentId) =>
      _find(agentId, {ResourceQueueDisposition.retrying, ResourceQueueDisposition.downgraded});

  ({ResourceContentionSnapshot snapshot, ResourceQueueEntry entry})? _find(
    String agentId,
    Set<ResourceQueueDisposition> wanted,
  ) {
    for (final s in active) {
      for (final e in s.queue) {
        if (e.agentId == agentId && wanted.contains(e.disposition)) {
          return (snapshot: s, entry: e);
        }
      }
    }
    return null;
  }

  /// 收到一个来源的新快照。
  void apply(ResourceContentionSnapshot snapshot) {
    if (snapshot.queue.isEmpty) {
      _bySource.remove(snapshot.source);
    } else {
      _bySource[snapshot.source] = snapshot;
    }
    _emit(current);
  }

  /// 连上时整个换掉（主机只给现在有人排队的）。
  void replaceAll(Iterable<ResourceContentionSnapshot> snapshots) {
    _bySource
      ..clear()
      ..addEntries([
        for (final s in snapshots)
          if (s.queue.isNotEmpty) MapEntry(s.source, s),
      ]);
    _emit(current);
  }

  /// 断开或换主机时清空。
  void clear() {
    if (_bySource.isEmpty) return;
    _bySource.clear();
    _emit(null);
  }

  void _emit(ResourceContentionSnapshot? snapshot) {
    if (!_updates.isClosed) _updates.add(snapshot);
  }

  /// 不再用时关掉推送流。
  Future<void> close() => _updates.close();
}

/// 空实现：没有任何冲突（测试用）。
class NoopContentionFeedbackPort implements ContentionFeedbackPort {
  const NoopContentionFeedbackPort();

  @override
  ResourceContentionSnapshot? get current => null;

  @override
  Stream<ResourceContentionSnapshot?> get updates => const Stream<ResourceContentionSnapshot?>.empty();
}
