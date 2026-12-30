// 系统通知、锁屏推送回调和前台心跳（F-16、F-21）。节点选择与打开对话由 AppState 决定。
import 'dart:async';

import 'notifications.dart';
import 'push/lock_push.dart';

class NotificationSession {
  NotificationSession(this._notifier, this._interval);

  final SystemNotifier _notifier;
  final Duration _interval;
  StreamSubscription<String>? _taps;
  StreamSubscription<void>? _tokens;
  AlertTap? _onTap;
  Future<void> Function(bool)? _sendPresence;
  Timer? _timer;
  bool _disposed = false;
  bool _foreground = true;

  bool get foreground => _foreground;

  // 这两条订阅属于 App，不随主机断线而销毁。点击系统通知的回调也可能比 App 活得久。
  Future<void> init(PushChannel? channel, AlertTap onTap, Future<void> Function() syncPush) async {
    if (_disposed || _onTap != null) return;
    _onTap = onTap;
    await _notifier.init(_handleTap);
    if (_disposed || channel == null) return;
    _taps = channel.taps.listen(_handlePushTap);
    _tokens = channel.tokenChanges.listen((_) {
      if (!_disposed) unawaited(syncPush());
    });
    try {
      final tap = await channel.takeTapped();
      if (tap != null) _handlePushTap(tap);
    } catch (_) {
      // 平台没有提供冷启动通知，其他功能仍可用。
    }
  }

  void _handleTap(String? payload) => _onTap?.call(payload);
  void _handlePushTap(String payload) => _handleTap(payload.isEmpty ? null : payload);

  /// 心跳只属于当前连接。重连后立即报告，切后台只报一次 false。
  void connect(Future<void> Function(bool) send) {
    if (_disposed) return;
    _sendPresence = send;
    _report();
  }

  void disconnect() {
    _timer?.cancel();
    _timer = null;
    _sendPresence = null;
  }

  void setForeground(bool value) {
    if (_disposed || _foreground == value) return;
    _foreground = value;
    _report();
  }

  void _report() {
    _timer?.cancel();
    final send = _sendPresence;
    if (send == null) return;
    unawaited(send(_foreground).catchError((Object _) {}));
    if (_foreground) _timer = Timer(_interval, _report);
  }

  void dispose() {
    _disposed = true;
    _onTap = null;
    disconnect();
    unawaited(_taps?.cancel());
    unawaited(_tokens?.cancel());
    _taps = null;
    _tokens = null;
  }
}
