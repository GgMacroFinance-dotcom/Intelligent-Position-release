// “本机”模式的内核子进程（docs/ip/desktop.md 4.1）：拉起随包带的 `ip desktop`，读它就绪的那一行，
// 看着它，退出时关掉它的标准输入让它自己停。关机、崩溃时管道会断，内核读到 EOF 同样会退，不留孤儿进程。

import 'dart:async';
import 'dart:convert';
import 'dart:io';

import 'package:flutter/foundation.dart';

import '../l10n/l10n.dart';
import '../protocol/client.dart' show kProtocol;
import '../product.dart';

enum KernelState { stopped, starting, running, stopping, failed }

/// 内核就绪时在标准输出写的那一行。
class KernelReady {
  const KernelReady({required this.port, required this.token, required this.version, required this.protocol});

  final int port;
  final String token;
  final String version;
  final int protocol;
}

/// 内核没起来或停下了的原因。
class KernelFailure {
  const KernelFailure(this.code, this.message, {this.detail = ''});

  /// 内核在 `{"error": …}` 里给的代码；App 自己发现的问题见下面几个常量。
  final String code;

  /// 给人看的话。
  final String message;

  /// 内核标准错误的最后几行。
  final String detail;

  /// 程序起不来（文件不在、没有执行权限）。
  static const spawn = 'spawn_failed';

  /// 说的话看不懂，或者迟迟不说话。
  static const handshake = 'bad_handshake';

  /// 和 App 的协议版本不一样。
  static const protocol = 'protocol_mismatch';

  /// 和 App 不是同一个版本：安装包里的两样东西没有一起换。
  static const version = 'version_mismatch';

  /// 跑着跑着退出了，重启一次后又退出。
  static const crashed = 'crashed';
}

/// 随包带的内核程序在哪（desktop.md 4.1）；这个安装包没带内核时为 null。
String? bundledKernelPath() {
  // 开发时指到自己编的内核或假内核；发布版不认，免得别的程序借环境变量换掉内核。
  if (!kReleaseMode) {
    final dev = Platform.environment['OPENIP_KERNEL'];
    if (dev != null && dev.isNotEmpty) return dev;
  }
  final dir = File(Platform.resolvedExecutable).parent;
  final path = Platform.isMacOS
      ? '${dir.parent.path}/Helpers/ip'
      : Platform.isWindows
      ? '${dir.path}\\ip.exe'
      : '${dir.path}/ip';
  return File(path).existsSync() ? path : null;
}

/// 本机模式的数据目录（desktop.md 4.3）；环境变量不全、定不下来时为 null。
String? kernelHome({Map<String, String>? environment, String? os}) {
  final env = environment ?? Platform.environment;
  String? get(String name) => (env[name] ?? '').isEmpty ? null : env[name];
  final home = get('HOME');
  switch (os ?? Platform.operatingSystem) {
    case 'windows':
      final local = get('LOCALAPPDATA');
      return local == null ? null : '$local\\$kProductFileName';
    case 'macos':
      return home == null ? null : '$home/Library/Application Support/$kProductFileName';
    default:
      final data = get('XDG_DATA_HOME') ?? (home == null ? null : '$home/.local/share');
      return data == null ? null : '$data/${kProductFileName.toLowerCase()}';
  }
}

class KernelSupervisor extends ChangeNotifier {
  KernelSupervisor({
    required this.executable,
    required this.home,
    this.environment,
    this.arguments = const [],
    this.startTimeout = const Duration(seconds: 60),
    this.stopTimeout = const Duration(seconds: 65),
    this.crashWindow = const Duration(minutes: 1),
  });

  final String executable;
  final String home;

  /// 只在启动时读一次的环境变量（模型 key 从这里交给内核，不写命令行参数）。
  final Future<Map<String, String>> Function()? environment;

  /// 放在 `desktop` 前面的参数，测试用（拿 dart 跑假内核脚本）。
  final List<String> arguments;

  /// 多久没就绪算失败。升级时内核要先备份、迁移数据库，所以给得宽。
  final Duration startTimeout;

  /// 内核自己最多等正在做的一轮 60 秒，再过 5 秒还没退就强杀。
  final Duration stopTimeout;

  /// 自动重启后这么久内又退出，就不再自动重启。
  final Duration crashWindow;

  KernelState state = KernelState.stopped;

  /// 跑着的内核；没跑时为 null。
  KernelReady? ready;

  /// `state` 是 failed 时的原因。
  KernelFailure? failure;

  /// 内核自己写日志的目录。
  String get logs => '$home${Platform.pathSeparator}logs';

  Process? _process;
  Future<void>? _exited;

  /// 正在进行的启动（到进程起来为止）和停止；没有时为 null。
  Future<void>? _spawning;
  Future<void>? _stopping;

  /// 最后一次要求的是启动还是停下：启动要先等上一个退干净，等的时候可能又被叫停。
  bool _wanted = false;
  Timer? _startTimer;
  DateTime? _autoRestartedAt;
  bool _disposed = false;

  /// 每次启动加一：上一个进程迟到的输出和退出不算数。
  int _run = 0;

  final _errors = <String>[];

  /// 启动；已经在跑或正在启动时什么都不做。结果看 [state]。
  Future<void> start() {
    _autoRestartedAt = null;
    _wanted = true;
    return _start();
  }

  /// 正在为重启停下：停完马上再起，不是人要它停着。
  bool get restarting => _restarting;
  bool _restarting = false;

  Future<void> restart() async {
    _restarting = true;
    try {
      await stop();
    } finally {
      _restarting = false;
    }
    await start();
  }

  Future<void> _start() async {
    final stopping = _stopping;
    // 要等上一个退干净，否则数据目录的锁还占着。
    if (stopping != null) await stopping;
    if (_disposed || !_wanted || state == KernelState.starting || state == KernelState.running) return;
    final spawning = _spawn();
    _spawning = spawning;
    await spawning;
    _spawning = null;
  }

  Future<void> _spawn() async {
    final run = ++_run;
    ready = null;
    failure = null;
    _errors.clear();
    _set(KernelState.starting);
    final Process process;
    try {
      final env = await environment?.call();
      if (run != _run) return;
      process = await Process.start(executable, [...arguments, 'desktop', '--home', home], environment: env);
    } catch (e) {
      if (run == _run) _fail(KernelFailure(KernelFailure.spawn, tr('本机内核启动不了'), detail: '$e'));
      return;
    }
    _process = process;
    // 内核先退了的话，关标准输入会报管道断开，不用管。
    unawaited(process.stdin.done.catchError((Object _) {}));
    final out = process.stdout
        .transform(const Utf8Decoder(allowMalformed: true))
        .transform(const LineSplitter())
        .listen((line) => _onLine(run, line), onError: (Object _) {})
        .asFuture<void>()
        .catchError((Object _) {});
    final err = process.stderr
        .transform(const Utf8Decoder(allowMalformed: true))
        .transform(const LineSplitter())
        .listen((line) {
          _errors.add(line);
          if (_errors.length > 20) _errors.removeAt(0);
        }, onError: (Object _) {})
        .asFuture<void>()
        .catchError((Object _) {});
    _exited = process.exitCode.then((code) async {
      // 先把管道里剩下的读完，失败原因可能就在最后一行；内核的子进程可能还拿着管道，不能一直等。
      await Future.wait([out, err]).timeout(const Duration(seconds: 1), onTimeout: () => const []);
      if (_process == process) _process = null;
      if (run == _run) _onExit(code);
    });
    if (run != _run) {
      // 等进程起来的这会儿被叫停了：stop() 在等着收尾；界面整个关掉时没人等，这里关。
      if (_disposed) unawaited(process.stdin.close().catchError((Object _) {}));
      return;
    }
    _startTimer = Timer(startTimeout, () {
      if (run != _run || state != KernelState.starting) return;
      _abort(KernelFailure(KernelFailure.handshake, tr('本机内核迟迟没有就绪'), detail: _tail));
    });
  }

  String get _tail => _errors.join('\n');

  void _onLine(int run, String line) {
    // 就绪以后标准输出不该再有东西，有也不看。
    if (run != _run || state != KernelState.starting) return;
    final Map<String, dynamic> j;
    try {
      j = jsonDecode(line) as Map<String, dynamic>;
      if (j['error'] case final String code) {
        _abort(KernelFailure(code, j['message'] as String? ?? code, detail: _tail));
        return;
      }
      ready = KernelReady(
        port: j['port'] as int,
        token: j['token'] as String,
        version: j['version'] as String,
        protocol: j['protocol'] as int,
      );
    } catch (_) {
      // 不把原文放进提示：里面可能有令牌。
      _abort(KernelFailure(KernelFailure.handshake, tr('本机内核的回复看不懂'), detail: _tail));
      return;
    }
    if (ready!.token.isEmpty) {
      _abort(KernelFailure(KernelFailure.handshake, tr('本机内核的回复看不懂'), detail: _tail));
      return;
    }
    if (ready!.protocol != kProtocol) {
      _abort(
        KernelFailure(
          KernelFailure.protocol,
          tr('内核的协议版本是 {protocol}，这个 App 说的是 {kProtocol}：请重新安装', {'protocol': ready!.protocol, 'kProtocol': kProtocol}),
        ),
      );
      return;
    }
    if (ready!.version != kAppVersion) {
      _abort(
        KernelFailure(
          KernelFailure.version,
          tr('内核的版本是 {version}，这个 App 是 {kAppVersion}：请重新安装', {'version': ready!.version, 'kAppVersion': kAppVersion}),
        ),
      );
      return;
    }
    _startTimer?.cancel();
    _set(KernelState.running);
  }

  void _onExit(int code) {
    _startTimer?.cancel();
    final wasRunning = state == KernelState.running;
    if (state == KernelState.starting) {
      _fail(KernelFailure(KernelFailure.handshake, tr('本机内核没起来就退出了（退出码 {code}）', {'code': code}), detail: _tail));
      return;
    }
    if (!wasRunning) return;
    ready = null;
    final now = DateTime.now();
    final last = _autoRestartedAt;
    if (last != null && now.difference(last) < crashWindow) {
      _fail(KernelFailure(KernelFailure.crashed, tr('本机内核反复退出（退出码 {code}）', {'code': code}), detail: _tail));
      return;
    }
    _autoRestartedAt = now;
    state = KernelState.stopped;
    unawaited(_start());
  }

  /// 没法用的内核：记下原因，关掉它。
  void _abort(KernelFailure why) {
    final process = _process;
    _run++;
    _fail(why);
    if (process != null) _stopping = _close(process).whenComplete(() => _stopping = null);
  }

  void _fail(KernelFailure why) {
    _startTimer?.cancel();
    ready = null;
    failure = why;
    _set(KernelState.failed);
  }

  /// 停下，等它真的退出才返回。没在跑时马上返回。
  Future<void> stop() {
    _wanted = false;
    return _stopping ??= _stop().whenComplete(() => _stopping = null);
  }

  Future<void> _stop() async {
    _run++;
    _startTimer?.cancel();
    ready = null;
    final spawning = _spawning;
    if (_process != null || spawning != null) {
      _set(KernelState.stopping);
      await spawning;
      final process = _process;
      if (process != null) await _close(process);
    }
    failure = null;
    _set(KernelState.stopped);
  }

  /// 关掉标准输入，等它自己退；到时间还没退就强杀。不用信号，因为 Windows 没有 SIGTERM。
  Future<void> _close(Process process) async {
    unawaited(process.stdin.close().catchError((Object _) {}));
    await process.exitCode.timeout(
      stopTimeout,
      onTimeout: () {
        process.kill(ProcessSignal.sigkill);
        return process.exitCode;
      },
    );
    await _exited;
  }

  void _set(KernelState s) {
    state = s;
    if (!_disposed) notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    _startTimer?.cancel();
    _run++;
    final process = _process;
    if (process != null) unawaited(process.stdin.close().catchError((Object _) {}));
    super.dispose();
  }
}
