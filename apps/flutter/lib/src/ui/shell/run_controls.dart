// 主员工的叫停、暂停入口（m2-spec D-49、D-57，issue #231）。
//
// - 对话输入区：员工正在做一轮时，发送按钮左边多一个“叫停本轮”。点第一下变成“确认叫停”，
//   3 秒内再点一下才发出去，免得误触把排着的消息一起清掉。
// - 三栏工作窗顶栏：暂停 / 恢复开关。麾下有主机上的执行小兵时，点开先选“只他自己”还是“连同小兵”。
//
// 结果都以主机推回来的 `turn_cancelled`、`agent_pause_changed` 为准，这里不先改界面。

import 'dart:async';

import 'package:flutter/material.dart';

import '../../l10n/l10n.dart';
import '../../protocol/client.dart' show RequestError;
import '../common.dart';
import 'agent_sheet.dart' show GlassIconButton;
import 'tokens.dart';

/// 暂停着的员工在顶栏状态胶囊里的颜色：中性灰，和红黄绿都分得开。
const pausedLabelColor = Color(0xFF6E6E73);

/// 输入区里的“叫停本轮”按钮。两下确认：第一下变红显示“确认叫停”，3 秒内不点就退回。
class ComposerStopButton extends StatefulWidget {
  const ComposerStopButton({super.key, required this.agentId});

  final String agentId;

  @override
  State<ComposerStopButton> createState() => _ComposerStopButtonState();
}

class _ComposerStopButtonState extends State<ComposerStopButton> {
  bool _armed = false;
  bool _busy = false;
  Timer? _disarm;

  @override
  void dispose() {
    _disarm?.cancel();
    super.dispose();
  }

  @override
  void didUpdateWidget(covariant ComposerStopButton old) {
    super.didUpdateWidget(old);
    if (old.agentId != widget.agentId) _reset();
  }

  void _reset() {
    _disarm?.cancel();
    _armed = false;
  }

  Future<void> _tap() async {
    if (_busy) return;
    if (!_armed) {
      setState(() => _armed = true);
      _disarm?.cancel();
      _disarm = Timer(const Duration(seconds: 3), () {
        if (mounted) setState(() => _armed = false);
      });
      return;
    }
    final state = AppScope.read(context);
    setState(() {
      _reset();
      _busy = true;
    });
    try {
      // 输入区只停这位员工自己；连同小兵一起停在顶栏的暂停菜单里，或小兵面板的“全停”。
      await state.stopAgent(widget.agentId);
    } on RequestError catch (e) {
      if (mounted) showError(context, tr('叫停失败：{e}', {'e': e}));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final s = Shell.of(context);
    final fg = _armed ? Colors.white : s.danger;
    return Tooltip(
      message: _armed ? tr('再点一下叫停：这一轮停下，排着的消息也清掉') : tr('叫停本轮'),
      child: Material(
        key: const ValueKey('composer-stop'),
        color: _armed ? s.danger : s.danger.withValues(alpha: 0.12),
        shape: const StadiumBorder(),
        child: InkWell(
          customBorder: const StadiumBorder(),
          onTap: _busy ? null : _tap,
          child: AnimatedSize(
            duration: Motion.fast,
            curve: Motion.curve,
            child: SizedBox(
              height: 32,
              child: Padding(
                padding: EdgeInsets.symmetric(horizontal: _armed ? 12 : 8),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Icon(Icons.stop_rounded, size: 18, color: fg),
                    if (_armed) ...[
                      const SizedBox(width: 4),
                      Text(
                        tr('确认叫停'),
                        style: TextStyle(fontSize: 12.5, fontWeight: FontWeight.w600, color: fg),
                      ),
                    ],
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// 顶栏的暂停 / 恢复开关。麾下有主机上的小兵时先弹菜单选要不要连带。
class AgentPauseButton extends StatefulWidget {
  const AgentPauseButton({super.key, required this.agentId});

  final String agentId;

  @override
  State<AgentPauseButton> createState() => _AgentPauseButtonState();
}

class _AgentPauseButtonState extends State<AgentPauseButton> {
  bool _busy = false;

  Future<void> _set({required bool paused, required bool cascade}) async {
    final state = AppScope.read(context);
    setState(() => _busy = true);
    try {
      await state.setAgentPaused(widget.agentId, paused: paused, cascade: cascade);
    } on RequestError catch (e) {
      if (mounted) {
        showError(context, paused ? tr('暂停失败：{e}', {'e': e}) : tr('恢复失败：{e}', {'e': e}));
      }
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _tap(bool paused, bool withSubs) async {
    final target = !paused;
    if (!withSubs) return _set(paused: target, cascade: false);
    final box = context.findRenderObject() as RenderBox?;
    if (box == null) return;
    final origin = box.localToGlobal(Offset(0, box.size.height + 4));
    final s = Shell.of(context);
    final choice = await showMenu<bool>(
      context: context,
      color: s.menu,
      position: RelativeRect.fromLTRB(origin.dx, origin.dy, origin.dx + box.size.width, origin.dy),
      items: [
        PopupMenuItem(
          key: const ValueKey('agent-pause-self'),
          value: false,
          child: Text(target ? tr('只暂停他自己') : tr('只恢复他自己')),
        ),
        PopupMenuItem(
          key: const ValueKey('agent-pause-cascade'),
          value: true,
          child: Text(target ? tr('连同麾下小兵一起暂停') : tr('连同麾下小兵一起恢复')),
        ),
      ],
    );
    if (choice == null || !mounted) return;
    await _set(paused: target, cascade: choice);
  }

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final paused = state.pausedAgents.containsKey(widget.agentId);
    final withSubs = state.hasHostSubAgents(widget.agentId);
    final by = state.pausedAgents[widget.agentId];
    return KeyedSubtree(
      key: const ValueKey('agent-pause'),
      child: GlassIconButton(
        icon: paused ? Icons.play_arrow_rounded : Icons.pause_rounded,
        tooltip: paused ? tr('{by} 暂停了，点这里恢复，排着的接着做', {'by': by ?? ''}) : tr('暂停：这一轮先停下，之后来的消息排着'),
        active: paused,
        onPressed: !state.connected || _busy ? null : () => _tap(paused, withSubs),
      ),
    );
  }
}
