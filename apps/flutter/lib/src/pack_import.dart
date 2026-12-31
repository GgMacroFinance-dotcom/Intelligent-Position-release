// 导入一个 I.P. 包走到哪一步（docs/ip/desktop.md 5.4）：选文件 → 预览 → 确认 → 写入 → 重启内核 → 结果。
// 放在 App 的状态里，不放在界面里：引导页、空状态、设置三处是同一次导入；写完要重启内核，那时页面会换掉。

import 'package:file_selector/file_selector.dart' show XFile;
import 'package:flutter/foundation.dart';

import 'ipctx.dart';
import 'l10n/l10n.dart';
import 'pack_client.dart';

enum ImportStage {
  /// 还没选文件，或者选的不行（看 [PackImport.error]）。
  pick,

  /// 内核在检查。
  checking,

  /// 等人看过、选好、确认。
  preview,

  /// 内核在备份和写入。
  writing,

  /// 写好了，内核在重启或者已经重启完。
  done,
}

class PackImport extends ChangeNotifier {
  PackImport({required this._client, required this._restart});

  /// 现在连着的本机内核；没连上时为 null。
  final PackClient? Function() _client;
  final Future<void> Function() _restart;

  ImportStage stage = ImportStage.pick;
  String? error;
  PackFile? file;
  PackReport? report;

  /// 导入前的备份在哪。
  String backup = '';

  /// 选了“用包里的”那几项。
  final take = <String>{};

  /// 给没有价格的模型填的价格；没填的不在里面。
  final prices = <String, PackPrice>{};
  final invalidPrices = <String>{};

  String _id = '';

  /// 每换一次文件或取消加一：晚到的回复不能盖掉后来的。
  int _turn = 0;
  bool _disposed = false;

  bool get busy => stage == ImportStage.checking || stage == ImportStage.writing;

  /// 选了一个文件：粗查以后交给内核检查。
  Future<void> open(XFile picked) async {
    if (busy) return;
    final turn = ++_turn;
    _clear();
    stage = ImportStage.checking;
    notifyListeners();
    String? failed;
    try {
      final checked = await inspectPack(picked);
      final client = _client();
      if (client == null) throw PackError(tr('内核还没启动好，等它启动好再选一次'));
      final (id, seen) = await client.preview(picked);
      if (_stale(turn)) return;
      file = checked;
      _id = id;
      report = seen;
      stage = ImportStage.preview;
    } on FormatException catch (e) {
      failed = e.message;
    } on PackError catch (e) {
      failed = e.message;
    } catch (e) {
      failed = tr('读不了这个文件：{e}', {'e': e});
    }
    if (_stale(turn)) return;
    if (failed != null) {
      stage = ImportStage.pick;
      error = failed;
    }
    notifyListeners();
  }

  /// 没走到内核就失败了（选文件框打不开、一次拖了几个）。
  void fail(String message) {
    if (busy) return;
    _turn++;
    _clear();
    error = message;
    notifyListeners();
  }

  void choose(String key, {required bool fromPack}) {
    fromPack ? take.add(key) : take.remove(key);
    notifyListeners();
  }

  /// [price] 为 null 是没填或填得不对：那个模型的岗位没有每日预算。
  void setPrice(String model, PackPrice? price, {bool empty = true}) {
    price == null && !empty ? invalidPrices.add(model) : invalidPrices.remove(model);
    price == null ? prices.remove(model) : prices[model] = price;
  }

  /// 写入，成功以后重启内核。
  Future<void> confirm() async {
    if (stage != ImportStage.preview) return;
    if (invalidPrices.isNotEmpty) {
      error = tr('请补全输入和输出价格，或同时留空');
      notifyListeners();
      return;
    }
    final client = _client();
    if (client == null) {
      error = tr('内核没在运行，等它启动好再选一次文件');
      notifyListeners();
      return;
    }
    stage = ImportStage.writing;
    error = null;
    notifyListeners();
    try {
      final (done, where) = await client.import(_id, take: {...take}, prices: {...prices});
      report = done;
      backup = where;
      stage = ImportStage.done;
    } on PackError catch (e) {
      stage = ImportStage.preview;
      error = e.message;
    } catch (e) {
      stage = ImportStage.preview;
      error = tr('导入没成功：{e}', {'e': e});
    }
    if (_disposed) return;
    notifyListeners();
    if (stage == ImportStage.done) await _restart();
  }

  /// 不导入了，或者看完结果了。
  void reset() {
    if (busy) return;
    _turn++;
    _clear();
    notifyListeners();
  }

  void _clear() {
    stage = ImportStage.pick;
    error = null;
    file = null;
    report = null;
    backup = '';
    take.clear();
    prices.clear();
    invalidPrices.clear();
    _id = '';
  }

  bool _stale(int turn) => _disposed || turn != _turn;

  @override
  void dispose() {
    _disposed = true;
    super.dispose();
  }
}
