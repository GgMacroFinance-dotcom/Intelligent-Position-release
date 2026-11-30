// 对话：对话列表、消息（员工回复按 Markdown，流式显示）、输入框。
// 宽屏上列表和对话左右并排，窄屏上点开对话推进新的一屏。

import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../app_state.dart';
import '../l10n/l10n.dart';
import '../attachments.dart';
import '../protocol/client.dart';
import '../protocol/models.dart';
import 'common.dart';
import 'inbox_page.dart' show ApprovalCard;
import 'shell/tokens.dart';

/// 列表和对话并排的最小宽度。
const double kWideChat = 840;

class ChatPage extends StatefulWidget {
  const ChatPage({
    super.key,
    required this.active,
    required this.threadOpen,
    required this.onOpenThread,
    required this.onNewChat,
    required this.onShowDetail,
    required this.onBack,
  });

  final bool active;
  final bool threadOpen;
  final void Function(String threadId) onOpenThread;
  final VoidCallback onNewChat;
  final VoidCallback onShowDetail;
  final VoidCallback onBack;

  @override
  State<ChatPage> createState() => _ChatPageState();
}

class _ChatPageState extends State<ChatPage> {
  final _navigator = GlobalKey<NavigatorState>();
  static const _detail = ValueKey('thread-detail');

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, box) {
        final split = box.maxWidth >= kWideChat;
        final list = ThreadList(onOpen: widget.onOpenThread, onNew: widget.onNewChat);
        return Row(
          children: [
            if (split) ...[SizedBox(width: 320, child: list), const VerticalDivider(width: 1)],
            Expanded(
              child: NavigatorPopHandler<void>(
                enabled: widget.active,
                onPopWithResult: (_) {
                  if (widget.active) _navigator.currentState!.maybePop();
                },
                child: Navigator(
                  key: _navigator,
                  requestFocus: widget.active,
                  onDidRemovePage: (page) {
                    if (page.key == _detail && !split && widget.threadOpen) widget.onBack();
                  },
                  pages: [
                    if (!split)
                      MaterialPage<void>(
                        key: const ValueKey('thread-list'),
                        child: Material(child: list),
                      ),
                    if (split || widget.threadOpen)
                      MaterialPage<void>(
                        key: _detail,
                        child: Focus(
                          canRequestFocus: false,
                          onFocusChange: (focused) {
                            if (focused && widget.active && !widget.threadOpen) widget.onShowDetail();
                          },
                          child: Material(child: ThreadScreen(compact: !split)),
                        ),
                      ),
                  ],
                ),
              ),
            ),
          ],
        );
      },
    );
  }
}

class ThreadList extends StatelessWidget {
  const ThreadList({super.key, required this.onOpen, required this.onNew});

  final void Function(String threadId) onOpen;
  final VoidCallback onNew;

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final theme = Theme.of(context);
    return ListView.builder(
      itemCount: state.threads.length + 1,
      itemBuilder: (context, i) {
        if (i == 0) {
          return ListTile(
            leading: const Icon(Icons.add),
            title: Text(tr('新对话')),
            selected: state.threadId == null,
            onTap: onNew,
          );
        }
        final t = state.threads[i - 1];
        return ListTile(
          title: Text(t.preview ?? tr('（无文字）'), maxLines: 2, overflow: TextOverflow.ellipsis),
          subtitle: Text(
            tr('{time} · {messageCount} 条', {'time': formatTime(t.lastAtMs), 'messageCount': t.messageCount}),
            style: TextStyle(color: theme.hintColor),
          ),
          selected: t.threadId == state.threadId,
          onTap: () => onOpen(t.threadId),
        );
      },
    );
  }
}

/// 分栏只改变标题和列表，同一条详情路由保留滚动位置、输入法和草稿。
class ThreadScreen extends StatelessWidget {
  const ThreadScreen({super.key, required this.compact});

  final bool compact;

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final id = state.threadId;
    final agent = id == null ? null : state.threadAgent[id];
    return Column(
      children: [
        if (compact)
          AppBar(
            primary: false,
            title: Text(id == null ? tr('新对话') : (agent == null ? tr('对话') : state.agentName(agent))),
          ),
        const Expanded(child: ThreadView()),
      ],
    );
  }
}

class ThreadView extends StatefulWidget {
  const ThreadView({super.key, this.fixedAgentId, this.onOpenThread});

  /// 固定发给某一位员工时传入（比如点星球打开的单员工面板）：隐藏输入框里多余的“发给谁”下拉。
  final String? fixedAgentId;

  /// 对话里嵌着的审批卡片若需要跳去别的对话时调；不传时只在当前对话里直接点选。
  final void Function(String threadId)? onOpenThread;

  @override
  State<ThreadView> createState() => _ThreadViewState();
}

class _ThreadViewState extends State<ThreadView> {
  final _scroll = ScrollController();

  /// 渲染过的消息按 id 缓存：消息写进存储后不再变，流式输出时每来一段文字就重建一次，
  /// 同一个 Widget 实例 Flutter 会跳过，不用把整段对话的 Markdown 重新解析（和网页控制台一样）。
  final _cache = <String, Widget>{};

  @override
  void dispose() {
    _scroll.dispose();
    super.dispose();
  }

  Widget _message(AppState state, Message m) {
    final who = switch (m.author) {
      HumanAuthor(:final name) => name,
      AgentAuthor(:final agentId) => state.agentName(agentId),
      SystemAuthor() => tr('系统'),
    };
    // 员工名单晚于消息加载时显示名会变，所以名字也算进缓存的键。
    final key = '${m.id}\u0000$who';
    if (_cache.length > 2000) _cache.clear();
    return _cache[key] ??= MessageTile(key: ValueKey(m.id), message: m, who: who);
  }

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final id = state.threadId;
    final fixed = widget.fixedAgentId;
    final threadApprovals = id == null
        ? const <Approval>[]
        : state.pendingApprovals.where((a) => a.subjectThreadId == id).toList();
    final items = <Widget>[
      for (final m in state.messages) _message(state, m),
      for (final MapEntry(key: agentId, value: text) in state.drafts.entries)
        if (id == null || state.threadAgent[id] == null || state.threadAgent[id] == agentId)
          _Bubble(
            who: state.agentName(agentId),
            note: tr('正在输入…'),
            child: MessageMarkdown(text, reportHint: agentId),
          ),
      for (final a in threadApprovals)
        Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: Sizes.cardMax),
            child: ApprovalCard(
              key: ValueKey('thread-approval-${a.id}'),
              approval: a,
              hideThreadLink: true,
              onOpenThread: widget.onOpenThread ?? state.openThread,
            ),
          ),
        ),
      if (id != null && state.turnNote[id] != null)
        Padding(
          padding: const EdgeInsets.symmetric(vertical: 8),
          child: Text(state.turnNote[id]!, style: TextStyle(color: Theme.of(context).hintColor, fontSize: 13)),
        ),
    ];
    final emptyHint = id != null
        ? ''
        : fixed != null
        ? tr('写点什么给 {name}，开始新对话。', {'name': state.agentName(fixed)})
        : (state.agents.isEmpty ? tr('主机上没有数字员工。') : tr('选一位员工，或者交给自动分派，开始新对话。'));
    return Column(
      children: [
        if (id != null && state.memoryOff != null) ThreadMemoryBar(threadId: id, off: state.memoryOff!.contains(id)),
        Expanded(
          child: items.isEmpty
              ? EmptyHint(emptyHint)
              // 倒过来排：最新的在底部，来了新内容自动停在底部，往上翻时不会被拽下来。
              : ListView.builder(
                  controller: _scroll,
                  reverse: true,
                  padding: const EdgeInsets.fromLTRB(12, 12, 12, 4),
                  itemCount: items.length,
                  itemBuilder: (context, i) => items[items.length - 1 - i],
                ),
        ),
        Composer(fixedAgentId: fixed),
      ],
    );
  }
}

/// 对话顶上的一行：这个对话进不进岗位记忆；“管理”权限的设备能关掉、重新打开（和控制台一样）。
class ThreadMemoryBar extends StatefulWidget {
  const ThreadMemoryBar({super.key, required this.threadId, required this.off});

  final String threadId;
  final bool off;

  @override
  State<ThreadMemoryBar> createState() => _ThreadMemoryBarState();
}

class _ThreadMemoryBarState extends State<ThreadMemoryBar> {
  bool _busy = false;

  Future<void> _toggle() async {
    final state = AppScope.read(context);
    if (!widget.off) {
      final ok = await showDialog<bool>(
        context: context,
        builder: (context) => AlertDialog(
          title: Text(tr('不让这个对话进记忆？')),
          content: Text(tr('这个对话已经提炼进岗位记忆的内容会被抹掉，以后也不再提炼。随时可以重新打开。')),
          actions: [
            TextButton(onPressed: () => Navigator.pop(context, false), child: Text(tr('取消'))),
            FilledButton(onPressed: () => Navigator.pop(context, true), child: Text(tr('不让它进记忆'))),
          ],
        ),
      );
      if (ok != true || !mounted) return;
    }
    setState(() => _busy = true);
    try {
      await state.setThreadMemory(widget.threadId, enabled: widget.off);
    } on RequestError catch (e) {
      if (mounted) showError(context, tr('操作失败：{e}', {'e': e}));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 4, 8, 0),
      child: Row(
        children: [
          Icon(widget.off ? Icons.memory_outlined : Icons.memory, size: 16, color: theme.hintColor),
          const SizedBox(width: 8),
          Expanded(
            child: Text(
              widget.off ? tr('这个对话不进岗位记忆。') : tr('岗位开了记忆时，这个对话闲置后会被提炼进岗位记忆。'),
              style: TextStyle(color: theme.hintColor, fontSize: 13),
            ),
          ),
          // 开关记忆要“管理”权限。
          if (state.isAdmin)
            TextButton(
              onPressed: _busy || !state.connected ? null : _toggle,
              child: Text(widget.off ? tr('重新打开') : tr('不让它进记忆')),
            ),
        ],
      ),
    );
  }
}

class MessageTile extends StatelessWidget {
  const MessageTile({super.key, required this.message, required this.who});

  final Message message;
  final String who;

  @override
  Widget build(BuildContext context) {
    final m = message;
    final time = formatTime(m.atMs);
    return switch (m.body) {
      // 人写的消息照原样显示；员工和系统的消息按 Markdown 渲染。
      TextBody(:final text, :final attachments) => _Bubble(
        who: who,
        note: time,
        human: m.author is HumanAuthor,
        child: _withAttachments(
          text.isEmpty && attachments.isNotEmpty
              ? null
              : switch (m.author) {
                  HumanAuthor() => SelectableText(text, style: TextStyle(color: Shell.of(context).bubbleUserInk)),
                  AgentAuthor(:final agentId) => MessageMarkdown(text, reportHint: agentId),
                  SystemAuthor() => MessageMarkdown(text),
                },
          attachments,
        ),
      ),
      ToolCallBody(:final name, :final input) => _Folded(
        title: tr('调用工具 {name}', {'name': name}),
        text: _pretty(input),
      ),
      ToolResultBody(:final ok, :final output) => _Folded(
        title: ok ? tr('工具结果') : tr('工具失败'),
        text: output,
        failed: !ok,
      ),
      SummaryBody(:final text) => _Folded(title: tr('较早的对话已压缩成摘要'), text: text),
      UnknownBody(:final kind) => _Folded(title: tr('（这个 App 还不认识的消息：{kind}）', {'kind': kind}), text: ''),
    };
  }

  /// 文字下面列附件（m2-spec D-51）：图片显示缩略图，别的显示名字和大小。只有附件、没写字时只列附件。
  static Widget _withAttachments(Widget? text, List<Attachment> attachments) {
    if (attachments.isEmpty) return text ?? const SizedBox.shrink();
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        if (text != null) ...[text, const SizedBox(height: 8)],
        Wrap(
          spacing: 6,
          runSpacing: 6,
          children: [for (final a in attachments) _AttachmentView(key: ValueKey('attachment-${a.id}'), attachment: a)],
        ),
      ],
    );
  }

  static String _pretty(Object? input) {
    if (input is String) return input;
    try {
      return const JsonEncoder.withIndent('  ').convert(input);
    } catch (_) {
      return '$input';
    }
  }
}

/// 消息里的一个附件：图片是缩略图，点开看大图；别的是名字和大小。删掉了的（m2-spec D-61）只写“附件已删除”。
/// 管理设备上长按（桌面上右键）能删。
class _AttachmentView extends StatelessWidget {
  const _AttachmentView({super.key, required this.attachment});

  final Attachment attachment;

  Future<void> _delete(BuildContext context) async {
    final a = attachment;
    final ok = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(tr('删除附件')),
        content: Text(tr('删掉「{name}」？主机上的内容和转出来的文字都会清掉，放进员工工作目录的副本也删掉；消息里只留文件名。删了找不回来。', {'name': a.name})),
        actions: [
          TextButton(onPressed: () => Navigator.pop(context, false), child: Text(tr('取消'))),
          FilledButton(
            key: const ValueKey('confirm-delete-attachment'),
            onPressed: () => Navigator.pop(context, true),
            child: Text(tr('删除')),
          ),
        ],
      ),
    );
    if (ok != true || !context.mounted) return;
    try {
      await AppScope.read(context).deleteAttachment(a.id);
    } on RequestError catch (e) {
      if (context.mounted) showError(context, tr('没删掉：{e}', {'e': e}));
    }
  }

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final view = _content(context, state);
    if (!state.isAdmin || !state.connected || state.deletedAttachments.contains(attachment.id)) return view;
    return GestureDetector(onLongPress: () => _delete(context), onSecondaryTap: () => _delete(context), child: view);
  }

  Widget _content(BuildContext context, AppState state) {
    final a = attachment;
    if (state.deletedAttachments.contains(a.id)) {
      return _FileChip(icon: Icons.delete_outline, name: a.name, note: tr('附件已删除'));
    }
    if (!a.isImage) {
      return _FileChip(icon: a.isText ? Icons.description_outlined : Icons.attach_file, name: a.name, note: a.size);
    }
    return FutureBuilder<Uint8List>(
      future: state.attachmentBytes(a.id),
      builder: (context, snap) {
        final bytes = snap.data;
        if (bytes == null || bytes.isEmpty) {
          return _FileChip(icon: Icons.image_outlined, name: a.name, note: snap.hasError ? tr('图片取不到') : a.size);
        }
        return Tooltip(
          message: '${a.name} · ${a.size}',
          child: InkWell(
            borderRadius: BorderRadius.circular(Radii.bubble),
            onTap: () => showDialog<void>(
              context: context,
              builder: (_) => Dialog(
                child: InteractiveViewer(child: Image.memory(bytes, semanticLabel: a.name)),
              ),
            ),
            child: ClipRRect(
              borderRadius: BorderRadius.circular(Radii.bubble),
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 180, maxHeight: 180),
                child: Image.memory(
                  bytes,
                  fit: BoxFit.cover,
                  semanticLabel: a.name,
                  errorBuilder: (context, _, _) =>
                      _FileChip(icon: Icons.broken_image_outlined, name: a.name, note: tr('显示不了')),
                ),
              ),
            ),
          ),
        );
      },
    );
  }
}

/// 一个文件的名字和大小，放在消息和输入框里。
class _FileChip extends StatelessWidget {
  const _FileChip({required this.icon, required this.name, required this.note, this.trailing});

  final IconData icon;
  final String name;
  final String note;
  final Widget? trailing;

  @override
  Widget build(BuildContext context) {
    final style = DefaultTextStyle.of(context).style;
    final ink = style.color ?? Shell.of(context).ink;
    return Container(
      constraints: const BoxConstraints(maxWidth: 260),
      padding: const EdgeInsets.fromLTRB(8, 5, 6, 5),
      decoration: BoxDecoration(
        color: ink.withValues(alpha: 0.08),
        borderRadius: BorderRadius.circular(10),
        border: Border.all(color: ink.withValues(alpha: 0.14), width: 0.6),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          Icon(icon, size: 16, color: ink.withValues(alpha: 0.8)),
          const SizedBox(width: 6),
          Flexible(
            child: Text.rich(
              TextSpan(
                children: [
                  TextSpan(
                    text: name,
                    style: const TextStyle(fontWeight: FontWeight.w500),
                  ),
                  TextSpan(
                    text: '  $note',
                    style: TextStyle(color: ink.withValues(alpha: 0.65)),
                  ),
                ],
              ),
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: TextStyle(fontSize: 12.5, color: ink, height: 1.3),
            ),
          ),
          ?trailing,
        ],
      ),
    );
  }
}

/// 输入框里待发的一个附件：在传时转圈，没传上去时写原因；都能去掉。
class _DraftChip extends StatelessWidget {
  const _DraftChip({super.key, required this.draft, required this.onRemove});

  final DraftAttachment draft;
  final VoidCallback onRemove;

  @override
  Widget build(BuildContext context) {
    final s = Shell.of(context);
    final d = draft;
    final a = d.uploaded;
    final note = d.error ?? (d.uploading ? tr('正在上传') : a!.size);
    final icon = d.error != null
        ? Icons.error_outline
        : a == null
        ? Icons.upload_file
        : a.isImage
        ? Icons.image_outlined
        : a.isText
        ? Icons.description_outlined
        : Icons.attach_file;
    return DefaultTextStyle.merge(
      style: TextStyle(color: d.error != null ? s.danger : s.ink),
      child: _FileChip(
        icon: icon,
        name: d.name,
        note: note,
        trailing: Padding(
          padding: const EdgeInsets.only(left: 4),
          child: d.uploading
              ? const SizedBox.square(dimension: 14, child: CircularProgressIndicator(strokeWidth: 1.6))
              : InkWell(
                  onTap: onRemove,
                  borderRadius: BorderRadius.circular(8),
                  child: Icon(Icons.close, size: 14, color: s.inkSecondary),
                ),
        ),
      ),
    );
  }
}

class _Bubble extends StatelessWidget {
  const _Bubble({required this.who, required this.note, required this.child, this.human = false});

  final String who;
  final String note;
  final Widget child;
  final bool human;

  @override
  Widget build(BuildContext context) {
    // 照 dusk bot：人写的是墨色气泡靠右，员工的是浅灰块靠左，名字和时间是气泡上方一行小字。
    final s = Shell.of(context);
    final ink = human ? s.bubbleUserInk : s.ink;
    return Align(
      alignment: human ? Alignment.centerRight : Alignment.centerLeft,
      child: ConstrainedBox(
        constraints: BoxConstraints(maxWidth: human ? Sizes.bubbleMax : 720),
        child: Padding(
          padding: const EdgeInsets.symmetric(vertical: 5),
          child: Column(
            crossAxisAlignment: human ? CrossAxisAlignment.end : CrossAxisAlignment.start,
            children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(4, 0, 4, 4),
                child: Text.rich(
                  TextSpan(
                    children: [
                      TextSpan(
                        text: who,
                        style: TextStyle(color: s.inkSecondary, fontWeight: FontWeight.w500),
                      ),
                      TextSpan(
                        text: '  $note',
                        style: TextStyle(color: s.inkTertiary),
                      ),
                    ],
                  ),
                  style: const TextStyle(fontSize: 12),
                ),
              ),
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 9),
                decoration: BoxDecoration(
                  color: human ? s.bubbleUser : s.card,
                  borderRadius: BorderRadius.circular(Radii.bubble),
                ),
                child: DefaultTextStyle.merge(
                  style: TextStyle(color: ink, fontSize: 15, height: 1.45),
                  child: IconTheme.merge(
                    data: IconThemeData(color: ink),
                    child: child,
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _Folded extends StatelessWidget {
  const _Folded({required this.title, required this.text, this.failed = false});

  final String title;
  final String text;
  final bool failed;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Align(
      alignment: Alignment.centerLeft,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 720),
        child: ExpansionTile(
          dense: true,
          tilePadding: const EdgeInsets.symmetric(horizontal: 8),
          childrenPadding: const EdgeInsets.fromLTRB(8, 0, 8, 8),
          expandedAlignment: Alignment.centerLeft,
          title: Text(
            title,
            style: theme.textTheme.bodySmall?.copyWith(color: failed ? theme.colorScheme.error : theme.hintColor),
          ),
          children: [
            SingleChildScrollView(
              scrollDirection: Axis.horizontal,
              child: SelectableText(text, style: const TextStyle(fontFamily: 'monospace', fontSize: 12)),
            ),
          ],
        ),
      ),
    );
  }
}

/// 输入框和“发给谁”。输入框在重建时保留内容，事件推送不会冲掉正在打的字。
class Composer extends StatefulWidget {
  const Composer({super.key, this.fixedAgentId});

  /// 固定发给某一位员工时（点星球打开的单员工面板），不显示“发给谁”下拉框。
  final String? fixedAgentId;

  @override
  State<Composer> createState() => _ComposerState();
}

/// 输入框的文字跟着 App 状态走，不跟着控件走：窗口在三栏外壳和窄屏导航之间切换时，控件会重建，草稿要留着。
final _drafts = Expando<TextEditingController>(tr('输入框草稿'));

class _ComposerState extends State<Composer> {
  late final TextEditingController _text = _drafts[AppScope.read(context)] ??= TextEditingController();
  final _focus = FocusNode();
  bool _sending = false;

  @override
  void dispose() {
    _focus.dispose();
    super.dispose();
  }

  Future<void> _send() async {
    final text = _text.text.trim();
    final state = AppScope.read(context);
    if (_sending || state.attachmentsUploading) return;
    if (text.isEmpty && state.readyAttachments.isEmpty) return;
    setState(() => _sending = true);
    _text.clear();
    try {
      await state.send(text);
    } on RequestError catch (e) {
      _text.text = text;
      if (mounted) showError(context, tr('发送失败：{e}', {'e': e}));
    } finally {
      if (mounted) setState(() => _sending = false);
    }
  }

  /// 选文件当附件（m2-spec D-51）：选到就上传，传好了随下一条消息发出去。
  Future<void> _attach() async {
    try {
      await AppScope.read(context).attachFiles();
    } on RequestError catch (e) {
      if (mounted) showError(context, tr('加附件失败：{e}', {'e': e}));
    }
  }

  /// 桌面上 Enter 发送，Shift+Enter 换行；手机上点发送按钮。
  KeyEventResult _onKey(FocusNode node, KeyEvent e) {
    if (e is KeyDownEvent &&
        e.logicalKey == LogicalKeyboardKey.enter &&
        !HardwareKeyboard.instance.isShiftPressed &&
        !_text.value.isComposingRangeValid) {
      _send();
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final s = Shell.of(context);
    final fixed = widget.fixedAgentId;
    final current = fixed ?? state.currentAgent;
    // 当前选的员工不在名单里（名单还没加载）时先显示自动分派。
    final value = state.agents.any((a) => a.id == current) ? current : null;
    final canSend = state.connected && !_sending && !state.attachmentsUploading;
    // 照 dusk bot：白底圆角的输入框浮在对话底部，左边 +，右边一个实心的发送按钮。
    // “发给谁”放在输入框里左下角，像一个小胶囊。
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 6, 16, 14),
      child: Center(
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: Sizes.chatColumn),
          child: AnimatedContainer(
            duration: Motion.fast,
            curve: Motion.curve,
            decoration: ShapeDecoration(
              color: s.composer,
              shape: RoundedSuperellipseBorder(
                borderRadius: BorderRadius.circular(Radii.x4),
                side: BorderSide(color: _focus.hasFocus ? s.hairline : s.composerRing, width: 0.8),
              ),
              shadows: s.floatShadow,
            ),
            padding: const EdgeInsets.fromLTRB(6, 3, 6, 5),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                if (state.draftAttachments.isNotEmpty)
                  Padding(
                    padding: const EdgeInsets.fromLTRB(6, 6, 6, 0),
                    child: Wrap(
                      spacing: 6,
                      runSpacing: 6,
                      children: [
                        for (final (i, d) in state.draftAttachments.indexed)
                          _DraftChip(
                            key: ValueKey('draft-attachment-$i'),
                            draft: d,
                            onRemove: () => state.removeDraftAttachment(d),
                          ),
                      ],
                    ),
                  ),
                Focus(
                  onKeyEvent: _onKey,
                  onFocusChange: (_) => setState(() {}),
                  child: TextField(
                    controller: _text,
                    focusNode: _focus,
                    minLines: 1,
                    maxLines: 8,
                    textInputAction: TextInputAction.newline,
                    keyboardType: TextInputType.multiline,
                    style: TextStyle(color: s.ink, fontSize: 15, height: 1.4),
                    decoration: InputDecoration(
                      hintText: value == null
                          ? tr('写给员工……（自动分派）')
                          : tr('写给 {name}……', {'name': state.agentName(value)}),
                      filled: false,
                      border: InputBorder.none,
                      enabledBorder: InputBorder.none,
                      focusedBorder: InputBorder.none,
                      contentPadding: const EdgeInsets.fromLTRB(10, 10, 10, 6),
                    ),
                  ),
                ),
                Row(
                  children: [
                    Tooltip(
                      message: tr('附件：图片、文字等，每个最大 {n} MiB', {'n': maxAttachmentBytes ~/ 1024 ~/ 1024}),
                      child: IconButton(
                        key: const ValueKey('composer-attach'),
                        onPressed: state.connected ? _attach : null,
                        icon: Icon(Icons.add, size: 20, color: state.connected ? s.inkSecondary : s.inkTertiary),
                        visualDensity: VisualDensity.compact,
                      ),
                    ),
                    if (fixed == null)
                      Flexible(
                        child: Container(
                          height: 30,
                          constraints: const BoxConstraints(maxWidth: 260),
                          padding: const EdgeInsets.only(left: 10, right: 4),
                          decoration: BoxDecoration(color: s.card, borderRadius: BorderRadius.circular(999)),
                          child: DropdownButtonHideUnderline(
                            child: DropdownButton<String?>(
                              isDense: true,
                              isExpanded: true,
                              value: value,
                              borderRadius: BorderRadius.circular(Radii.menu),
                              dropdownColor: s.menu,
                              icon: Icon(Icons.expand_more, size: 16, color: s.inkSecondary),
                              style: TextStyle(color: s.ink, fontSize: 13),
                              hint: Text(tr('自动分派（按路由规则）'), style: TextStyle(color: s.ink, fontSize: 13)),
                              items: [
                                DropdownMenuItem<String?>(value: null, child: Text(tr('自动分派（按路由规则）'))),
                                for (final a in state.agents)
                                  DropdownMenuItem<String?>(
                                    value: a.id,
                                    child: Text(tr('{name}（{id}）', {'name': a.name, 'id': a.role})),
                                  ),
                              ],
                              onChanged: state.connected ? state.chooseAgent : null,
                            ),
                          ),
                        ),
                      ),
                    const SizedBox(width: 8),
                    const Spacer(),
                    Tooltip(
                      message: tr('发送'),
                      child: Material(
                        color: canSend ? s.ink : s.control,
                        shape: const CircleBorder(),
                        child: InkWell(
                          customBorder: const CircleBorder(),
                          onTap: canSend ? _send : null,
                          child: SizedBox.square(
                            dimension: 32,
                            child: Icon(Icons.arrow_upward, size: 18, color: canSend ? s.app : s.inkTertiary),
                          ),
                        ),
                      ),
                    ),
                  ],
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
