import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/notification_session.dart';
import 'package:ip_app/src/notifications.dart';

class DelayedNotifier extends SilentNotifier {
  late AlertTap tap;
  final initialized = Completer<void>();

  @override
  Future<void> init(AlertTap onTap) {
    tap = onTap;
    return initialized.future;
  }
}

void main() {
  testWidgets('心跳只发给当前连接，切后台和断开都停表', (tester) async {
    const interval = Duration(seconds: 20);
    final session = NotificationSession(const SilentNotifier(), interval);
    final calls = <String>[];
    session.connect((v) async => calls.add('a $v'));
    await tester.pump(interval);
    session.disconnect();
    await tester.pump(interval);
    session.connect((v) async => calls.add('b $v'));
    session.setForeground(false);
    session.setForeground(false);
    await tester.pump(interval);
    session.setForeground(true);
    session.dispose();
    await tester.pump(interval);
    expect(calls, ['a true', 'a true', 'b true', 'b false', 'b true']);
  });

  test('初始化尚未结束就释放，系统持有的回调不再打开对话', () async {
    final notifier = DelayedNotifier();
    final session = NotificationSession(notifier, const Duration(seconds: 20));
    final taps = <String?>[];
    final init = session.init(null, taps.add, () async {});
    notifier.tap('before');
    session.dispose();
    notifier.tap('late');
    notifier.initialized.complete();
    await init;
    expect(taps, ['before']);
  });
}
