// “连接主机”页：填主机地址和 6 位配对码，或者粘贴控制台给的配对链接（apps-plan 4.2、9.3），
// 手机和 macOS 上还能扫配对二维码（F-19）。

import 'package:flutter/material.dart';

import '../host.dart';
import '../l10n/l10n.dart';
import '../pairing.dart';
import 'common.dart';
import 'scan_page.dart';

class ConnectPage extends StatefulWidget {
  const ConnectPage({super.key});

  @override
  State<ConnectPage> createState() => _ConnectPageState();
}

class _ConnectPageState extends State<ConnectPage> {
  final _address = TextEditingController();
  final _code = TextEditingController();
  bool _busy = false;
  String? _error;

  @override
  void dispose() {
    _address.dispose();
    _code.dispose();
    super.dispose();
  }

  /// 地址栏里粘贴了整条配对链接时，拆成地址和配对码。
  void _onAddressChanged(String text) {
    final link = PairingLink.tryParse(text);
    if (link == null) return;
    _address.text = link.host.text;
    _code.text = link.code;
    setState(() => _error = null);
  }

  /// 扫配对二维码：扫到后填好地址和配对码，照常先确认主机再配对。
  Future<void> _scan() async {
    final scanner = AppScope.read(context).scanner;
    if (scanner == null) return;
    final link = await Navigator.of(context)
        .push<PairingLink>(MaterialPageRoute(builder: (_) => ScanPage(scanner: scanner)));
    if (link == null || !mounted) return;
    _address.text = link.host.text;
    _code.text = link.code;
    setState(() => _error = null);
    await _submit();
  }

  Future<void> _submit() async {
    final HostAddress address;
    try {
      address = HostAddress.parse(_address.text);
    } on FormatException catch (e) {
      setState(() => _error = e.message);
      return;
    }
    final code = normalizePairingCode(_code.text);
    if (code == null) {
      setState(() => _error = tr('配对码是 6 位数字'));
      return;
    }
    final trusted = await _confirm(address);
    if (trusted == null || !mounted) return;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await AppScope.read(context).pair(address, code, trusted: trusted);
    } on PairingError catch (e) {
      if (mounted) setState(() => _error = e.message);
    } catch (e) {
      if (mounted) setState(() => _error = tr('配对失败：{e}', {'e': e}));
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  /// 先请人确认要连的主机；明文连局域网地址时要勾“我信任这个网络”。取消时返回 null。
  Future<bool?> _confirm(HostAddress address) => showDialog<bool>(
    context: context,
    builder: (context) {
      var trusted = false;
      return StatefulBuilder(
        builder: (context, setState) => AlertDialog(
          title: Text(tr('连接这台主机？')),
          content: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              SelectableText(address.text, style: Theme.of(context).textTheme.titleMedium),
              const SizedBox(height: 12),
              Text(tr('确认这是你自己的主机。配对码只能用一次，连上后这台设备会拿到自己的令牌。')),
              if (address.needsTrust) ...[
                const SizedBox(height: 12),
                Text(
                  tr('这个地址不是 HTTPS，也不是 Tailscale（*.ts.net），令牌和消息会明文经过网络。'),
                  style: TextStyle(color: Theme.of(context).colorScheme.error),
                ),
                CheckboxListTile(
                  contentPadding: EdgeInsets.zero,
                  value: trusted,
                  onChanged: (v) => setState(() => trusted = v ?? false),
                  title: Text(tr('我信任这个网络')),
                ),
              ],
            ],
          ),
          actions: [
            TextButton(onPressed: () => Navigator.pop(context), child: Text(tr('取消'))),
            FilledButton(
              onPressed: !address.needsTrust || trusted ? () => Navigator.pop(context, trusted) : null,
              child: Text(tr('连接')),
            ),
          ],
        ),
      );
    },
  );

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final canScan = AppScope.of(context).scanner != null;
    final canRunHere = AppScope.of(context).kernel != null;
    final storageNote = AppScope.of(context).storageNote;
    return Scaffold(
      body: SafeArea(
        child: Center(
          child: SingleChildScrollView(
            padding: const EdgeInsets.all(24),
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 420),
              child: AutofillGroup(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: [
                    if (storageNote != null) ...[
                      SelectableText(
                        storageNote,
                        key: const ValueKey('storage-note'),
                        style: TextStyle(color: theme.colorScheme.error, height: 1.5),
                      ),
                      Align(
                        alignment: AlignmentDirectional.centerStart,
                        child: TextButton(
                          key: const ValueKey('storage-retry'),
                          onPressed: _busy ? null : () => AppScope.read(context).retryStorage(),
                          child: Text(tr('重试')),
                        ),
                      ),
                      const SizedBox(height: 16),
                    ],
                    if (canRunHere) ...[
                      Text(tr('在这台电脑上用'), style: theme.textTheme.headlineSmall),
                      const SizedBox(height: 8),
                      Text(tr('数字员工就在这台电脑上运行，不用另外准备主机。'), style: TextStyle(color: theme.hintColor)),
                      const SizedBox(height: 16),
                      FilledButton(
                        key: const ValueKey('use-this-computer'),
                        onPressed: _busy ? null : () => AppScope.read(context).useThisComputer(),
                        child: Text(tr('在这台电脑上用')),
                      ),
                      const SizedBox(height: 32),
                    ],
                    Text(tr('连接主机'), style: theme.textTheme.headlineSmall),
                    const SizedBox(height: 8),
                    Text(
                      tr('在主机上运行 ip device pair --name <设备名>，或者在控制台“设备”页点“添加设备”，把地址和 6 位配对码填在这里。配对码 2 分钟内有效。'),
                      style: TextStyle(color: theme.hintColor),
                    ),
                    const SizedBox(height: 24),
                    TextField(
                      controller: _address,
                      enabled: !_busy,
                      keyboardType: TextInputType.url,
                      autocorrect: false,
                      autofillHints: const [AutofillHints.url],
                      decoration: InputDecoration(
                        labelText: tr('主机地址'),
                        hintText: 'https://ip.example.com',
                        helperText: tr('也可以直接粘贴控制台给的配对链接'),
                        border: OutlineInputBorder(),
                      ),
                      onChanged: _onAddressChanged,
                    ),
                    const SizedBox(height: 16),
                    TextField(
                      controller: _code,
                      enabled: !_busy,
                      keyboardType: TextInputType.number,
                      maxLength: 7,
                      decoration: InputDecoration(
                        labelText: tr('配对码'),
                        hintText: tr('6 位数字'),
                        border: OutlineInputBorder(),
                      ),
                      onSubmitted: (_) => _submit(),
                    ),
                    if (_error != null) ...[
                      const SizedBox(height: 8),
                      Text(_error!, style: TextStyle(color: theme.colorScheme.error)),
                    ],
                    const SizedBox(height: 16),
                    FilledButton(
                      onPressed: _busy ? null : _submit,
                      child: _busy
                          ? const SizedBox.square(dimension: 20, child: CircularProgressIndicator(strokeWidth: 2))
                          : Text(tr('配对并连接')),
                    ),
                    if (canScan) ...[
                      const SizedBox(height: 12),
                      OutlinedButton.icon(
                        onPressed: _busy ? null : _scan,
                        icon: const Icon(Icons.qr_code_scanner),
                        label: Text(tr('扫配对二维码')),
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
