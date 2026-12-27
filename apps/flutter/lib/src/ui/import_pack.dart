// 导入 I.P. 包的入口（docs/ip/desktop.md 7.2）和还没有数字员工时的空状态（7.1）。
// 引导页第 2 步、空状态的按钮、“设置 → 导入”都用同一块 [ImportPanel]。
//
// 现在只到选中文件为止：读内容、预览、确认和写入要等内核支持导入（C7，backlog G-7），接在 [_ImportPanelState._take] 后面。

import 'package:desktop_drop/desktop_drop.dart';
import 'package:file_selector/file_selector.dart' show XFile;
import 'package:flutter/material.dart';

import '../ipctx.dart';
import '../l10n/l10n.dart';
import 'common.dart';

class ImportPanel extends StatefulWidget {
  const ImportPanel({super.key});

  @override
  State<ImportPanel> createState() => _ImportPanelState();
}

class _ImportPanelState extends State<ImportPanel> {
  bool _over = false;
  PackFile? _pack;
  String? _error;

  Future<void> _pick() async {
    try {
      final file = await AppScope.read(context).pickPack();
      if (file != null) await _take(file);
    } catch (e) {
      if (mounted) setState(() => _error = tr('打不开选文件的窗口：{e}', {'e': e}));
    }
  }

  Future<void> _take(XFile file) async {
    PackFile? pack;
    String? error;
    try {
      pack = await inspectPack(file);
    } on FormatException catch (e) {
      error = e.message;
    } catch (e) {
      error = tr('读不了这个文件：{e}', {'e': e});
    }
    if (!mounted) return;
    setState(() {
      _pack = pack;
      _error = error;
    });
  }

  void _dropped(DropDoneDetails d) {
    setState(() => _over = false);
    if (d.files.length != 1) {
      setState(() {
        _pack = null;
        _error = tr('一次只能导入一个 I.P. 包');
      });
      return;
    }
    _take(d.files.single);
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        DropTarget(
          onDragEntered: (_) => setState(() => _over = true),
          onDragExited: (_) => setState(() => _over = false),
          onDragDone: _dropped,
          child: Container(
            key: const ValueKey('import-drop'),
            padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 28),
            decoration: BoxDecoration(
              color: _over ? scheme.primary.withValues(alpha: 0.10) : scheme.onSurface.withValues(alpha: 0.04),
              borderRadius: BorderRadius.circular(14),
              border: Border.all(color: _over ? scheme.primary : theme.hintColor.withValues(alpha: 0.4)),
            ),
            child: Column(
              children: [
                Icon(Icons.inventory_2_outlined, size: 28, color: theme.hintColor),
                const SizedBox(height: 10),
                Text(tr('把 .ipctx 文件拖到这里'), textAlign: TextAlign.center),
                const SizedBox(height: 12),
                OutlinedButton(key: const ValueKey('import-pick'), onPressed: _pick, child: Text(tr('选文件'))),
              ],
            ),
          ),
        ),
        const SizedBox(height: 8),
        const Align(alignment: Alignment.centerLeft, child: PackDownloadLink()),
        if (_error case final error?) ...[
          const SizedBox(height: 8),
          Text(
            error,
            key: const ValueKey('import-error'),
            style: TextStyle(color: scheme.error),
          ),
        ],
        if (_pack case final pack?) ...[
          const SizedBox(height: 8),
          Text(
            tr('选中了「{name}」（{size}）', {'name': pack.name, 'size': _size(pack.bytes)}),
            style: const TextStyle(fontWeight: FontWeight.w600),
          ),
          const SizedBox(height: 4),
          Text(
            tr('这个版本还不能导入：读取和预览包里的内容还没做好。这台电脑上什么都没有改。'),
            key: const ValueKey('import-unsupported'),
            style: TextStyle(color: scheme.error),
          ),
        ],
      ],
    );
  }

  static String _size(int bytes) =>
      bytes < 1024 * 1024 ? '${(bytes / 1024).ceil()} KB' : '${(bytes / 1024 / 1024).toStringAsFixed(1)} MB';
}

class PackDownloadLink extends StatelessWidget {
  const PackDownloadLink({super.key});

  @override
  Widget build(BuildContext context) =>
      TextButton(onPressed: () => openExternal(context, packDownloads), child: Text(tr('去哪下载 I.P. 包')));
}

/// 空状态的主按钮打开的框。
Future<void> showImportPack(BuildContext context) => showDialog<void>(
  context: context,
  builder: (context) => AlertDialog(
    title: Text(tr('导入 I.P. 包')),
    content: const SizedBox(width: 440, child: SingleChildScrollView(child: ImportPanel())),
    actions: [TextButton(onPressed: () => Navigator.pop(context), child: Text(tr('关闭')))],
  ),
);

/// 本机模式还没有数字员工时，代替各页的内容（desktop.md 7.1）：每一页都指得到导入。
class NoStaffHint extends StatelessWidget {
  const NoStaffHint({super.key, required this.detail, this.onCreate, this.shrink = false});

  /// 这一页在有了员工以后会有什么。
  final String detail;

  /// 给了时多一个次要入口“自己新建岗位”。
  final VoidCallback? onCreate;

  /// 只占内容那么大（首页的卡片）；默认占满一页、放在正中。
  final bool shrink;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Center(
      widthFactor: shrink ? 1 : null,
      heightFactor: shrink ? 1 : null,
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(24),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 380),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(tr('还没有数字员工'), style: theme.textTheme.titleMedium, textAlign: TextAlign.center),
              const SizedBox(height: 6),
              Text(
                detail,
                textAlign: TextAlign.center,
                style: TextStyle(color: theme.colorScheme.onSurfaceVariant, height: 1.5),
              ),
              const SizedBox(height: 16),
              FilledButton(
                key: const ValueKey('import-pack'),
                onPressed: () => showImportPack(context),
                child: Text(tr('导入 I.P. 包')),
              ),
              const SizedBox(height: 4),
              const PackDownloadLink(),
              if (onCreate != null)
                TextButton(key: const ValueKey('create-first-role'), onPressed: onCreate, child: Text(tr('自己新建岗位'))),
            ],
          ),
        ),
      ),
    );
  }
}
