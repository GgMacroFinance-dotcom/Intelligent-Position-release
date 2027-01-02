// App 的状态：连的哪台主机、连接状态、员工、对话、审批和任务。页面只读这里、调这里的方法。

import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:url_launcher/url_launcher.dart';

import 'attachments.dart';
import 'desktop/kernel.dart';
import 'desktop/model_setup.dart';
import 'desktop/pricing.dart';
import 'host.dart';
import 'ipctx.dart';
import 'l10n/l10n.dart';
import 'local_task_progress.dart';
import 'local_tools.dart';
import 'notification_session.dart';
import 'notifications.dart';
import 'pack_client.dart';
import 'pack_import.dart';
import 'pairing.dart';
import 'progress.dart';
import 'protocol/client.dart';
import 'protocol/models.dart';
import 'protocol/wire.dart' as w;
import 'push/lock_push.dart';
import 'qr/scanner.dart';
import 'star_map.dart';
import 'storage.dart';
import 'tool_client.dart' show ToolClient, ToolClientFactory;
import 'ui/shell/completion_approval.dart';
import 'ui/shell/local_bot.dart';
import 'ui/shell/orbit.dart';
import 'ui/shell/planet_importance.dart';
import 'ui/shell/sub_agent.dart';
import 'ui/shell/task_progress.dart';
import 'workspace_backup.dart';

/// 第一次在这台电脑上用时的引导（docs/ip/desktop.md 第 7 节）。第 3 步就是对话页，不在这里。
enum OnboardingStep { model, importPack }

enum _BudgetCheck { cancelled, cleared, pricesSaved }

typedef ClientFactory = IpClient Function(HostAddress host, String token);
typedef Pairer = Future<Claimed> Function(HostAddress host, String code);

class AppState extends ChangeNotifier {
  AppState({
    required this.store,
    ClientFactory? clientFactory,
    Pairer? pairer,
    this.notifier = const SilentNotifier(),
    this.presenceEvery = const Duration(seconds: 20),
    this.scanner,
    this.lockPush,
    this.prefs,
    this.kernel,
    this.modelKeys,
    this.modelTester = testModel,
    this.pickPack = pickPackWithSystemDialog,
    this.savePack = savePackWithSystemDialog,
    PackClientFactory? packClientFactory,
    this.pickBackup = pickBackupWithSystemDialog,
    this.saveBackup = saveBackupWithSystemDialog,
    BackupClientFactory? backupClientFactory,
    this.localTools,
    this._toolClientFactory = ToolClient.new,
  }) : assert(kernel == null || modelKeys != null),
       _packClientFactory = packClientFactory ?? PackClient.new,
       _backupClientFactory = backupClientFactory ?? BackupClient.new,
       _clientFactory = clientFactory ?? ((h, t) => IpClient(wsUri: h.wsUri, token: t)),
       _pairer = pairer ?? claimPairing {
    // 导入走到哪一步，各页都从这里看（引导页的按钮、设置、空状态打开的框）。
    packImport.addListener(notifyListeners);
    localTools?.addListener(notifyListeners);
  }

  final HostStore store;

  /// 弹系统通知的那一层（F-16）。
  final SystemNotifier notifier;

  /// 在前台时多久报一次 `presence`（m2-spec D-33：主机 30 秒内没收到 `true` 就当不在前台）。
  final Duration presenceEvery;

  /// 扫配对二维码用的相机（F-19）；这个平台不能扫码时为 null，连接页不显示“扫码”。
  final QrScanner? scanner;

  /// 锁屏推送（F-21）；这个平台或构建没有时为 null，“我”页不显示开关。
  final LockPush? lockPush;

  /// 存界面偏好的本机存储（上次看的节点，#229）。不传时不记。
  final SecretStore? prefs;
  final ClientFactory _clientFactory;
  final Pairer _pairer;

  // ---------- “本机”模式（docs/ip/desktop.md 第 4 节） ----------

  /// 随包带的内核；手机上、安装包没带内核时为 null，只能连已有主机。
  final KernelSupervisor? kernel;

  /// 模型 key 存哪；和 [kernel] 一起给，启动内核时从同一份里读。
  final ModelKeyStore? modelKeys;

  /// “试一下”、选和存 I.P. 包，测试里换掉。
  final ModelTester modelTester;
  final PackPicker pickPack;
  final PackSaver savePack;
  final PackClientFactory _packClientFactory;
  final BackupPicker pickBackup;
  final BackupSaver saveBackup;
  final BackupClientFactory _backupClientFactory;

  /// 正在导入的 I.P. 包。只有本机模式能导入。
  late final PackImport packImport = PackImport(
    client: () => localMode ? packClient : null,
    // 写完的时候人可能已经切去别的主机了，那时不能把内核又起起来。
    restart: () async => localMode ? await kernel!.restart() : null,
  );

  /// 现在连着的主机的导入、导出接口；没连上时为 null。
  PackClient? get packClient {
    final (h, token) = (host, _token);
    return h == null || token == null || !connected ? null : _packClientFactory(h.address, token);
  }

  /// 用户在“工具”页接的 MCP 服务器；和 [kernel] 一起给，启动内核时从同一份里读。
  final LocalTools? localTools;
  final ToolClientFactory _toolClientFactory;

  /// 本机内核的“工具”接口；没用本机、没连上时为 null。
  ToolClient? get toolClient {
    final (h, token) = (host, _token);
    return !localMode || h == null || token == null || !connected ? null : _toolClientFactory(h.address, token);
  }

  /// 本机内核的工作区完整备份与恢复接口；没用本机、没连上时为 null。
  BackupClient? get backupClient {
    final (h, token) = (host, _token);
    return !localMode || h == null || token == null || !connected ? null : _backupClientFactory(h.address, token);
  }

  /// 管理页的主机只读接口。HTTP 指向当前连接的主机自身。
  ToolClient? get hostManagementClient {
    final (h, token) = (host, _token);
    return localMode || node != null || h == null || token == null || !connected || !isAdmin
        ? null
        : _toolClientFactory(h.address, token);
  }

  /// 问一次内核：工具连上没有，哪些岗位还缺什么。
  Future<void> refreshTools() async {
    if (toolClient case final client?) await localTools?.refresh(client);
  }

  /// 这个岗位用得到、还没接上的工具；不是本机模式时总是空的。
  List<String> missingTools(String roleId) =>
      (localMode ? localTools?.view?.missingFor(roleId) : null) ?? const <String>[];

  /// 接上或改了一个工具：存好，再重启内核。存不进去时抛错，什么都不变；[once] 是人选了“这次先用，不存”。
  Future<void> saveTool(LocalTool tool, {bool once = false}) async {
    await localTools!.put(tool, once: once);
    if (localMode) unawaited(kernel!.restart());
  }

  /// 删掉一个工具和它的令牌，再重启内核。
  Future<void> removeTool(String id) async {
    await localTools!.remove(id);
    if (localMode) unawaited(kernel!.restart());
  }

  /// 正在用这台电脑上的内核，不是连别的主机。
  bool localMode = false;

  /// 引导走到哪一步；不在引导里时为 null。
  OnboardingStep? onboarding;

  /// 本机模式选好的模型；还没选过时为 null。
  ModelSetup? model;
  List<ModelSetup> localModels = const [];

  /// 以前存的 key 读不出来时，写在选模型那一步上面的话。
  String? modelNote;

  /// 安全存储读不出来、没法回到以前的主机时，写在“连接主机”页最上面的话。
  String? storageNote;

  /// 走完引导以后要不要直接打开协调员的对话：等员工名单拉到才知道有没有协调员。
  bool _openChiefWhenLoaded = false;

  /// 这一次连上以后，员工、对话这些已经拉完一遍。
  bool _loaded = false;

  /// 本机的组织是空的：没导入 I.P. 包，也没自己建员工。各页据此显示空状态（desktop.md 7.1）。
  bool get noStaff => localMode && _loaded && allAgents.isEmpty;

  /// 新建岗位时预填的模型。
  String get defaultModel => (localMode ? model?.slot : null) ?? 'openai/gpt-6-luna';

  bool _isOllamaSlot(String slot) {
    final slash = slot.indexOf('/');
    if (slash <= 0) return false;
    final ep = slot.substring(0, slash);
    return ep == 'ollama' || localModels.any((m) => m.endpoint == ep && m.provider.id == 'ollama');
  }

  /// 内核没登记这个模型的价格：算不了花费，每日预算不生效（desktop.md 4.1）。本机跑的 Ollama 不花钱，不算。
  bool unpriced(String slot) =>
      !_isOllamaSlot(slot) && !modelSlots.any((e) => e.models.any((m) => m.model == slot && m.priced));

  /// 本机模式里，这个岗位有没有用到没登记价格的模型。内核只要有一个没价格就去掉整个岗位的预算。
  bool roleUnpriced(Role r) =>
      localMode &&
      _loaded &&
      [
        r.model,
        ?r.escalateModel,
        for (final a in allAgents)
          if (a.role == r.id) ?a.model,
      ].any(unpriced);

  /// 用系统浏览器打开一个地址，打不开时回 false；测试里换掉。
  Future<bool> Function(Uri uri) openInBrowser = (uri) => launchUrl(uri, mode: LaunchMode.externalApplication);

  /// 团队上下文审核页的地址，要了马上用浏览器打开。
  Future<String> contextReviewUrl() async {
    final c = _client;
    if (c == null || !connected) throw RequestError(tr('尚未连接'));
    return c.openContextReview();
  }

  static const _localModeKey = 'local.mode';

  /// 界面上写主机的地方用：本机模式不写随机端口。
  String get hostLabel => localMode ? tr('本机') : host?.address.origin.host ?? '';

  /// 改成在这台电脑上用。还没选过模型时先走引导，选好了才起内核；选过的直接起，起来后自动连上。
  Future<void> useThisComputer() async {
    final k = kernel;
    if (k == null || localMode) return;
    modelNote = null;
    try {
      localModels = ModelSetup.catalogueFromEnv(await modelKeys!.load());
      model = localModels.firstOrNull;
    } catch (e) {
      localModels = const [];
      model = null;
      modelNote = storageProblem(tr('系统的安全存储读不出来，key 要重新填。'), e);
    }
    if (model == null) {
      onboarding = OnboardingStep.model;
      notifyListeners();
      return;
    }
    await _rememberLocal();
    await _enterLocal(k);
  }

  /// 仅本机模式：内核按原始岗位、员工覆盖和当前端点算出重启后生效的预算。
  Pricing? pricing;
  String? pricingError;

  Future<void> _verifyPrices(IpClient client) async {
    final api = toolClient;
    if (!localMode || api == null) return;
    try {
      final result = await api.pricing();
      if (client != _client || !localMode) return;
      pricing = result;
      pricingError = null;
      final active = {for (final r in roles) r.id: r.budgetPerDayUsd};
      if (result.selected != null && result.selected != model?.slot) {
        pricingError = tr('请核对生效的模型和每日预算。');
      }
      if (result.missing.isNotEmpty) {
        pricingError = tr('以下模型缺少价格，相关岗位的每日预算未生效：{models}', {'models': result.missing.keys.join('、')});
      } else if (result.budgets.entries.any((e) => active[e.key] != e.value)) {
        pricingError = tr('岗位预算与保存的限额不一致，请核对本机配置。');
      }
    } catch (_) {
      if (client != _client || !localMode) return;
      pricing = null;
      pricingError = tr('暂时无法核实预算，请重新连接本机内核。');
    }
  }

  Future<void> managePrices(Future<PriceChanges?> Function(Pricing) edit) async {
    final api = toolClient;
    final client = _client;
    if (api == null) throw PricingProblem(tr('尚未连接'));
    final view = await api.pricing();
    if (!localMode || _client != client) return;
    final changes = await edit(view);
    if (changes == null || changes.isEmpty) return;
    if (!localMode || _client != client) throw PricingProblem(tr('尚未连接'));
    final next = await api.pricing(edits: changes);
    if (next.missing.isNotEmpty) {
      throw PricingProblem(tr('不能移除预算依赖的价格：{models}', {'models': next.missing.keys.join('、')}));
    }
    if (!localMode || _client != client) return;
    await api.pricing(edits: changes, save: true);
    if (localMode && _client == client) await kernel!.restart();
  }

  // 预检不带 key。“先不管，继续”和“这次先用”只能跳过试连或存储，不能跳过预算检查。
  Future<_BudgetCheck> _checkSwitch(List<ModelSetup> models, Future<PriceChanges?> Function(Pricing)? review) async {
    if (!localMode || kernel!.state == KernelState.failed) return _BudgetCheck.cleared;
    final api = toolClient;
    final client = _client;
    if (api == null) throw PricingProblem(tr('尚未连接'));
    final candidate = models.first.descriptor;
    final additional = [for (final setup in models.skip(1)) setup.descriptor];
    try {
      final proposed = await api.pricing(candidate: candidate, additional: additional);
      if (_client != client || !localMode) return _BudgetCheck.cancelled;
      if (proposed.missing.isEmpty) return _BudgetCheck.cleared;
      if (review == null) throw PricingProblem(tr('切换前补齐价格'));
      final changes = await review(proposed);
      if (changes == null || !localMode || _client != client) return _BudgetCheck.cancelled;
      final result = await api.pricing(candidate: candidate, additional: additional, edits: changes, save: true);
      if (result.missing.isNotEmpty) throw PricingProblem(tr('切换前补齐价格'));
      return localMode && _client == client ? _BudgetCheck.pricesSaved : _BudgetCheck.cancelled;
    } catch (e) {
      throw PricingProblem(tr('未切换模型，预算检查未通过：{reason}', {'reason': '$e'}));
    }
  }

  /// 选好（或换了）模型：通过预算校验后再存进安全存储并重启。
  /// [once] 是人选了“这次先用，不存”；[replacingEndpoint] 是正在编辑的旧端点名（改名时替换掉旧项）；
  /// [makeDefault] 为 false 且已有默认模型时，保留当前默认端点排第一。
  Future<bool> useModel(
    ModelSetup setup, {
    bool once = false,
    String? replacingEndpoint,
    String? removeEndpoint,
    bool makeDefault = true,
    Future<PriceChanges?> Function(Pricing)? review,
  }) async {
    final models = _nextLocalModels(
      setup,
      replacingEndpoint: replacingEndpoint,
      removeEndpoint: removeEndpoint,
      makeDefault: makeDefault,
    );
    final checked = await _checkSwitch(models, review);
    if (checked == _BudgetCheck.cancelled) return false;
    final k = kernel!;
    final keys = modelKeys!;
    if (once) {
      keys.useOnce(ModelSetup.catalogueEnv(models));
    } else {
      try {
        await keys.save(ModelSetup.catalogueEnv(models));
      } catch (_) {
        // 补价已独立保存，当前模型也可能用到。刷新原内核，避免留下等待重启的组织锁。
        if (checked == _BudgetCheck.pricesSaved && localMode) await k.restart();
        rethrow;
      }
    }
    model = models.first;
    localModels = List.unmodifiable(models);
    modelNote = null;
    if (localMode) {
      // 不等内核停好：界面上看得到“正在停止”“正在启动”。
      unawaited(k.restart());
    } else {
      onboarding = OnboardingStep.importPack;
      await _rememberLocal();
      await _enterLocal(k);
    }
    notifyListeners();
    return true;
  }

  List<ModelSetup> _nextLocalModels(
    ModelSetup setup, {
    String? replacingEndpoint,
    String? removeEndpoint,
    required bool makeDefault,
  }) {
    final drop = {setup.endpoint, ?replacingEndpoint, ?removeEndpoint};
    final promotes =
        makeDefault ||
        localModels.isEmpty ||
        localModels.first.endpoint == replacingEndpoint ||
        localModels.first.endpoint == setup.endpoint;
    if (promotes) {
      return [
        setup,
        for (final other in localModels)
          if (!drop.contains(other.endpoint)) other,
      ];
    }
    var inserted = false;
    final next = <ModelSetup>[];
    for (final other in localModels) {
      if (other.endpoint == removeEndpoint) continue;
      if (other.endpoint == replacingEndpoint || other.endpoint == setup.endpoint) {
        if (!inserted) {
          next.add(setup);
          inserted = true;
        }
      } else {
        next.add(other);
      }
    }
    if (!inserted) next.add(setup);
    return next;
  }

  /// 选模型那一步不想在这台电脑上用了：回到以前的主机或“连接主机”页。
  Future<void> cancelOnboarding() async {
    onboarding = null;
    await _forgetLocal();
    await _connectSaved();
    notifyListeners();
  }

  /// 引导走完，进主界面；有协调员的话直接打开和它的对话。
  void finishOnboarding() {
    onboarding = null;
    _openChiefWhenLoaded = true;
    notifyListeners();
  }

  /// 主界面在员工名单拉到以后来取一次：要不要打开协调员的对话。
  bool takeOpenChief() {
    if (!_openChiefWhenLoaded || !_loaded) return false;
    _openChiefWhenLoaded = false;
    return true;
  }

  /// 记下来，下次打开直接进本机模式。
  Future<void> _rememberLocal() async {
    try {
      await prefs?.write(_localModeKey, 'on');
    } catch (e) {
      // 存不下只是下次打开要再选一次。
      debugPrint('存不下本机模式：$e');
    }
  }

  Future<void> _forgetLocal() async {
    try {
      await prefs?.delete(_localModeKey);
    } catch (e) {
      debugPrint('存不下本机模式：$e');
    }
  }

  Future<void> _enterLocal(KernelSupervisor k) async {
    await _disconnect();
    _reset();
    host = null;
    localMode = true;
    k.addListener(_onKernel);
    notifyListeners();
    // 不等内核起来：界面先显示“正在启动”。
    unawaited(k.start());
  }

  /// 不在这台电脑上用了：停掉内核，回到以前配对过的主机；没有就去“连接主机”页。数据目录不动。
  Future<void> leaveThisComputer() async {
    final k = kernel;
    if (k == null || !localMode) return;
    await _forgetLocal();
    onboarding = null;
    k.removeListener(_onKernel);
    localMode = false;
    packImport.reset();
    await _disconnect();
    _reset();
    host = null;
    notifyListeners();
    await k.stop();
    await _connectSaved();
    notifyListeners();
  }

  /// 退出 App 前调：等内核停好。
  Future<void> stopKernel() async => kernel?.stop();

  void _onKernel() {
    final k = kernel!;
    final ready = k.ready;
    if (k.state == KernelState.running && ready != null) {
      // 每次启动端口和令牌都换，重启后要按新的重连。
      unawaited(_disconnect());
      _connect(HostEntry(address: HostAddress.parse('http://127.0.0.1:${ready.port}'), deviceName: ''), ready.token);
    } else if (k.restarting) {
      // 改了模型、工具，导入了包：主界面和开着的设置都留着，起来以后重新拉一遍，和自动重启一样。
      _loaded = false;
      pricing = null;
      pricingError = null;
      localTools?.forgetView();
    } else if (k.state == KernelState.failed || k.state == KernelState.stopped) {
      unawaited(_disconnect());
      _reset();
      host = null;
    }
    notifyListeners();
  }

  /// 读完存储之前为 false，界面先显示空白。
  bool ready = false;

  /// 现在连的主机；没配对过时为空，显示“连接主机”页。
  HostEntry? host;
  IpClient? _client;
  String? _token;
  final _subs = <StreamSubscription<Object?>>[];

  ConnStatus status = ConnStatus.closed;

  /// 主机拒绝了这台设备（令牌失效等），要重新配对。
  Rejected? rejected;

  // ---------- 多节点（m2-spec D-68，多节点第 4 步） ----------

  /// 连的是总控时的节点列表，总控自己（`local`）排第一；单台主机、旧主机为空。
  List<w.NodeInfo> nodes = [];

  /// 正在看哪个节点；null 是总控自己。员工、对话、任务、新建的 Bot 都在这个节点上。
  String? node;

  /// 有别的节点可切时才显示节点切换。
  bool get hasNodes => nodes.length > 1;

  /// 连上后第一次拉到节点列表时，回到上次看的节点（#229）。
  bool _restoreNodePending = false;
  // 同一条连接会轮流服务多个节点。切换后，旧节点迟到的回复不能写回新界面。
  int _nodeEpoch = 0;
  (String?, String?)? _queuedAlert;
  String? pendingOverview;

  /// 上次看的节点不在了、退回总控时给人看的一句话；点一下节点胶囊就清掉。
  String? nodeNotice;

  /// 正在看的节点的信息；不在列表里（被吊销了）时为空。
  w.NodeInfo? get currentNode {
    final key = node ?? kLocalNode;
    for (final n in nodes) {
      if (n.id == key) return n;
    }
    return null;
  }

  void clearNodeNotice() {
    if (nodeNotice == null) return;
    nodeNotice = null;
    notifyListeners();
  }

  /// 每台主机各记一个：`ui.node:<主机地址>`。
  String? get _nodePrefKey => host == null || localMode ? null : 'ui.node:${host!.address.text}';

  Future<void> _saveNode(String? id) async {
    final key = _nodePrefKey;
    final p = prefs;
    if (key == null || p == null) return;
    try {
      if (id == null) {
        await p.delete(key);
      } else {
        await p.write(key, id);
      }
    } catch (e) {
      debugPrint('存不下上次看的节点：$e');
    }
  }

  /// 拉到节点列表后调：上次看的节点还在就换过去（在拉员工、对话之前，免得先画一遍总控的），
  /// 不在了就留在总控、记一句提示，并忘掉它。
  Future<void> _restoreNode(IpClient c) async {
    _restoreNodePending = false;
    final key = _nodePrefKey;
    final p = prefs;
    if (key == null || p == null || nodes.isEmpty) return;
    final epoch = _nodeEpoch;
    String? saved;
    try {
      saved = await p.read(key);
    } catch (_) {
      return;
    }
    if (saved == null || saved == kLocalNode || _client != c || epoch != _nodeEpoch) return;
    if (nodes.any((n) => n.id == saved)) {
      node = saved;
      c.node = saved;
    } else {
      nodeNotice = tr('上次看的节点 {id} 不在了，回到总控', {'id': saved});
      await _saveNode(null);
    }
  }

  /// 节点的显示名；不在列表里时用 id。
  String nodeName(String? id) {
    final key = id ?? kLocalNode;
    for (final n in nodes) {
      if (n.id == key) return n.name;
    }
    return key;
  }

  /// 换到另一个节点：请求从此带上它，事件只收它的，这个节点上的东西整个重新拉。
  Future<void> switchNode(String? id) {
    _queuedAlert = null;
    return _switchNode(id);
  }

  Future<void> _switchNode(String? id, {String? notice}) async {
    final target = id == kLocalNode ? null : id;
    nodeNotice = notice;
    if (target == node) return;
    final c = _client;
    _nodeEpoch++;
    _progressTimer?.cancel();
    _progressTicker?.cancel();
    _spendTimer?.cancel();
    _reportsTimer?.cancel();
    _schedulesTimer?.cancel();
    _threadsTimer?.cancel();
    _beforeThread = null;
    _attachmentBytes.clear();
    deletedAttachments.clear();
    pendingOpen = null;
    pendingOverview = null;
    node = target;
    c?.node = target;
    unawaited(_saveNode(target));
    final keep = nodes;
    _reset();
    nodes = keep;
    notifyListeners();
    if (c != null && c.status == ConnStatus.open) await _loadAll();
  }

  void _onNodeFrame(ServerFrame f) {
    switch (f) {
      case NodeChangedFrame(node: final n, :final removed):
        final i = nodes.indexWhere((x) => x.id == n.id);
        if (removed) {
          if (i >= 0) nodes = [...nodes]..removeAt(i);
          _nodeDrafts.remove(n.id);
          if (node == n.id) {
            _queuedAlert = null;
            unawaited(_switchNode(null, notice: tr('节点 {name} 已移除，回到总控', {'name': n.name})));
            return;
          }
        } else if (i >= 0) {
          // node_changed 不带状态，留着上一次的。
          nodes = [...nodes]..[i] = _withStatus(n, n.status ?? nodes[i].status);
        } else {
          nodes = [...nodes, n];
        }
      case NodeStatusFrame(node: final id, :final status):
        final i = nodes.indexWhere((x) => x.id == id);
        if (i < 0) return;
        nodes = [...nodes]..[i] = _withStatus(nodes[i], status);
      default:
        return;
    }
    notifyListeners();
  }

  static w.NodeInfo _withStatus(w.NodeInfo n, w.HostStatus? status) => w.NodeInfo(
    id: n.id,
    name: n.name,
    labels: n.labels,
    state: n.state,
    isHub: n.isHub,
    joinedAtMs: n.joinedAtMs,
    lastSeenMs: n.lastSeenMs,
    version: n.version,
    hostname: n.hostname,
    agents: n.agents,
    status: status,
  );
  bool outdated = false;
  int? serverProtocol;

  /// 加载列表失败时的提示。
  String? loadError;

  WhoAmI? me;
  List<Role> roles = [];
  List<Agent> agents = [];
  List<ThreadSummary> threads = [];
  List<Approval> approvals = [];
  List<Task> tasks = [];

  /// 主机配置的定时任务（仅 admin 权限时自动拉取，用于顶部下缘例行护盾轨与双栏面板）。
  List<Schedule> schedules = [];

  /// 员工写的报告，新改的在前。
  List<ReportInfo> reports = [];

  /// 今天的模型费用；还没拉到时为空。
  SpendToday? spend;

  /// 主机配的模型端点和能填的模型（m2-spec D-53）。只有管理设备拉；日常设备、旧主机为空，表单照旧手填。
  List<ModelEndpoint> modelSlots = [];

  /// 这位员工（含小兵）今天自己的轮次花的钱和 token；主机没记（今天没干活、旧主机）时为空。
  AgentSpend? agentSpend(String agentId) => spend?.byAgent[agentId];

  /// 每位员工的进度和要人看的时间点（F-24，m2-spec D-43）；还没拉到、或主机太旧没有这个请求时为空。
  ProgressBoard? progress;

  /// 主机有没有进度表；旧主机没有时为 false，不再去拉。
  bool progressOnHost = false;

  /// 有路由规则时，新对话默认自动分派。
  bool hasRules = false;

  /// 关掉了记忆的对话（不进岗位记忆）；主机太旧没有这个请求时为空。
  Set<String>? memoryOff;

  // ---------- 对话 ----------

  /// 打开着的对话；新对话还没发第一条时为空。
  String? threadId;
  List<Message> messages = [];

  /// 新对话的第一条正在发、还不知道对话 id 时收到的消息，知道了再放进来；没有在发时为空。
  /// 界面卡一下，回执和员工的回复会挤在一起到，回复会先处理。
  List<Message>? _beforeThread;

  /// 正在流式输出的文字：员工 id → 到目前为止的文字。只记打开着的对话。
  final drafts = <String, String>{};

  /// 每个对话最近一次由哪位员工接手，下一条消息默认还找他。
  final threadAgent = <String, String>{};

  /// 每个对话底部的一行说明：谁开始处理、完成用了多少、失败原因、分派理由。
  final turnNote = <String, String>{};

  /// 正在处理一轮的员工。
  final agentsWorking = <String>{};

  /// 主机上暂停着的员工 → 谁暂停的（m2-spec D-57）。连上时拉、`agent_pause_changed` 时改；旧主机上一直是空的。
  final pausedAgents = <String, String>{};

  /// 上一轮失败的员工 → 错误的第一行；之后成功跑完一轮就清掉。
  final agentFailures = <String, String>{};

  // ---------- 任务完成待审批（1C + 2 + 3B + 4 + 5A，数据同源单一真相） ----------
  //
  // 主机的协议见 m2-spec D-41：`Task.status = pending_approval` 和 `Approval.subjectKind = task_completion`。
  // 此处通过 [pendingCompletionApprovals] 统一聚合主机下发项与前端演示模拟项 [_localCompletionApprovals]，
  // 让左中下待审批停泊区、左上角红绿灯待办与员工三栏工作大窗共享同一份状态源，任一入口审批后三处立即同步。
  final _localCompletionApprovals = <CompletionApproval>[];

  /// 审批通过的时间戳记录（`agentId -> Unix ms`）：用于桌面外壳按规则 2 自动解除该员工此前的手动轨道 pin，让其回自动排轨。
  final completionApprovedAtMs = <String, int>{};

  /// 审批打回修改的员工集合（本地演示态让其飞回活跃中/内环；后端补齐 `pending_approval -> in_progress` 后可由任务态直接驱动）。
  final completionReworkAgents = <String>{};

  /// 演示模式（`IP_DEMO_APPROVALS`）是否已完成首轮自动注入。
  /// 挂在全局 [AppState] 而不是 [DesktopShell] 内部：避免窗口缩窄跨过 980px 切换窄屏再拉宽回来时重建外壳、把已审批清空的演示气泡重新“复活”。
  bool demoCompletionApprovalsSeeded = false;

  /// 用户手动拖拽固定到指定轨道的映射表（`agentId -> OrbitPin`）。
  /// 挂在全局 [AppState] 上，窗口跨 980px 宽/窄屏切换后仍完整保留用户拖好的轨道位置。
  /// 主机上的员工以主机的表为准（m2-spec D-40：`list_orbit_pins`、`orbit_pins_changed`）；
  /// 本地新建的 Bot、演示星球不在主机上，只留在这里。
  final manualOrbitPins = <String, OrbitPin>{};

  /// 主机有没有星图轨道表；旧主机没有时为 false，拖好的轨道只留在本机。
  bool orbitPinsOnHost = false;

  // ---------- 星球重要度和模型端点排队（m2-spec D-47，详见 planet_importance.dart） ----------

  /// 用户通过滚轮或三栏左栏手动调节的重要度覆盖表（`agentId -> PlanetImportanceOverride`）。
  /// 挂在全局 [AppState] 上，窗口跨 980px 缩放切换后完整保留每颗星球调好的大小。
  /// 主机上的员工以主机的表为准（`list_agent_importance`、`agent_importance_changed`）；本地新建的 Bot、演示星球只留在这里。
  final manualImportanceOverrides = <String, PlanetImportanceOverride>{};

  /// 重要度改了交给谁：默认交给主机（主机上的员工、主机认这些请求时），测试里可以换掉。
  late ImportanceSyncPort importanceSyncPort = _HostImportanceSync(this);

  /// 主机有没有重要度表；旧主机没有时为 false，调好的大小只留在本机。
  bool importanceOnHost = false;

  /// 滚轮还在滚、还没交给主机的员工：这期间收到的主机表不盖掉本机刚调的大小。
  final _importanceDirty = <String>{};

  /// 主机推来的模型端点排队（`resource_contention`）。
  final contentionFeed = LiveContentionFeed();

  /// 资源争用时的先后顺序。
  ContentionFeedbackPort get contentionFeedbackPort => contentionFeed;

  /// 供 [buildStarMap] 直接消费的 `agentId -> importance(0..1)` 视图。
  Map<String, double> get importanceOverrideValues => {
    for (final entry in manualImportanceOverrides.entries) entry.key: entry.value.importance,
  };

  PlanetImportanceOverride? manualImportanceFor(String agentId) => manualImportanceOverrides[agentId];

  bool hasManualImportance(String agentId) => manualImportanceOverrides.containsKey(agentId);

  /// 设置某颗星球（非太阳）的手动重要度（0.0..1.0）。
  ///
  /// [notifySync] 为 true 时立即触发预留的 [importanceSyncPort.syncOverride]（用于三栏左栏点按/松手）；
  /// 连续滚轮滚动时传 false，由外壳防抖停手后再调用 [syncManualImportance] 通知预留接口。
  double setManualImportance(String agentId, double importance, {int? nowMs, bool notifySync = true}) {
    final clamped = importance.clamp(0.0, 1.0);
    final override = PlanetImportanceOverride(
      agentId: agentId,
      importance: clamped,
      updatedAtMs: nowMs ?? DateTime.now().millisecondsSinceEpoch,
    );
    manualImportanceOverrides[agentId] = override;
    notifyListeners();
    if (notifySync) {
      unawaited(importanceSyncPort.syncOverride(override));
    } else {
      _importanceDirty.add(agentId);
    }
    return clamped;
  }

  /// 在滚轮停手防抖后将当前手动覆盖通知预留同步端口（后端未接入时为空操作）。
  void syncManualImportance(String agentId) {
    final override = manualImportanceOverrides[agentId];
    if (override != null) {
      unawaited(importanceSyncPort.syncOverride(override));
    }
  }

  /// 复位某颗星球的手动重要度，恢复由系统按任务负荷与岗位预算自动计算大小。
  void resetManualImportance(String agentId) {
    if (manualImportanceOverrides.remove(agentId) == null) return;
    notifyListeners();
    unawaited(importanceSyncPort.clearOverride(agentId));
  }

  /// 换上主机的重要度表：只换主机上的员工，本地新建的 Bot 和演示星球照旧；滚轮还在滚的员工先不换。
  void _applyHostImportance(List<HostImportance> table) {
    final byId = {for (final i in table) i.agentId: i};
    for (final a in agents) {
      if (_importanceDirty.contains(a.id)) continue;
      final host = byId[a.id];
      if (host == null) {
        manualImportanceOverrides.remove(a.id);
      } else {
        manualImportanceOverrides[a.id] = PlanetImportanceOverride(
          agentId: a.id,
          importance: host.importance.clamp(0.0, 1.0),
          updatedAtMs: host.updatedAtMs,
        );
      }
    }
  }

  /// 把一位员工调好的重要度（[override] 为空是复位）交给主机，换上回复的表，别的设备随后收到 `agent_importance_changed`。
  /// 本地已经先改好了；主机拒了就重新拉一遍主机的表盖回去。旧主机、没连上、只建在本机的 Bot 只留在本机。
  Future<void> _syncImportance(String agentId, PlanetImportanceOverride? override) async {
    _importanceDirty.remove(agentId);
    final c = _client;
    if (c == null || !connected || !importanceOnHost || !agents.any((a) => a.id == agentId)) return;
    try {
      final table = override == null
          ? await c.clearAgentImportance(agentId)
          : await c.setAgentImportance(
              agentId,
              double.parse(override.importance.toStringAsFixed(4)),
              updatedAtMs: override.updatedAtMs,
            );
      if (_client != c) return;
      _applyHostImportance(table);
    } on RequestError {
      try {
        final table = await c.listAgentImportance();
        if (_client != c) return;
        _applyHostImportance(table);
      } on RequestError {
        // 断线了：重连后会整个重新拉。
        return;
      }
    }
    notifyListeners();
  }

  /// 主机的排队快照换成星图用的样子；认不出的种类不显示。
  static ResourceContentionSnapshot? _contentionSnapshot(Contention c) {
    final kind = switch (c.kind) {
      'concurrency_cap' => ResourceContentionKind.concurrencyCap,
      'rate_limited' => ResourceContentionKind.modelRateLimit,
      'budget_downgrade' => ResourceContentionKind.budgetDowngrade,
      'model_rate_limit' => ResourceContentionKind.modelRateLimit,
      'shared_budget_pool' => ResourceContentionKind.sharedBudgetPool,
      'role_budget_cap' => ResourceContentionKind.roleBudgetCap,
      'shared_tool_slot' => ResourceContentionKind.sharedToolSlot,
      _ => null,
    };
    if (kind == null) return null;
    return ResourceContentionSnapshot(
      kind: kind,
      // 端点名和岗位 id 可能重名：模型端点照旧用端点名，别的种类前面加上种类（D-55）。
      source: kind == ResourceContentionKind.concurrencyCap ? c.endpoint : '${c.kind}:${c.endpoint}',
      occurredAtMs: c.occurredAtMs,
      summary: c.summary,
      queue: [
        for (final e in c.queue)
          ResourceQueueEntry(
            agentId: e.agentId,
            rank: e.rank,
            effectiveImportance: e.effectiveImportance,
            disposition: switch (e.disposition) {
              'prioritized' => ResourceQueueDisposition.prioritized,
              'paused' => ResourceQueueDisposition.paused,
              'retrying' => ResourceQueueDisposition.retrying,
              'downgraded' => ResourceQueueDisposition.downgraded,
              _ =>
                e.running
                    ? ResourceQueueDisposition.prioritized
                    : e.paused
                    ? ResourceQueueDisposition.paused
                    : ResourceQueueDisposition.queued,
            },
            waitingBehindAgentId: e.waitingBehindAgentId,
            reason: e.reason,
          ),
      ],
    );
  }

  // ---------- 新建 Bot（详见 ui/shell/local_bot.dart） ----------
  //
  // 连着主机、有“管理”权限时建在主机上（m2-spec D-42：`create_role`、`create_agent`），主机推 `org_changed`；
  // 否则只建在本机 [_localBots] 里（跨 980px 缩放不丢失，且星图/顶栏/岗位页/三栏窗数据同源）。
  final _localBots = <LocalBotRecord>[];

  List<LocalBotRecord> get localBots => List.unmodifiable(_localBots);

  /// 合并主机员工与前端本地新建 Bot（去重，供星图、开窗顶栏、岗位页同源消费）。
  List<Agent> get allAgents {
    if (_localBots.isEmpty) return agents;
    final seen = {for (final a in agents) a.id};
    return [
      ...agents,
      for (final b in _localBots)
        if (seen.add(b.agent.id)) b.agent,
    ];
  }

  /// 合并主机岗位与前端本地新建岗位（去重，供星图、岗位页与三栏窗 Inspector 同源消费）。
  List<Role> get allRoles {
    if (_localBots.isEmpty) return roles;
    final seen = {for (final r in roles) r.id};
    return [
      ...roles,
      for (final b in _localBots)
        if (b.createdRole != null && seen.add(b.createdRole!.id)) b.createdRole!,
    ];
  }

  /// 用户手选的非太阳星球形态覆盖表（`agentId -> Celestial`）：主机员工的 `celestial_style`，加上本地新建的。
  Map<String, Celestial> get celestialOverrides => {
    for (final a in agents) a.id: ?selectableCelestialById(a.celestialStyle),
    for (final b in _localBots)
      if (b.celestial.kind != CelestialKind.sun) b.agent.id: b.celestial,
  };

  /// 主机认不认在线改组织的请求；旧主机回“请求格式错误”后记成 false，之后新建 Bot 只建在本机。
  bool _orgRequestsOnHost = true;

  /// 新建 Bot 会不会建在主机上：连着、有“管理”权限、主机认这些请求。
  bool get createsBotsOnHost => connected && isAdmin && _orgRequestsOnHost;

  /// 新建 Bot：能建在主机上就建在主机上（需要时先建岗位），否则建在本机（[createLocalBot]）。
  /// 主机拒了时抛 [RequestError]，员工没建（先建好的岗位留在主机上）。
  Future<CreatedBot> createBot(CreateBotDraft draft) async {
    final c = _client;
    if (c == null || !createsBotsOnHost) {
      final r = createLocalBot(draft);
      return (agent: r.agent, celestial: r.celestial, onHost: false);
    }
    final name = draft.name.trim();
    if (name.isEmpty) throw RequestError(tr('Bot 名称不能为空'));
    if (draft.celestial.kind == CelestialKind.sun) throw RequestError(tr('太阳仅保留给中心幕僚长，不可用于新建普通 Bot'));
    if ((draft.workspace ?? '').trim().isNotEmpty) {
      throw RequestError(tr('在线新建的员工用主机默认的工作目录；要指定目录请改主机的 ip.yaml'));
    }
    final roleIds = {for (final r in allRoles) r.id};
    final agentIds = {for (final a in allAgents) a.id};
    String roleId;
    try {
      if (draft.existingRoleId case final id? when roles.any((r) => r.id == id)) {
        roleId = id;
      } else {
        final roleName = (draft.newRoleName ?? '').trim().isNotEmpty ? draft.newRoleName!.trim() : name;
        final desc = (draft.newRoleDescription ?? '').trim();
        final escalate = (draft.modelEscalate ?? '').trim();
        final budget = draft.budgetPerDayUsd;
        final role = await c.createRole(
          id: generateUniqueSlug(roleName, prefix: 'role', existingIds: roleIds),
          name: roleName,
          description: desc.isNotEmpty ? desc : tr('{roleName}的岗位职责', {'roleName': roleName}),
          model: draft.modelDefault.trim().isNotEmpty ? draft.modelDefault.trim() : defaultModel,
          escalateModel: escalate.isEmpty ? null : escalate,
          budgetPerDayUsd: (budget != null && budget > 0) ? budget : null,
        );
        roleId = role.id;
        roles = [...roles.where((r) => r.id != role.id), role];
      }
      final agent = await c.createAgent(
        agentId: generateUniqueSlug(name, prefix: 'bot', existingIds: agentIds),
        role: roleId,
        name: name,
        tools: draft.tools,
        celestialStyle: celestialStyleOf(draft.celestial),
      );
      agents = [...agents.where((a) => a.id != agent.id), agent];
      notifyListeners();
      return (agent: agent, celestial: draft.celestial, onHost: true);
    } on RequestError catch (e) {
      // 旧主机不认这些请求：之后只建在本机，这一次也建在本机。
      if (e.message.startsWith(tr('请求格式错误'))) {
        _orgRequestsOnHost = false;
        final r = createLocalBot(draft);
        return (agent: r.agent, celestial: r.celestial, onHost: false);
      }
      rethrow;
    }
  }

  LocalBotRecord? localBotById(String agentId) {
    for (final b in _localBots) {
      if (b.agent.id == agentId) return b;
    }
    return null;
  }

  bool isLocalBot(String agentId) => localBotById(agentId) != null;

  /// 只在本机新建 Bot：校验名称与非太阳形态，生成合法唯一 ID 并立刻注入全局星图与岗位列表。
  LocalBotRecord createLocalBot(CreateBotDraft draft, {int? nowMs}) {
    final trimmedName = draft.name.trim();
    if (trimmedName.isEmpty) {
      throw ArgumentError(tr('Bot 名称不能为空'));
    }
    if (draft.celestial.kind == CelestialKind.sun) {
      throw ArgumentError(tr('太阳仅保留给中心幕僚长，不可用于新建普通 Bot'));
    }

    final existingRoleIds = {for (final r in allRoles) r.id};
    final existingAgentIds = {for (final a in allAgents) a.id};

    Role? createdRole;
    final String roleId;
    if (draft.existingRoleId != null && existingRoleIds.contains(draft.existingRoleId)) {
      roleId = draft.existingRoleId!;
    } else {
      final rawRoleName = (draft.newRoleName ?? '').trim();
      final displayRole = rawRoleName.isNotEmpty ? rawRoleName : trimmedName;
      roleId = generateUniqueSlug(displayRole, prefix: 'role', existingIds: existingRoleIds);
      final desc = (draft.newRoleDescription ?? '').trim();
      final model = draft.modelDefault.trim().isNotEmpty ? draft.modelDefault.trim() : defaultModel;
      final escalate = (draft.modelEscalate ?? '').trim();
      final budget = draft.budgetPerDayUsd;
      createdRole = Role(
        id: roleId,
        name: displayRole,
        description: desc.isNotEmpty ? desc : tr('{displayRole}（本地新建岗位，待主机接入动态创建接口后同步）', {'displayRole': displayRole}),
        model: model,
        escalateModel: escalate.isEmpty ? null : escalate,
        budgetPerDayUsd: (budget != null && budget > 0) ? budget : null,
      );
    }

    final agentId = generateUniqueSlug(trimmedName, prefix: 'bot', existingIds: existingAgentIds);
    final record = LocalBotRecord(
      agent: Agent(id: agentId, role: roleId, name: trimmedName),
      createdRole: createdRole,
      celestial: draft.celestial,
      tools: draft.tools,
      workspace: (draft.workspace ?? '').trim().isEmpty ? null : draft.workspace!.trim(),
      createdAtMs: nowMs ?? DateTime.now().millisecondsSinceEpoch,
    );
    _localBots.add(record);
    notifyListeners();
    return record;
  }

  /// 移除一条只建在本机的 Bot（同步清理其轨道固定、重要度、麾下小兵、本地进度与演示待审批记录）。主机上的员工用 [deleteHostAgent]。
  void removeLocalBot(String agentId) {
    final before = _localBots.length;
    _localBots.removeWhere((b) => b.agent.id == agentId);
    if (_localBots.length == before) return;
    manualOrbitPins.remove(agentId);
    manualImportanceOverrides.remove(agentId);
    _subAgents.removeWhere((s) => s.parentAgentId == agentId);
    _localProgress.forgetAgent(agentId);
    _localCompletionApprovals.removeWhere((x) => x.agentId == agentId);
    completionApprovedAtMs.remove(agentId);
    completionReworkAgents.remove(agentId);
    notifyListeners();
  }

  /// 能不能在这台设备上改主机的组织（岗位、员工）：和 [createsBotsOnHost] 一样，连着、有“管理”权限、主机认这些请求。
  bool get canEditOrg => createsBotsOnHost;

  /// 改一个岗位（m2-spec D-44），回复改完的岗位并换进列表。
  Future<Role> updateRole(Role role) async {
    final c = _client;
    if (c == null) throw RequestError(tr('尚未连接'));
    final saved = await c.updateRole(role);
    roles = [for (final r in roles) r.id == saved.id ? saved : r];
    notifyListeners();
    return saved;
  }

  /// 删掉一个岗位（m2-spec D-44）。
  Future<void> deleteRole(String roleId) async {
    final c = _client;
    if (c == null) throw RequestError(tr('尚未连接'));
    await c.deleteRole(roleId);
    roles = roles.where((r) => r.id != roleId).toList();
    notifyListeners();
  }

  /// 改一位主机上的员工（m2-spec D-42）：没给的不改，[celestialStyle] 给空字符串是清掉。
  Future<Agent> updateHostAgent(String agentId, {String? name, String? role, String? celestialStyle}) async {
    final c = _client;
    if (c == null) throw RequestError(tr('尚未连接'));
    final saved = await c.updateAgent(agentId, name: name, role: role, celestialStyle: celestialStyle);
    agents = [for (final a in agents) a.id == saved.id ? saved : a];
    notifyListeners();
    return saved;
  }

  /// 在主机上删掉一位员工（m2-spec D-42，要“管理”权限）。主机推 `org_changed` 后列表跟着换。
  Future<void> deleteHostAgent(String agentId) async {
    final c = _client;
    if (c == null) throw RequestError(tr('尚未连接'));
    await c.deleteAgent(agentId);
    agents = agents.where((a) => a.id != agentId).toList();
    manualOrbitPins.remove(agentId);
    manualImportanceOverrides.remove(agentId);
    _subAgents.removeWhere((s) => s.parentAgentId == agentId);
    _localProgress.forgetAgent(agentId);
    notifyListeners();
  }

  // ---------- 组长行星麾下的执行小兵（石雕卫星 Bot，C + 甲 + 方案 1，详见 ui/shell/sub_agent.dart） ----------
  //
  // 主机上的小兵（m2-spec D-50）就是带 `lead` 的员工：主机的员工表（`list_agents`、`org_changed`）里带 `lead` 的
  // 不放进 [agents]（不画成行星），合进 [_subAgents]。连着主机、有“管理”权限、组长在主机上时，
  // 建、改、删经 [subAgentSyncPort] 走 `create_agent`、`update_agent`、`delete_agent`；否则只在本机。
  // 插话发到小兵最近的对话（`send`，D-54），面板的步骤从主机拉。暂停、恢复走 `pause_agent`、`resume_agent`（D-57）。
  final _subAgents = <SubAgentRecord>[];

  /// 主机员工表里的小兵，按 id。用来认出哪些 [_subAgents] 在主机上，和改的时候比对有没有主机认的变化。
  final _hostSubAgents = <String, Agent>{};

  /// 演示模式是否已完成首轮石雕小兵注入（挂在全局，避免跨 980px 重建外壳重复注入或复活已删除小兵）。
  bool demoSubAgentsSeeded = false;

  /// 小兵建、改、删的同步端口。默认 [HostSubAgentSyncPort]：能建在主机上时发请求，不能时什么都不做。
  late SubAgentSyncPort subAgentSyncPort = HostSubAgentSyncPort(this);

  /// 最近一次小兵同步：完成后给出主机的错误（没出错是 null）。界面拿它弹提示。
  Future<String?>? lastSubAgentSync;

  /// 这个小兵在主机上吗。
  bool isHostSubAgent(String id) => _hostSubAgents.containsKey(id);

  /// 主机上的员工（不含小兵）。
  Agent? hostAgent(String id) {
    for (final a in agents) {
      if (a.id == id) return a;
    }
    return null;
  }

  /// 主机给了整张员工表：行星放进 [agents]，小兵合进 [_subAgents]（本机的状态、步骤留着），主机上没了的小兵拿掉。
  void _setHostAgents(List<Agent> list) {
    agents = [
      for (final a in list)
        if (!a.isSubAgent) a,
    ];
    final subs = {
      for (final a in list)
        if (a.isSubAgent) a.id: a,
    };
    _subAgents.removeWhere((s) => _hostSubAgents.containsKey(s.id) && !subs.containsKey(s.id));
    for (final a in subs.values) {
      final idx = _subAgents.indexWhere((s) => s.id == a.id);
      final cur = idx < 0 ? null : _subAgents[idx];
      final next = SubAgentRecord(
        id: a.id,
        parentAgentId: a.lead!,
        name: a.name,
        specialty: a.specialty ?? '',
        charm: StoneCharmStyle.fromWire(a.charmStyle),
        tone: StoneCharmTone.fromWire(a.charmTone),
        lifecycle: a.ephemeral ? SubAgentLifecycle.ephemeral : SubAgentLifecycle.persistent,
        status: pausedAgents.containsKey(a.id)
            ? SubAgentStatus.paused
            : (cur?.status == SubAgentStatus.paused ? SubAgentStatus.idle : cur?.status ?? SubAgentStatus.idle),
        currentAction: cur?.currentAction ?? tr('待命 · 随组长调遣'),
        model: a.model,
        tools: cur?.tools ?? true,
        tokenEstimate: cur?.tokenEstimate ?? 0,
        createdAtMs: cur?.createdAtMs ?? 0,
        steps: cur?.steps ?? const [],
      );
      if (idx < 0) {
        _subAgents.add(next);
      } else {
        _subAgents[idx] = next;
      }
    }
    _hostSubAgents
      ..clear()
      ..addAll(subs);
  }

  /// 跑一次同步：出错时先 [undo]（回到主机的样子），再把错误交给 [lastSubAgentSync]。
  void _sync(Future<void> Function() run, {VoidCallback? undo}) {
    lastSubAgentSync = () async {
      try {
        await run();
        return null;
      } catch (e) {
        undo?.call();
        notifyListeners();
        return e is RequestError ? e.message : e.toString();
      }
    }();
  }

  List<SubAgentRecord> get subAgents => List.unmodifiable(_subAgents);

  List<SubAgentRecord> subAgentsForParent(String parentAgentId) => [
    for (final s in _subAgents)
      if (s.parentAgentId == parentAgentId) s,
  ];

  SubAgentRecord? subAgentById(String id) {
    for (final s in _subAgents) {
      if (s.id == id) return s;
    }
    return null;
  }

  /// 为指定组长行星新增一名执行小兵（支持常驻编制或临时任务分身）。
  /// TODO(backend-subagents)：后端补齐 `spawn_sub_agent` RPC 后改为调用远端接口。
  SubAgentRecord createSubAgent(CreateSubAgentDraft draft, {int? nowMs}) {
    final trimmed = draft.name.trim();
    if (trimmed.isEmpty) {
      throw ArgumentError(tr('小兵名称不能为空'));
    }
    final ts = nowMs ?? DateTime.now().millisecondsSinceEpoch;
    // 小兵在主机上也是一位员工，id 不能和任何员工重。
    final existingIds = {for (final s in _subAgents) s.id, for (final a in allAgents) a.id, ..._hostSubAgents.keys};
    final id = generateUniqueSlug('${draft.parentAgentId}-$trimmed', prefix: 'sub', existingIds: existingIds);
    final spec = draft.specialty.trim().isEmpty ? tr('协助组长拆解并执行子任务，完成后将结构化结果汇总回报给组长。') : draft.specialty.trim();
    final isEphemeral = draft.lifecycle == SubAgentLifecycle.ephemeral;
    final record = SubAgentRecord(
      id: id,
      parentAgentId: draft.parentAgentId,
      name: trimmed,
      specialty: spec,
      charm: draft.charm,
      tone: draft.tone,
      lifecycle: draft.lifecycle,
      status: isEphemeral ? SubAgentStatus.running : SubAgentStatus.idle,
      currentAction: isEphemeral ? tr('已接手临时子任务，准备执行') : tr('待命 · 随组长调遣'),
      model: (draft.model ?? '').trim().isEmpty ? null : draft.model!.trim(),
      tools: draft.tools,
      inheritParentBudget: true,
      tokenEstimate: isEphemeral ? 640 : 0,
      createdAtMs: ts,
      steps: [
        SubAgentStep(
          id: '$id-init',
          title: isEphemeral ? tr('已从组长上下文接收临时派单') : tr('已完成常驻小兵编配'),
          detail: spec,
          atMs: ts,
          kind: SubAgentStepKind.report,
        ),
      ],
    );
    _subAgents.add(record);
    notifyListeners();
    _sync(() => subAgentSyncPort.syncSpawned(record), undo: () => _subAgents.removeWhere((s) => s.id == id));
    return record;
  }

  /// 更新小兵属性（如切换石雕形态、启停、重试、改常驻/临时或开关沙箱工具）。
  void updateSubAgent(String id, SubAgentRecord Function(SubAgentRecord current) transform) {
    final idx = _subAgents.indexWhere((s) => s.id == id);
    if (idx < 0) return;
    final before = _subAgents[idx];
    final next = transform(before);
    _subAgents[idx] = next;
    notifyListeners();
    _sync(
      () => subAgentSyncPort.syncUpdated(next),
      undo: () {
        final i = _subAgents.indexWhere((s) => s.id == id);
        if (i >= 0) _subAgents[i] = before;
      },
    );
  }

  /// 主机上的小兵按暂停与否切换，本机的小兵按在不在干活切换。
  bool canPauseSubAgent(SubAgentRecord sub) =>
      isHostSubAgent(sub.id) ? sub.status != SubAgentStatus.paused : sub.status.isActive;

  /// 切换小兵运行/暂停状态（单兵容错隔离：不影响同组其他小兵）。
  /// 主机上的小兵发 `pause_agent`、`resume_agent`（m2-spec D-57），主机拒绝时退回。
  void toggleSubAgentPause(String id) {
    final now = DateTime.now().millisecondsSinceEpoch;
    if (isHostSubAgent(id)) {
      final idx = _subAgents.indexWhere((s) => s.id == id);
      if (idx < 0) return;
      final cur = _subAgents[idx];
      final pausing = canPauseSubAgent(cur);
      _subAgents[idx] = _pausedLocally(cur, pausing: pausing, nowMs: now);
      notifyListeners();
      _sync(
        () => subAgentSyncPort.syncPaused(id, paused: pausing),
        undo: () {
          final i = _subAgents.indexWhere((s) => s.id == id);
          if (i >= 0) _subAgents[i] = cur;
        },
      );
      return;
    }
    updateSubAgent(id, (cur) {
      final pausing = cur.status == SubAgentStatus.running || cur.status == SubAgentStatus.waiting;
      return cur.copyWith(
        status: pausing ? SubAgentStatus.paused : SubAgentStatus.running,
        currentAction: pausing ? tr('已人工暂停') : tr('已恢复执行当前子任务'),
        steps: [
          ...cur.steps,
          SubAgentStep(
            id: '$id-toggle-$now',
            title: pausing ? tr('已暂停执行') : tr('已恢复执行'),
            detail: pausing ? tr('已暂停该小兵的隔离执行线程，同组其余小兵不受影响。') : tr('继续处理所属组长分派的子任务。'),
            atMs: now,
            kind: SubAgentStepKind.tool,
          ),
        ],
      );
    });
  }

  /// 主机上的小兵先在本机标成暂停或恢复，等主机的 `agent_pause_changed` 再定。
  SubAgentRecord _pausedLocally(SubAgentRecord cur, {required bool pausing, required int nowMs}) => cur.copyWith(
    status: pausing
        ? SubAgentStatus.paused
        : (agentsWorking.contains(cur.id) ? SubAgentStatus.running : SubAgentStatus.idle),
    currentAction: pausing ? tr('已人工暂停') : tr('已恢复，排着的接着做'),
    steps: [
      ...cur.steps,
      SubAgentStep(
        id: '${cur.id}-toggle-$nowMs',
        title: pausing ? tr('已暂停执行') : tr('已恢复执行'),
        detail: pausing ? tr('这轮先停下，之后来的消息排着，恢复后接着做。') : tr('继续处理所属组长分派的子任务。'),
        atMs: nowMs,
        kind: SubAgentStepKind.tool,
      ),
    ],
  );

  /// 主机说某位员工暂停或恢复了（m2-spec D-57）：记下来，是小兵时改他的状态。
  void _applyHostPause(String agentId, String? pausedBy) {
    if (pausedBy == null) {
      pausedAgents.remove(agentId);
    } else {
      pausedAgents[agentId] = pausedBy;
    }
    final idx = _subAgents.indexWhere((s) => s.id == agentId);
    if (idx < 0 || !isHostSubAgent(agentId)) return;
    final cur = _subAgents[idx];
    final paused = pausedBy != null;
    if ((cur.status == SubAgentStatus.paused) == paused) return;
    _subAgents[idx] = cur.copyWith(
      status: paused
          ? SubAgentStatus.paused
          : (agentsWorking.contains(agentId) ? SubAgentStatus.running : SubAgentStatus.idle),
      currentAction: paused ? tr('{by} 暂停了', {'by': pausedBy}) : tr('已恢复，排着的接着做'),
    );
  }

  void _applyHostPauses(List<(String, String?)> states) {
    for (final (id, by) in states) {
      _applyHostPause(id, by);
    }
    notifyListeners();
  }

  /// 这位员工麾下有没有主机上的执行小兵（叫停、暂停时才问要不要连带）。
  bool hasHostSubAgents(String leadId) => _subAgents.any((s) => s.parentAgentId == leadId && isHostSubAgent(s.id));

  /// 叫停员工手上这一轮（m2-spec D-49）：在做的停下，排着的清掉。`cascade` 时麾下小兵一起叫停（D-57）。
  /// 结果靠主机推的 `turn_cancelled` 改界面，这里不先改。
  Future<w.StopOutcome> stopAgent(String agentId, {bool cascade = false}) async {
    final c = _client;
    if (c == null) throw RequestError(tr('未连接'));
    return c.stopAgent(agentId, cascade: cascade ? true : null);
  }

  /// 暂停或恢复员工（m2-spec D-57）：暂停时手上这一轮停下，排着的留着，恢复后接着做。
  /// `cascade` 时麾下小兵一起。主机回的状态马上记下，之后的 `agent_pause_changed` 也会再记一遍。
  Future<void> setAgentPaused(String agentId, {required bool paused, bool cascade = false}) async {
    final c = _client;
    if (c == null) throw RequestError(tr('未连接'));
    final epoch = _nodeEpoch;
    final states = paused
        ? await c.pauseAgent(agentId, cascade: cascade ? true : null)
        : await c.resumeAgent(agentId, cascade: cascade ? true : null);
    if (_client != c || _nodeEpoch != epoch) return;
    _applyHostPauses([for (final s in states) (s.agentId, s.pausedBy)]);
  }

  /// 级联暂停某位组长麾下全部活跃小兵（供组长中止控制调用）。
  /// 主机上的小兵各发一个 `pause_agent`（m2-spec D-57），组长自己不停；主机拒绝时退回。
  void stopSubAgentsForLead(String parentAgentId) {
    final now = DateTime.now().millisecondsSinceEpoch;
    var changed = false;
    final onHost = <(String, SubAgentRecord)>[];
    for (var i = 0; i < _subAgents.length; i++) {
      final cur = _subAgents[i];
      if (cur.parentAgentId != parentAgentId) continue;
      if (isHostSubAgent(cur.id)) {
        if (cur.status == SubAgentStatus.paused) continue;
        _subAgents[i] = _pausedLocally(cur, pausing: true, nowMs: now);
        onHost.add((cur.id, cur));
        changed = true;
        continue;
      }
      if (!cur.status.isActive) continue;
      final next = cur.copyWith(
        status: SubAgentStatus.paused,
        currentAction: tr('随组长级联暂停'),
        steps: [
          ...cur.steps,
          SubAgentStep(
            id: '${cur.id}-cascade-$now',
            title: tr('随组长级联中止'),
            detail: tr('组长触发全部暂停，该小兵已安全停止。'),
            atMs: now,
            kind: SubAgentStepKind.report,
          ),
        ],
      );
      _subAgents[i] = next;
      changed = true;
      unawaited(subAgentSyncPort.syncUpdated(next));
    }
    if (changed) notifyListeners();
    if (onHost.isEmpty) return;
    _sync(
      () async {
        for (final (id, _) in onHost) {
          await subAgentSyncPort.syncPaused(id, paused: true);
        }
      },
      undo: () {
        // 主机拒了的那位和后面没发出去的退回去；已经暂停的由 `agent_pause_changed` 定。
        for (final (id, before) in onHost) {
          if (pausedAgents.containsKey(id)) continue;
          final i = _subAgents.indexWhere((s) => s.id == id);
          if (i >= 0) _subAgents[i] = before;
        }
      },
    );
  }

  /// 人类在小兵面板直接发出隔离插话/纠偏指令（不污染组长主对话）。
  /// 主机上的小兵：经 [subAgentSyncPort] 发到他当前的对话（m2-spec D-54，就是普通的 `send`），回复后 [refreshSubAgentFromHost] 拉回来。
  void steerSubAgent(String id, String instruction, {int? nowMs}) {
    final text = instruction.trim();
    if (text.isEmpty) return;
    final ts = nowMs ?? DateTime.now().millisecondsSinceEpoch;
    if (isHostSubAgent(id)) {
      final idx = _subAgents.indexWhere((s) => s.id == id);
      if (idx < 0) return;
      final cur = _subAgents[idx];
      _subAgents[idx] = cur.copyWith(
        status: SubAgentStatus.running,
        currentAction: tr('按人工纠偏调整中'),
        steps: [
          ...cur.steps,
          SubAgentStep(
            id: '$id-steer-$ts',
            title: tr('人工插话纠偏'),
            detail: text,
            atMs: ts,
            kind: SubAgentStepKind.humanSteer,
          ),
        ],
      );
      notifyListeners();
      _sync(
        () => subAgentSyncPort.syncSteered(id, text),
        undo: () {
          final i = _subAgents.indexWhere((s) => s.id == id);
          if (i >= 0) _subAgents[i] = cur;
        },
      );
      return;
    }
    updateSubAgent(id, (cur) {
      return cur.copyWith(
        status: SubAgentStatus.running,
        currentAction: tr('按人工纠偏调整中'),
        tokenEstimate: cur.tokenEstimate + 420,
        steps: [
          ...cur.steps,
          SubAgentStep(
            id: '$id-steer-$ts',
            title: tr('人工插话纠偏'),
            detail: text,
            atMs: ts,
            kind: SubAgentStepKind.humanSteer,
          ),
          SubAgentStep(
            id: '$id-ack-${ts + 1}',
            title: tr('已纳入隔离上下文执行（本地演示）'),
            detail: tr('已记录最新约束并保持上下文隔离，完成后仅将结论回报给组长（待后端接入 steer_sub_agent 后实时执行）。'),
            atMs: ts + 1,
            kind: SubAgentStepKind.report,
          ),
        ],
      );
    });
    unawaited(subAgentSyncPort.syncSteered(id, text));
  }

  /// 从主机拉这个小兵最近的对话，换成小兵面板的步骤（m2-spec D-54）。不是主机上的小兵、没连着时什么都不做。
  Future<void> refreshSubAgentFromHost(String id) async {
    final c = _client;
    if (c == null || !isHostSubAgent(id)) return;
    final threads = await c.listThreads(limit: 1, agentId: id);
    if (threads.isEmpty) return;
    final history = await c.history(threads.first.threadId, limit: 100);
    final idx = _subAgents.indexWhere((s) => s.id == id);
    if (idx < 0 || _client != c) return;
    final steps = <SubAgentStep>[];
    String? lastReply;
    for (final m in history) {
      final step = switch ((m.author, m.body)) {
        (HumanAuthor(), TextBody(:final text)) => (tr('人工插话纠偏'), text, SubAgentStepKind.humanSteer),
        (AgentAuthor(), TextBody(:final text)) => (tr('小兵回复'), text, SubAgentStepKind.report),
        (_, ToolCallBody(:final name)) => (tr('调用工具 {name}', {'name': name}), '', SubAgentStepKind.tool),
        (SystemAuthor(), TextBody(:final text)) => (tr('系统消息'), text, SubAgentStepKind.report),
        _ => null,
      };
      if (step == null) continue;
      if (m.author is AgentAuthor && m.body is TextBody) lastReply = (m.body as TextBody).text;
      steps.add(SubAgentStep(id: m.id, title: step.$1, detail: step.$2, atMs: m.atMs, kind: step.$3));
    }
    final cur = _subAgents[idx];
    final working = agentsWorking.contains(id);
    _subAgents[idx] = cur.copyWith(
      steps: steps,
      status: working
          ? SubAgentStatus.running
          : (cur.status == SubAgentStatus.paused ? cur.status : SubAgentStatus.idle),
      currentAction: lastReply == null ? cur.currentAction : _firstLine(lastReply),
    );
    notifyListeners();
  }

  static String _firstLine(String text) {
    final line = text.trim().split('\n').first;
    return line.length > 40 ? '${line.substring(0, 40)}…' : line;
  }

  /// 移除/解散一名小兵。
  void removeSubAgent(String id) {
    final idx = _subAgents.indexWhere((s) => s.id == id);
    if (idx < 0) return;
    final removed = _subAgents.removeAt(idx);
    notifyListeners();
    _sync(
      () => subAgentSyncPort.syncRemoved(id),
      undo: () {
        if (!_subAgents.any((s) => s.id == id)) _subAgents.insert(idx.clamp(0, _subAgents.length), removed);
      },
    );
  }

  /// 演示模式首次进入时，为前几颗在轨组长行星自动配置一组可爱的石雕小兵卫星，便于实机直接观感验证。
  void seedDemoSubAgents(List<({String agentId, String agentName})> leads, {int? nowMs}) {
    if (demoSubAgentsSeeded || leads.isEmpty) return;
    demoSubAgentsSeeded = true;
    final ts = nowMs ?? DateTime.now().millisecondsSinceEpoch;

    void add(SubAgentRecord r) {
      if (_subAgents.any((x) => x.id == r.id)) return;
      _subAgents.add(r);
    }

    final first = leads[0];
    add(
      SubAgentRecord(
        id: 'demo-sub-${first.agentId}-1',
        parentAgentId: first.agentId,
        name: tr('检索兵'),
        specialty: tr('负责查找原始资料和公开信息，输出带出处的摘录给组长。'),
        charm: StoneCharmStyle.crescent,
        tone: StoneCharmTone.gold,
        lifecycle: SubAgentLifecycle.persistent,
        status: SubAgentStatus.running,
        currentAction: tr('比对两版资料中'),
        tools: true,
        tokenEstimate: 3820,
        createdAtMs: ts - 180000,
        steps: [
          SubAgentStep(
            id: 's1-1',
            title: tr('找齐原始资料（3 个来源）'),
            detail: tr('已完成资料目录，提取要点对照表。'),
            atMs: ts - 140000,
            kind: SubAgentStepKind.tool,
          ),
          SubAgentStep(
            id: 's1-2',
            title: tr('交叉核对前后说法'),
            detail: tr('发现一处日期前后不一致，正在补标注释。'),
            atMs: ts - 60000,
            kind: SubAgentStepKind.tool,
          ),
          SubAgentStep(
            id: 's1-3',
            title: tr('阶段摘录已就绪，待组长汇总'),
            detail: tr('已整理 12 条要点，准备在全部核验完毕后回传给「{agentName}」。', {'agentName': first.agentName}),
            atMs: ts - 20000,
            kind: SubAgentStepKind.report,
          ),
        ],
      ),
    );
    add(
      SubAgentRecord(
        id: 'demo-sub-${first.agentId}-2',
        parentAgentId: first.agentId,
        name: tr('核对兵'),
        specialty: tr('核对表格的单位和加总，输出干净的表格草稿。'),
        charm: StoneCharmStyle.starlet,
        lifecycle: SubAgentLifecycle.persistent,
        status: SubAgentStatus.idle,
        currentAction: tr('待命 · 等待下一批数据'),
        tools: true,
        tokenEstimate: 1290,
        createdAtMs: ts - 160000,
        steps: [
          SubAgentStep(
            id: 's2-1',
            title: tr('完成上一轮表格加总校验'),
            detail: tr('全部 8 张对照表误差为 0，已交回组长。'),
            atMs: ts - 90000,
            kind: SubAgentStepKind.report,
          ),
        ],
      ),
    );
    add(
      SubAgentRecord(
        id: 'demo-sub-${first.agentId}-3',
        parentAgentId: first.agentId,
        name: tr('速查兵'),
        specialty: tr('组长拆活时临时派出的轻量化并行搜索分身，完成后自动收起。'),
        charm: StoneCharmStyle.comet,
        tone: StoneCharmTone.gold,
        lifecycle: SubAgentLifecycle.ephemeral,
        status: SubAgentStatus.running,
        currentAction: tr('并行查找同类做法'),
        tools: true,
        tokenEstimate: 940,
        createdAtMs: ts - 45000,
        steps: [
          SubAgentStep(
            id: 's3-1',
            title: tr('并行查找 5 个同类产品的写法'),
            detail: tr('已找到 4 个，正在补最后一个。'),
            atMs: ts - 15000,
            kind: SubAgentStepKind.tool,
          ),
        ],
      ),
    );

    if (leads.length >= 2) {
      final second = leads[1];
      add(
        SubAgentRecord(
          id: 'demo-sub-${second.agentId}-1',
          parentAgentId: second.agentId,
          name: tr('巡检兵'),
          specialty: tr('负责逐项核对发布前配置、环境变量与回归用例结果。'),
          charm: StoneCharmStyle.cloud,
          lifecycle: SubAgentLifecycle.persistent,
          status: SubAgentStatus.running,
          currentAction: tr('复核 12 项上线检查项'),
          tools: true,
          tokenEstimate: 2150,
          createdAtMs: ts - 120000,
          steps: [
            SubAgentStep(
              id: 's4-1',
              title: tr('运行配置完整性扫描'),
              detail: tr('已通过 10/12 项检查，剩余 2 项正在复验。'),
              atMs: ts - 30000,
              kind: SubAgentStepKind.tool,
            ),
          ],
        ),
      );
      add(
        SubAgentRecord(
          id: 'demo-sub-${second.agentId}-2',
          parentAgentId: second.agentId,
          name: tr('日志兵'),
          specialty: tr('压缩长段报错与构建日志，只向组长回报关键根因。'),
          charm: StoneCharmStyle.crescent,
          lifecycle: SubAgentLifecycle.persistent,
          status: SubAgentStatus.idle,
          currentAction: tr('待命 · 监听异常日志'),
          tools: false,
          tokenEstimate: 510,
          createdAtMs: ts - 110000,
          steps: [
            SubAgentStep(
              id: 's5-1',
              title: tr('最近一轮构建零警告'),
              detail: tr('已归档构建日志摘要。'),
              atMs: ts - 80000,
              kind: SubAgentStepKind.report,
            ),
          ],
        ),
      );
    }

    if (leads.length >= 3) {
      final third = leads[2];
      add(
        SubAgentRecord(
          id: 'demo-sub-${third.agentId}-1',
          parentAgentId: third.agentId,
          name: tr('校对兵'),
          specialty: tr('检查术语一致性、链接有效性并整理简短变更说明。'),
          charm: StoneCharmStyle.starlet,
          tone: StoneCharmTone.gold,
          lifecycle: SubAgentLifecycle.persistent,
          status: SubAgentStatus.idle,
          currentAction: tr('待命 · 随时校对草稿'),
          tools: false,
          tokenEstimate: 780,
          createdAtMs: ts - 95000,
          steps: [
            SubAgentStep(
              id: 's6-1',
              title: tr('完成上期周报术语校对'),
              detail: tr('修正 3 处简称不统一，已回报组长。'),
              atMs: ts - 70000,
              kind: SubAgentStepKind.report,
            ),
          ],
        ),
      );
    }

    notifyListeners();
  }

  // ---------- 并发任务进度与每日固定例行（方案 A 裸悬细条 + 下缘护盾轨，详见 ui/shell/task_progress.dart） ----------
  //
  // 演示模式和测试用的本地进度池在 [LocalTaskProgress]（local_task_progress.dart）；这里只留门面，原来的调用方不用改。
  late final LocalTaskProgress _localProgress = LocalTaskProgress(
    agentName: agentName,
    roleName: roleName,
    onChanged: notifyListeners,
  );

  /// 演示模式是否已完成首轮并发进度与每日例行注入。
  bool get demoTaskProgressSeeded => _localProgress.demoSeeded;

  /// 本地池的同步端口（演示模式用），见 [LocalTaskProgress.syncPort]。
  TaskProgressSyncPort get taskProgressSyncPort => _localProgress.syncPort;
  set taskProgressSyncPort(TaskProgressSyncPort port) => _localProgress.syncPort = port;

  List<TaskProgressItem> get localProgressRuns => _localProgress.runs;
  List<DailyRoutineItem> get localRoutines => _localProgress.routines;

  /// 顶部进度条、下拉双栏面板、天穹星球悬停 ETA 卡三处共用的统一只读快照。
  TaskProgressSnapshot taskProgressSnapshot({required List<BotBody> bodies, int? nowMs}) =>
      TaskProgressSnapshot.collect(
        bodies: bodies,
        roles: allRoles,
        tasks: tasks,
        agentsWorking: agentsWorking,
        pausedAgentIds: pausedAgents.keys.toSet(),
        schedules: schedules,
        subAgents: _subAgents,
        hostProgress: progress,
        localRuns: _localProgress.runs,
        localRoutines: _localProgress.routines,
        nowMs: nowMs,
      );

  /// 派发一条新并发任务（立即按最新时间戳压入顶部最左侧头位）。
  TaskProgressItem dispatchLocalProgressTask(
    CreateTaskProgressDraft draft, {
    required List<BotBody> bodies,
    int? nowMs,
  }) => _localProgress.dispatch(draft, bodies: bodies, nowMs: nowMs);

  /// 新增一条每日固定例行（立即追加到下缘 3.5px 护盾例行轨）。
  DailyRoutineItem addLocalRoutine(CreateTaskProgressDraft draft, {required List<BotBody> bodies, int? nowMs}) =>
      _localProgress.addRoutine(draft, bodies: bodies, nowMs: nowMs);

  /// 立即触发一条固定例行：真实主机例行走 `runSchedule` 并刷新列表，本地例行立即在顶部最左压入运行段。
  Future<String?> triggerRoutineNow(DailyRoutineItem item, {int? nowMs}) async {
    if (item.source == TaskProgressSource.backendSchedule && connected && item.schedule != null) {
      final result = await client.runSchedule(item.id);
      try {
        schedules = await client.listSchedules();
      } on RequestError {
        // 刷新失败不影响本次触发结果。
      }
      notifyListeners();
      unawaited(taskProgressSyncPort.syncRoutineTriggered(item));
      return result.message.threadId;
    }
    _localProgress.triggerRoutine(item, nowMs: nowMs);
    return null;
  }

  /// 本地演示闭环：把某条并发任务标记完成（同步更新关联例行槽为绿色完成）。
  void completeLocalProgressRun(String id, {int? nowMs}) => _localProgress.complete(id, nowMs: nowMs);

  /// 本地演示闭环：解除一条受阻任务的阻塞并恢复推进。
  void unblockLocalProgressRun(String id) => _localProgress.unblock(id);

  /// 演示模式首次进入时，按当前在轨星球自动注入一组并发任务 + 5 项每日固定例行，方便实机立即预览。
  void seedDemoTaskProgress(List<BotBody> bodies, {int? nowMs}) => _localProgress.seedDemo(bodies, nowMs: nowMs);

  // ---------- 通知（F-16） ----------

  /// 这台设备的通知设置；还没拉到、或者主机太旧没有这个请求时为空。
  NotifySettings? notify;

  /// 系统允不允许这个 App 弹通知；还没问过时为空。
  bool? notificationsAllowed;

  /// App 在不在前台（窗口有焦点、手机上没切走）。在前台时不弹通知，界面自己会更新。
  bool get foreground => _notifications.foreground;

  /// 点了通知、还没被主界面处理的去向：`(threadId,)`，threadId 为空是去“待办”。
  (String?,)? pendingOpen;

  /// 点过几次通知；桌面上每点一次把窗口叫出来一次（F-17）。
  int alertTaps = 0;

  bool _disposed = false;
  late final _notifications = NotificationSession(notifier, presenceEvery);

  /// 新对话发给谁；null 是“自动分派”。
  String? agentForNew;
  bool _agentForNewChosen = false;

  bool get connected => status == ConnStatus.open;

  /// 连着的客户端，给“管理”的各页直接发请求用（F-18）；没连上时抛错。
  IpClient get client {
    final c = _client;
    if (c == null || c.status != ConnStatus.open) throw RequestError(tr('尚未连接'));
    return c;
  }

  /// 重新问一次主机这台设备是谁、什么权限（在设备页改了自己的权限后用）。
  Future<void> refreshMe() async {
    me = await client.whoAmI();
    notifyListeners();
  }

  bool get isAdmin => me?.scope == Scope.admin;

  List<Approval> get pendingApprovals => approvals.where((a) => a.pending).toList();
  List<Task> get blockedTasks => tasks.where((t) => t.status == 'blocked').toList();

  /// 所有处于「任务已完成 · 待审批」的统一列表（左中下泊位、左上角待办、三栏窗同源读取）。
  List<CompletionApproval> get pendingCompletionApprovals => CompletionApproval.collect(
    approvals: approvals,
    tasks: tasks,
    agentName: agentName,
    localPending: _localCompletionApprovals,
  );

  /// 某位员工当前的主待审批记录（若存在，其星球缩小离轨并停泊到左中下底栏）。
  CompletionApproval? completionApprovalForAgent(String agentId) {
    for (final item in pendingCompletionApprovals) {
      if (item.agentId == agentId) return item;
    }
    return null;
  }

  /// 导航角标：待决定的卡片 + 受阻的任务 + 未重复计数的完成待审批任务，与左上角红绿灯待办保持一致。
  int get inboxCount {
    final regularApprovals = pendingApprovals.where((a) => !a.isTaskCompletion).length;
    return regularApprovals + blockedTasks.length + pendingCompletionApprovals.length;
  }

  /// 触发一条本地模拟的「完成待审批」记录，供没连主机时演示。
  /// 若该员工已存在本地待审批项则忽略重复添加。
  void triggerDemoCompletionApproval({
    required String agentId,
    required String agentName,
    String? taskTitle,
    String? summary,
    int? nowMs,
  }) {
    if (completionApprovalForAgent(agentId) != null) return;
    final ts = nowMs ?? DateTime.now().millisecondsSinceEpoch;
    completionReworkAgents.remove(agentId);
    _localCompletionApprovals.add(
      CompletionApproval(
        id: 'demo:$agentId:$ts',
        agentId: agentId,
        agentName: agentName,
        taskTitle: taskTitle ?? tr('{agentName} 提交的阶段交付物', {'agentName': agentName}),
        summary: summary ?? tr('任务执行完毕，结果已整理就绪，等待你的审批验收后归档。'),
        createdAtMs: ts,
        source: CompletionSource.localDemo,
      ),
    );
    notifyListeners();
  }

  /// 统一的「完成待审批」决策入口（由左中下泊位打开的三栏工作窗与左上角待办卡片共同调用，保证双向同步）。
  ///
  /// 规则 2：
  /// - [CompletionDecision.approve]：记录通过时间（桌面外壳据此自动解除该员工的手动轨道 pin 并飞回自动排轨）；
  /// - [CompletionDecision.reject]：标记回活跃修改态（星球飞回中环/内环继续处理）。
  /// [note] 是附的话：打回时写要改什么，主机写进负责人的对话，叫他接着改。
  Future<void> decideCompletionApproval(CompletionApproval item, CompletionDecision decision, {String? note}) async {
    final now = DateTime.now().millisecondsSinceEpoch;
    switch (item.source) {
      case CompletionSource.backendApproval:
        // 主机的验收卡片（m2-spec D-41）：choice 0 = 通过（任务结项，主机解除轨道固定），1 = 打回修改（任务退回进行中）。
        final approval = item.approval;
        if (approval != null) {
          await resolveApproval(approval, decision == CompletionDecision.approve ? 0 : 1, note: note);
        }
      case CompletionSource.backendTask:
        // 只看到了 `pending_approval` 的任务、没有卡片：改成 done / in_progress，主机当作在卡片上选。
        final task = item.task;
        if (task != null) {
          await updateTask(task, decision == CompletionDecision.approve ? 'done' : 'in_progress');
        }
      case CompletionSource.localDemo:
        _localCompletionApprovals.removeWhere((x) => x.id == item.id);
    }

    if (decision == CompletionDecision.approve) {
      completionReworkAgents.remove(item.agentId);
      completionApprovedAtMs[item.agentId] = now;
    } else {
      completionReworkAgents.add(item.agentId);
    }
    notifyListeners();
  }

  String agentName(String id) {
    for (final a in allAgents) {
      if (a.id == id) return a.name;
    }
    return id;
  }

  /// 打开着的对话现在找谁：上次接手的员工，或者新对话选的那位；null 是自动分派。
  String? get currentAgent {
    final id = threadId;
    if (id != null && threadAgent.containsKey(id)) return threadAgent[id];
    return agentForNew;
  }

  // ---------- 主机 ----------

  Future<void> init() async {
    await _notifications.init(lockPush?.channel, _alertTapped, _syncLockPush);
    if (_disposed) return;
    await _openSaved();
    if (_disposed) return;
    ready = true;
    notifyListeners();
  }

  /// 回到上次用的：本机，或者配对过的主机。
  Future<void> _openSaved() async {
    if (kernel != null && await _localModeSaved()) {
      await useThisComputer();
    } else {
      await _connectSaved();
    }
  }

  /// “连接主机”页上的“重试”：装好或解锁了密钥环以后再读一次。
  Future<void> retryStorage() async {
    await _openSaved();
    notifyListeners();
  }

  Future<bool> _localModeSaved() async {
    try {
      return await prefs?.read(_localModeKey) == 'on';
    } catch (_) {
      return false;
    }
  }

  /// 连上次用的那台主机；没配对过时什么都不做。安全存储读不出来时留下 [storageNote]，不抛错：
  /// 抛出去的话 App 打开后一直是空白窗口。
  Future<void> _connectSaved() async {
    storageNote = null;
    try {
      final hosts = await store.hosts();
      if (hosts.isEmpty) return;
      final token = await store.token(hosts.first.address);
      if (token != null) _connect(hosts.first, token);
    } catch (e) {
      storageNote = storageProblem(tr('系统的安全存储读不出来，不知道以前连过哪台主机。'), e);
    }
  }

  /// 配对：先确认安全存储能用，再用一次性的配对码换令牌，存好后连上。
  Future<void> pair(HostAddress address, String code, {bool trusted = false}) async {
    try {
      await store.probe();
    } catch (e) {
      throw PairingError(storageProblem(tr('系统的安全存储用不了，令牌没地方放。'), e));
    }
    final claimed = await _pairer(address, code);
    final entry = HostEntry(address: address, deviceName: claimed.device.name, trusted: trusted);
    await store.save(entry, claimed.token);
    _connect(entry, claimed.token);
    notifyListeners();
  }

  /// 断开并删掉这台主机和它的令牌。主机那边的设备记录要在控制台“设备”页吊销。
  Future<void> forgetHost() async {
    final h = host;
    if (h != null) await lockPush?.forget(_client?.status == ConnStatus.open ? _client : null, h.address.text);
    await _disconnect();
    if (h != null) await store.forget(h.address);
    _reset();
    host = null;
    nodes = [];
    node = null;
    notifyListeners();
  }

  void _connect(HostEntry entry, String token) {
    if (_disposed) return;
    host = entry;
    rejected = null;
    final client = _clientFactory(entry.address, token);
    _client = client;
    _token = token;
    nodes = [];
    node = null;
    nodeNotice = null;
    _restoreNodePending = true;
    _subs
      ..add(client.statusChanges.listen(_onStatus))
      ..add(client.events.listen(_onEvent))
      ..add(client.lagged.listen((_) => unawaited(_loadAll())))
      ..add(client.alerts.listen(_onAlert))
      ..add(client.dismissals.listen((tag) => unawaited(notifier.cancel(tag))))
      ..add(client.nodeFrames.listen(_onNodeFrame));
    status = ConnStatus.connecting;
    client.connect();
  }

  Future<void> _disconnect() async {
    if (_client != null) {
      _queuedAlert = null;
      _nodeDrafts.clear();
      pendingOpen = null;
      pendingOverview = null;
      nodeNotice = null;
      _nodeEpoch++;
    }
    // 取消订阅不用等：不再有事件进来就行。
    for (final s in _subs) {
      unawaited(s.cancel());
    }
    _subs.clear();
    final c = _client;
    _client = null;
    _token = null;
    _notifications.disconnect();
    _progressTimer?.cancel();
    _progressTicker?.cancel();
    _progressTicker = null;
    await c?.dispose();
    status = ConnStatus.closed;
  }

  void _reset() {
    pricing = null;
    pricingError = null;
    _loaded = false;
    localTools?.forgetView();
    me = null;
    _orgRequestsOnHost = true;
    roles = [];
    _setHostAgents(const []);
    threads = [];
    approvals = [];
    tasks = [];
    schedules = [];
    reports = [];
    spend = null;
    modelSlots = [];
    _hostPushesTurnUpdates = false;
    progress = null;
    progressOnHost = false;
    importanceOnHost = false;
    _importanceDirty.clear();
    contentionFeed.clear();
    hasRules = false;
    threadId = null;
    messages = [];
    drafts.clear();
    threadAgent.clear();
    turnNote.clear();
    agentsWorking.clear();
    pausedAgents.clear();
    agentFailures.clear();
    _localCompletionApprovals.clear();
    completionApprovedAtMs.clear();
    completionReworkAgents.clear();
    agentForNew = null;
    _agentForNewChosen = false;
    loadError = null;
    notify = null;
  }

  /// App 回到前台：断着的话马上重连。
  void resumed() => _client?.reconnectNow();

  void _onStatus(ConnStatus s) {
    final c = _client;
    if (c == null) return;
    status = s;
    rejected = c.rejected;
    serverProtocol = c.serverProtocol;
    outdated = c.outdated;
    // 重连时服务端补发了断开期间的事件，界面已经跟上，不用整个重新拉（D-29）。
    if (s == ConnStatus.open && (!c.resumed || _queuedAlert != null)) unawaited(_loadAll());
    // 补发了事件也要重拉进度：断开期间时间在走，主机的估算变了。
    if (s == ConnStatus.open && c.resumed) _refreshProgressSoon();
    if (s == ConnStatus.open) {
      _notifications.connect(c.presence);
      // 第一次连上时向系统要通知权限：配对以前问，人还不知道要通知什么。
      if (notificationsAllowed == null) {
        unawaited(askNotificationPermission());
      } else {
        unawaited(_syncLockPush());
      }
    } else {
      _notifications.disconnect();
    }
    notifyListeners();
  }

  // ---------- 通知（F-16） ----------

  /// 向系统要通知权限。“我”页上被拒绝后可以再点一次。
  Future<void> askNotificationPermission() async {
    final allowed = await notifier.requestPermission();
    if (_disposed) return;
    notificationsAllowed = allowed;
    notifyListeners();
    await _syncLockPush();
  }

  /// 连着主机时登记锁屏推送（F-21）：同一个订阅再告诉主机一次，令牌变了换新的。
  Future<void> _syncLockPush() async {
    final push = lockPush;
    final c = _client;
    final h = host;
    if (push == null || c == null || h == null || c.status != ConnStatus.open) return;
    await push.sync(c, h.address.text, permitted: notificationsAllowed == true);
  }

  /// “我”页的锁屏推送开关。
  Future<void> setLockPush(bool on) async {
    final push = lockPush;
    final h = host;
    if (push == null || h == null) return;
    final c = _client;
    await push.setEnabled(on, c != null && c.status == ConnStatus.open ? c : null, h.address.text);
    if (!_disposed) notifyListeners();
  }

  /// 服务端已按这台设备的设置筛过；这里只管弹不弹：App 在前台时不弹。
  void _onAlert(Alert a) {
    if (foreground) return;
    unawaited(notifier.show(a));
  }

  /// [payload] 是对话 id；总控转来的节点通知是“节点 id + 换行 + 对话 id”（[alertPayload]）。
  void _alertTapped(String? payload) {
    // 冷启动时通知可能早于连接和节点列表。只保留最近一次点击。
    _queuedAlert = parseAlertPayload(payload);
    pendingOpen = null;
    pendingOverview = null;
    alertTaps++;
    if (connected && !_restoreNodePending) _routeAlert();
    notifyListeners();
  }

  void _routeAlert() {
    final tap = _queuedAlert;
    if (tap == null) return;
    final (id, thread) = tap;
    final target = id ?? kLocalNode;
    // 未标节点的通知属于总控或单台主机，不能在当前远端打开同名对话。
    if (target != kLocalNode && !nodes.any((n) => n.id == target && n.state == w.NodeState.online)) {
      _queuedAlert = null;
      final notice = tr('通知对应的节点不可用，未打开对话');
      if (hasNodes) {
        pendingOverview = target == '*' ? '' : notice;
      } else {
        nodeNotice = notice;
      }
      return;
    }
    if (target != (node ?? kLocalNode)) {
      unawaited(_switchNode(target));
      return;
    }
    if (!_loaded) return;
    _queuedAlert = null;
    pendingOpen = (thread,);
  }

  /// 关掉推进去的页面，回主界面打开这个对话（“管理”各页里点“对话”时用）。
  void openThreadFromAnywhere(String threadId) {
    pendingOpen = (threadId,);
    notifyListeners();
  }

  /// 岗位名；没有名字时用 id。
  String roleName(String id) {
    for (final r in roles) {
      if (r.id == id) return r.name ?? r.id;
    }
    return id;
  }

  /// 主界面处理完点通知的去向后调。
  (String?,)? takePendingOpen() {
    final p = pendingOpen;
    pendingOpen = null;
    return p;
  }

  /// App 切到前台或后台（窗口得到、失去焦点）。
  void setForeground(bool value) => _notifications.setForeground(value);

  /// 改这台设备的通知设置。
  Future<void> saveNotify(NotifySettings s) async {
    final c = _client;
    if (c == null) throw RequestError(tr('尚未连接'));
    notify = await c.setNotifySettings(s);
    notifyListeners();
  }

  Future<void> _loadAll() async {
    final c = _client;
    if (c == null) return;
    final epoch = _nodeEpoch;
    bool current() => _client == c && _nodeEpoch == epoch;
    try {
      final identity = await c.whoAmI();
      if (!current()) return;
      me = identity;
      try {
        final list = await c.listNodes();
        if (!current()) return;
        nodes = list;
        if (_restoreNodePending) {
          final requested = _queuedAlert?.$1;
          if (_queuedAlert == null ||
              (requested != null &&
                  requested != kLocalNode &&
                  !nodes.any((n) => n.id == requested && n.state == w.NodeState.online))) {
            await _restoreNode(c);
          } else {
            _restoreNodePending = false;
            if (nodes.isNotEmpty && (requested == null || requested == kLocalNode)) unawaited(_saveNode(null));
          }
        }
      } on RequestError {
        if (!current()) return;
        // 旧主机没有节点列表：当单台主机。
        nodes = [];
        _restoreNodePending = false;
      }
      if (!current()) return;
      if (node != null && nodes.isNotEmpty && currentNode == null) {
        _queuedAlert = null;
        await _switchNode(null, notice: tr('节点 {name} 已移除，回到总控', {'name': node!}));
        return;
      }
      _routeAlert();
      if (!current()) return;
      final r = await Future.wait<Object>([
        c.listRoles(),
        c.listAgents(),
        c.listThreads(),
        c.hasRules(),
        c.listApprovals(),
        c.listTasks(),
        c.listReports(),
        c.spendToday(),
      ]);
      if (!current()) return;
      roles = r[0] as List<Role>;
      _setHostAgents(r[1] as List<Agent>);
      _setThreads(r[2] as List<ThreadSummary>);
      hasRules = r[3] as bool;
      approvals = r[4] as List<Approval>;
      tasks = r[5] as List<Task>;
      reports = r[6] as List<ReportInfo>;
      spend = r[7] as SpendToday;
      try {
        final off = await c.listMemoryOffThreads();
        if (!current()) return;
        memoryOff = off.toSet();
      } on RequestError {
        if (!current()) return;
        // 主机太旧，没有对话记忆开关。
        memoryOff = null;
      }
      try {
        final settings = await c.getNotifySettings();
        if (!current()) return;
        notify = settings;
      } on RequestError {
        if (!current()) return;
        // 主机太旧，没有通知设置。
        notify = null;
      }
      try {
        final pins = await c.listOrbitPins();
        if (!current()) return;
        orbitPinsOnHost = true;
        _applyHostOrbitPins(pins);
      } on RequestError {
        if (!current()) return;
        // 主机太旧，没有星图轨道表：拖好的轨道只留在本机。
        orbitPinsOnHost = false;
      }
      try {
        final table = await c.listAgentImportance();
        if (!current()) return;
        importanceOnHost = true;
        _applyHostImportance(table);
      } on RequestError {
        if (!current()) return;
        // 主机太旧，没有重要度表：调好的星球大小只留在本机，主机排队不看它。
        importanceOnHost = false;
      }
      try {
        final paused = await c.listPausedAgents();
        if (!current()) return;
        pausedAgents.clear();
        for (final p in paused) {
          _applyHostPause(p.agentId, p.pausedBy ?? '');
        }
      } on RequestError {
        if (!current()) return;
        // 主机太旧，不会暂停：小兵的暂停只在本机。
        pausedAgents.clear();
      }
      try {
        final queues = await c.listResourceContention();
        if (!current()) return;
        contentionFeed.replaceAll([for (final q in queues) ?_contentionSnapshot(q)]);
      } on RequestError {
        if (!current()) return;
        // 主机太旧，不会排队。
        contentionFeed.clear();
      }
      try {
        final board = await c.listProgress();
        if (!current()) return;
        progress = board;
        progressOnHost = true;
        _startProgressTicker();
      } on RequestError {
        if (!current()) return;
        // 主机太旧，没有进度表：星球头顶不画进度条，待办里没有时间轴。
        progress = null;
        progressOnHost = false;
      }
      if (isAdmin) {
        try {
          final list = await c.listSchedules();
          if (!current()) return;
          schedules = list;
        } on RequestError {
          if (!current()) return;
          schedules = [];
        }
        await _loadModelSlots(c);
        if (current() && localMode) await _verifyPrices(c);
      } else {
        schedules = [];
        modelSlots = [];
      }
      if (!current()) return;
      if (!_agentForNewChosen) agentForNew = hasRules || agents.isEmpty ? null : agents.first.id;
      loadError = null;
      _loaded = true;
      _routeAlert();
      if (!current()) return;
      notifyListeners();
      unawaited(refreshTools());
      if (threadId != null) await _loadThread();
    } on RequestError catch (e) {
      // 连接断了的话重连后会再拉一遍。
      if (current() && c.status == ConnStatus.open) {
        loadError = tr('加载失败：{e}', {'e': e});
        notifyListeners();
      }
    }
  }

  // ---------- 对话 ----------

  Future<void> openThread(String id) async {
    threadId = id;
    messages = [];
    drafts.clear();
    notifyListeners();
    await _loadThread();
  }

  void startNewChat() {
    threadId = null;
    messages = [];
    drafts.clear();
    notifyListeners();
  }

  void chooseAgent(String? agentId) {
    final id = threadId;
    if (id != null) {
      if (agentId == null) {
        threadAgent.remove(id);
      } else {
        threadAgent[id] = agentId;
      }
    } else {
      agentForNew = agentId;
      _agentForNewChosen = true;
    }
    notifyListeners();
  }

  /// 关掉或重新打开一个对话的记忆（要“管理”权限）。关掉时这个对话已提炼进岗位记忆的内容会被抹掉。
  Future<void> setThreadMemory(String id, {required bool enabled}) async {
    memoryOffChanged(await client.setThreadMemory(id, enabled: enabled));
  }

  /// 主机回了新的“关掉了记忆的对话”清单（对话页和记忆页共用）。
  void memoryOffChanged(List<String> off) {
    memoryOff = off.toSet();
    notifyListeners();
  }

  Future<void> _loadThread() async {
    final c = _client;
    final id = threadId;
    if (c == null || id == null) return;
    final epoch = _nodeEpoch;
    final list = await c.history(id);
    if (_client != c || _nodeEpoch != epoch || threadId != id) return;
    messages = list;
    for (final m in list.reversed) {
      if (m.author case AgentAuthor(:final agentId)) {
        threadAgent[id] = agentId;
        break;
      }
    }
    notifyListeners();
  }

  // ---------- 聊天附件（m2-spec D-51，详见 attachments.dart） ----------

  /// 选文件的办法；测试里换掉，不弹系统的选文件框。
  FilePicker pickFiles = pickFilesWithSystemDialog;

  /// 输入框里待发的附件：选到就上传，发消息时一起带上。挂在 [AppState] 上，窗口在三栏和窄屏之间切换时不丢。
  final _nodeDrafts = <String, List<DraftAttachment>>{};
  List<DraftAttachment> get draftAttachments => _nodeDrafts.putIfAbsent(node ?? kLocalNode, () => []);

  /// 取过的附件内容（显示图片用），同一个附件只取一次。
  final _attachmentBytes = <String, Future<Uint8List>>{};

  /// 主机读删掉了的附件时报的错里有这几个字（m2-spec D-61）。
  static const _hostSaysDeleted = '已删除'; // l10n: 不翻译

  /// 知道已经删掉了的附件（m2-spec D-61）：收到 `attachment_deleted`、或者读的时候主机说删了。消息里显示“已删除”。
  final deletedAttachments = <String>{};

  /// 待发的附件里有没有还在传的。
  bool get attachmentsUploading => draftAttachments.any((d) => d.uploading);

  /// 待发的附件里传好了的。
  List<Attachment> get readyAttachments => [for (final d in draftAttachments) ?d.uploaded];

  /// 选文件并上传，传好的加进待发的附件。太大的、超出个数的、主机拒了的也列着，带上原因，可以去掉。
  Future<void> attachFiles() async {
    final c = _client;
    if (c == null || !connected) throw const RequestError('尚未连接');
    final epoch = _nodeEpoch;
    final picked = await pickFiles();
    if (_client != c || _nodeEpoch != epoch) return;
    final uploads = <Future<void>>[];
    for (final f in picked) {
      final d = DraftAttachment(f.name, f.bytes.length);
      draftAttachments.add(d);
      if (draftAttachments.length > maxAttachmentsPerMessage) {
        d.error = tr('一条消息最多带 {n} 个附件', {'n': maxAttachmentsPerMessage});
      } else if (f.bytes.length > maxAttachmentBytes) {
        d.error = tr('太大了，最大 {n} MiB', {'n': maxAttachmentBytes ~/ 1024 ~/ 1024});
      } else if (f.bytes.isEmpty) {
        d.error = tr('是空文件');
      } else {
        uploads.add(() async {
          try {
            d.uploaded = await c.uploadAttachment(f.name, f.bytes);
          } on RequestError catch (e) {
            d.error = tr('没传上去：{e}', {'e': e});
          }
          notifyListeners();
        }());
      }
    }
    notifyListeners();
    await Future.wait(uploads);
  }

  /// 去掉一个待发的附件（主机上已经存了的留着，不发就是了）。
  void removeDraftAttachment(DraftAttachment d) {
    if (draftAttachments.remove(d)) notifyListeners();
  }

  /// 一个附件的内容（显示图片用）；取过的直接用，取失败的下次再取。
  Future<Uint8List> attachmentBytes(String attachmentId) {
    final c = _client;
    if (c == null) return Future.error(const RequestError('尚未连接'));
    final epoch = _nodeEpoch;
    return _attachmentBytes.putIfAbsent(attachmentId, () {
      final f = c.readAttachment(attachmentId);
      f.catchError((Object e) {
        if (_nodeEpoch != epoch) return Uint8List(0);
        _attachmentBytes.remove(attachmentId);
        // 主机说删了（D-61）：记下，消息里显示“已删除”，不再去取。
        if (e is RequestError && e.message.contains(_hostSaysDeleted) && deletedAttachments.add(attachmentId)) {
          notifyListeners();
        }
        return Uint8List(0);
      });
      return f;
    });
  }

  /// 删掉一个附件（m2-spec D-61，管理权限）：主机只留说明，员工工作目录里的副本也删掉。回删掉了几份副本。
  Future<int> deleteAttachment(String attachmentId) async {
    final c = _client;
    if (c == null || !connected) throw RequestError(tr('尚未连接'));
    final epoch = _nodeEpoch;
    final copies = await c.deleteAttachment(attachmentId);
    if (_nodeEpoch != epoch) return copies;
    _markAttachmentDeleted(attachmentId);
    notifyListeners();
    return copies;
  }

  void _markAttachmentDeleted(String attachmentId) {
    deletedAttachments.add(attachmentId);
    _attachmentBytes.remove(attachmentId);
  }

  /// 发一条消息，带上传好的待发附件；发出去后这些附件从输入框里拿掉。新对话的第一条发出后，这个对话就是打开着的对话。
  Future<void> send(String text) async {
    final c = _client;
    if (c == null) throw RequestError(tr('尚未连接'));
    final epoch = _nodeEpoch;
    final draftsForNode = draftAttachments;
    final sending = [
      for (final d in draftsForNode)
        if (d.uploaded != null) d,
    ];
    final early = threadId == null ? _beforeThread = <Message>[] : const <Message>[];
    final SendResult res;
    try {
      res = await c.send(
        text,
        agentId: currentAgent,
        threadId: threadId,
        attachments: [for (final d in sending) d.uploaded!.id],
      );
    } finally {
      if (identical(_beforeThread, early)) _beforeThread = null;
    }
    draftsForNode.removeWhere(sending.contains);
    if (_client != c || _nodeEpoch != epoch) return;
    final m = res.message;
    final agent = res.agentId;
    if (agent != null) threadAgent[m.threadId] = agent;
    if (res.routedReason != null && agent != null) {
      turnNote[m.threadId] = tr('自动分派给 {name}。{routedReason}', {
        'name': agentName(agent),
        'routedReason': res.routedReason,
      });
    } else if (res.approvalId != null) {
      turnNote[m.threadId] = tr('路由拿不准，已在“待办”里发起决策卡片，选定岗位后员工会接着处理。');
    }
    threadId ??= m.threadId;
    for (final x in [m, ...early]) {
      _addMessage(x);
    }
    notifyListeners();
  }

  Future<void> resolveApproval(Approval a, int choice, {String? note}) async {
    final c = _client;
    if (c == null) throw RequestError(tr('尚未连接'));
    final epoch = _nodeEpoch;
    final result = await c.resolveApproval(a.id, choice, note: note);
    if (_nodeEpoch != epoch) return;
    _upsertApproval(result);
    notifyListeners();
  }

  void _upsertApproval(Approval a) {
    approvals = [a, ...approvals.where((x) => x.id != a.id)]..sort((x, y) => y.createdAtMs.compareTo(x.createdAtMs));
  }

  /// 新建任务，指定负责人时主机另开一个对话交给他。
  Future<Task> createTask(
    String title, {
    String? description,
    String? assignee,
    int? dueMs,
    bool needsApproval = false,
  }) async {
    final c = _client;
    if (c == null) throw RequestError(tr('尚未连接'));
    final epoch = _nodeEpoch;
    final t = await c.createTask(
      title,
      description: description,
      assignee: assignee,
      dueMs: dueMs,
      needsApproval: needsApproval,
    );
    if (_nodeEpoch != epoch) return t;
    tasks = [t, ...tasks.where((x) => x.id != t.id)];
    notifyListeners();
    return t;
  }

  /// 改任务的状态（待办里受阻的任务、完成的任务）。
  Future<void> updateTask(Task t, String status) async {
    final c = _client;
    if (c == null) throw RequestError(tr('尚未连接'));
    final epoch = _nodeEpoch;
    final next = await c.updateTask(t.id, status: status);
    if (_nodeEpoch != epoch) return;
    tasks = [next, ...tasks.where((x) => x.id != next.id)]..sort((a, b) => b.updatedAtMs.compareTo(a.updatedAtMs));
    notifyListeners();
  }

  /// 改任务的标题、截止时间（m2-spec D-48）。只发变了的；[clearDue] 是去掉截止时间。都没变时不发请求。
  Future<void> editTask(Task t, {String? title, int? dueMs, bool clearDue = false}) async {
    final c = _client;
    if (c == null) throw RequestError(tr('尚未连接'));
    final newTitle = title?.trim();
    final sendTitle = newTitle != null && newTitle != t.title ? newTitle : null;
    final sendDue = dueMs != null && dueMs != t.dueMs ? dueMs : null;
    final sendClear = clearDue && t.dueMs != null;
    if (sendTitle == null && sendDue == null && !sendClear) return;
    final epoch = _nodeEpoch;
    final next = await c.updateTask(t.id, title: sendTitle, dueMs: sendDue, clearDue: sendClear);
    if (_nodeEpoch != epoch) return;
    tasks = [next, ...tasks.where((x) => x.id != next.id)]..sort((a, b) => b.updatedAtMs.compareTo(a.updatedAtMs));
    notifyListeners();
  }

  /// 报告是谁写的：先在报告列表里找这个路径，找不到就用 `hint`（比如写这条消息的员工）。
  /// 协调员转述研究员的报告时 hint 是协调员，列表里能找到真正写报告的人（和控制台一样）。
  String? reportOwner(String path, String? hint) {
    final found = reports.where((r) => r.path == path).toList();
    if (hint != null && found.any((r) => r.agentId == hint)) return hint;
    return found.isNotEmpty ? found.first.agentId : hint;
  }

  /// 读一份报告。列表里还没有这份时先刷新一次列表。
  Future<ReportText> readReport(String path, {String? hint}) async {
    final c = _client;
    if (c == null) throw RequestError(tr('尚未连接'));
    if (!reports.any((r) => r.path == path)) {
      final epoch = _nodeEpoch;
      try {
        final list = await c.listReports();
        if (epoch == _nodeEpoch) reports = list;
      } on RequestError {
        // 读不到列表就用 hint 试。
      }
      if (_nodeEpoch != epoch) throw RequestError(tr('节点已切换，请重新打开报告'));
    }
    final agent = reportOwner(path, hint);
    if (agent == null) throw RequestError(tr('找不到报告 {path}', {'path': path}));
    return c.readReport(agent, path);
  }

  Timer? _reportsTimer;
  Timer? _spendTimer;

  /// 这台主机会不会在一轮结束时推费用和报告（D-52）。收到过 `spend_changed` 或 `reports_changed` 才算；
  /// 旧主机不推，App 照旧在一轮结束后重拉。换主机、重连时重来。
  bool _hostPushesTurnUpdates = false;
  Timer? _progressTimer;
  Timer? _progressTicker;

  /// 多久重拉一次进度表，即使没有事件：停着的任务过一阵才算“要人看”，预计的时刻也随时间变。
  static const progressEvery = Duration(seconds: 60);

  /// 员工走了一步、一轮开始或结束、任务或卡片变了以后重拉进度表，合并短时间内的多次（员工一步一条消息，可能很密）。
  void _refreshProgressSoon() {
    if (!progressOnHost) return;
    _progressTimer?.cancel();
    _progressTimer = Timer(const Duration(seconds: 1), () async {
      final c = _client;
      if (c == null || !connected) return;
      try {
        final epoch = _nodeEpoch;
        final board = await c.listProgress();
        if (_client != c || _nodeEpoch != epoch) return;
        progress = board;
        notifyListeners();
      } on RequestError {
        // 断线重连后会整个重新拉。
      }
    });
  }

  void _startProgressTicker() {
    _progressTicker?.cancel();
    _progressTicker = Timer.periodic(progressEvery, (_) => _refreshProgressSoon());
  }

  /// 一轮结束后刷新今天的费用（合并短时间内的多次）。
  void _refreshSpendSoon() {
    _spendTimer?.cancel();
    _spendTimer = Timer(const Duration(milliseconds: 500), () async {
      final c = _client;
      if (c == null || !connected) return;
      try {
        final epoch = _nodeEpoch;
        final result = await c.spendToday();
        if (_client != c || _nodeEpoch != epoch) return;
        spend = result;
        notifyListeners();
      } on RequestError {
        // 断线重连后会整个重新拉。
      }
    });
  }

  /// 拉模型槽列表（m2-spec D-53）；旧主机没有这个请求时留空，表单照旧手填。
  Future<void> _loadModelSlots(IpClient c) async {
    final epoch = _nodeEpoch;
    try {
      final slots = await c.listModelSlots();
      if (_client == c && epoch == _nodeEpoch) modelSlots = slots;
    } on RequestError {
      if (_client == c && epoch == _nodeEpoch) modelSlots = [];
    }
  }

  Timer? _schedulesTimer;

  /// 主机推了 `schedules_changed`（D-52）：管理设备重拉定时任务表（合并短时间内的多次）。
  void _refreshSchedulesSoon() {
    if (!isAdmin) return;
    _schedulesTimer?.cancel();
    _schedulesTimer = Timer(const Duration(milliseconds: 300), () async {
      final c = _client;
      if (c == null || !connected) return;
      try {
        final epoch = _nodeEpoch;
        final result = await c.listSchedules();
        if (_client != c || _nodeEpoch != epoch) return;
        schedules = result;
        notifyListeners();
      } on RequestError {
        // 断线重连后会整个重新拉。
      }
    });
  }

  /// 一轮结束后员工可能写了新报告，刷新列表（合并短时间内的多次）。
  void _refreshReportsSoon() {
    _reportsTimer?.cancel();
    _reportsTimer = Timer(const Duration(milliseconds: 800), () async {
      final c = _client;
      if (c == null || !connected) return;
      try {
        final epoch = _nodeEpoch;
        final result = await c.listReports();
        if (_client != c || _nodeEpoch != epoch) return;
        reports = result;
        notifyListeners();
      } on RequestError {
        // 断线重连后会整个重新拉。
      }
    });
  }

  /// 换上主机的星图轨道表：只换主机上的员工，本地新建的 Bot 和演示星球照旧。
  void _applyHostOrbitPins(List<PinnedOrbit> pins) {
    final onHost = {for (final a in agents) a.id};
    manualOrbitPins.removeWhere((id, _) => onHost.contains(id));
    for (final p in pins) {
      manualOrbitPins[p.agentId] = OrbitPin(trackId: p.track, pinnedAtMs: p.pinnedAtMs);
    }
  }

  /// 一次拖放落位后，把主机上员工的轨道改动（拖进去的和被挤出去的）一起交给主机，别的设备随后收到 `orbit_pins_changed`。
  /// 本地已经先改好了；主机拒了就重新拉一遍主机的表盖回去。旧主机、没连上时只留在本机。
  Future<void> syncOrbitPins(List<OrbitPinChange> changes) async {
    final c = _client;
    if (c == null || !connected || !orbitPinsOnHost) return;
    final onHost = {for (final a in agents) a.id};
    final real = [
      for (final ch in changes)
        if (onHost.contains(ch.agentId)) (agentId: ch.agentId, track: ch.pin.trackId, pinnedAtMs: ch.pin.pinnedAtMs),
    ];
    if (real.isEmpty) return;
    try {
      final pins = await c.setOrbitPins(real);
      if (_client != c) return;
      _applyHostOrbitPins(pins);
    } on RequestError {
      try {
        final pins = await c.listOrbitPins();
        if (_client != c) return;
        _applyHostOrbitPins(pins);
      } on RequestError {
        // 断线了：重连后会整个重新拉。
        return;
      }
    }
    notifyListeners();
  }

  Timer? _threadsTimer;

  /// 换上主机给的对话列表，顺带按主机记的“最后回复的员工”补上还不知道归属的对话（App 重启后左栏也有历史闲聊）。
  /// 已经知道的不覆盖：刚发给另一位员工、他还没回时，本地记的是新的那位。
  void _setThreads(List<ThreadSummary> list) {
    threads = list;
    for (final t in list) {
      final agent = t.lastAgentId;
      if (agent != null) threadAgent.putIfAbsent(t.threadId, () => agent);
    }
  }

  /// 有新消息时刷新对话列表，合并短时间内的多次。
  void _refreshThreadsSoon() {
    _threadsTimer?.cancel();
    _threadsTimer = Timer(const Duration(milliseconds: 300), () async {
      final c = _client;
      if (c == null || !connected) return;
      try {
        final epoch = _nodeEpoch;
        final result = await c.listThreads();
        if (_client != c || _nodeEpoch != epoch) return;
        _setThreads(result);
        notifyListeners();
      } on RequestError {
        // 断线重连后会整个重新拉。
      }
    });
  }

  /// 是打开着的对话的消息才放进来，同一条只放一次。
  void _addMessage(Message m) {
    if (m.threadId != threadId) return;
    if (m.author case AgentAuthor(:final agentId)) drafts.remove(agentId);
    if (!messages.any((x) => x.id == m.id)) messages = [...messages, m];
  }

  void _onEvent(RuntimeEvent e) {
    switch (e) {
      case Delta(:final agentId, :final threadId, :final text):
        if (threadId != this.threadId) return;
        drafts[agentId] = (drafts[agentId] ?? '') + text;
      case MessageEvent(:final message):
        _beforeThread?.add(message);
        _addMessage(message);
        _refreshThreadsSoon();
        if (message.author is AgentAuthor) _refreshProgressSoon();
      case TurnStarted(:final agentId, :final threadId):
        _refreshProgressSoon();
        agentsWorking.add(agentId);
        turnNote[threadId] = tr('{name} 开始处理…', {'name': agentName(agentId)});
      case TurnFinished():
        if (isHostSubAgent(e.agentId)) unawaited(refreshSubAgentFromHost(e.agentId).catchError((_) {}));
        // 主机会推费用和报告（D-52）时不再重拉；旧主机照旧在一轮结束后拉。
        if (!_hostPushesTurnUpdates) {
          _refreshReportsSoon();
          _refreshSpendSoon();
        }
        _refreshProgressSoon();
        drafts.remove(e.agentId);
        agentsWorking.remove(e.agentId);
        agentFailures.remove(e.agentId);
        final u = e.usage;
        final cached = u.promptTokens > 0 ? (100 * u.cachedTokens / u.promptTokens).round() : 0;
        final cost = e.costUsd > 0 ? tr('，约 \${cost}', {'cost': e.costUsd.toStringAsFixed(4)}) : '';
        turnNote[e.threadId] =
            tr('{name} 完成：{steps} 步，{secs} 秒，{tokens} tokens（缓存命中 {cached}%）', {
              'name': agentName(e.agentId),
              'steps': e.steps,
              'secs': (e.elapsedMs / 1000).toStringAsFixed(1),
              'tokens': u.promptTokens + u.completionTokens,
              'cached': cached,
            }) +
            cost;
      case TurnFailed(:final agentId, :final threadId, :final error):
        if (!_hostPushesTurnUpdates) _refreshSpendSoon();
        _refreshProgressSoon();
        drafts.remove(agentId);
        agentsWorking.remove(agentId);
        agentFailures[agentId] = error.split('\n').first;
        turnNote[threadId] = tr('{name} 这轮失败：{error}', {'name': agentName(agentId), 'error': error});
      case TurnCancelled(:final agentId, :final threadId, :final by, :final paused):
        _refreshProgressSoon();
        drafts.remove(agentId);
        agentsWorking.remove(agentId);
        turnNote[threadId] = paused
            ? tr('{by} 暂停了 {name}，恢复后接着做', {'by': by, 'name': agentName(agentId)})
            : tr('{by} 叫停了 {name} 的这轮工作', {'by': by, 'name': agentName(agentId)});
        if (isHostSubAgent(agentId)) unawaited(refreshSubAgentFromHost(agentId).catchError((_) {}));
      case AgentPauseChanged(:final agentId, :final pausedBy):
        _applyHostPause(agentId, pausedBy);
      case TaskChanged(:final task):
        _refreshProgressSoon();
        tasks = [task, ...tasks.where((t) => t.id != task.id)]..sort((a, b) => b.updatedAtMs.compareTo(a.updatedAtMs));
      case ApprovalChanged(:final approval):
        _refreshProgressSoon();
        _upsertApproval(approval);
      case OrbitPinsChanged(:final pins):
        _applyHostOrbitPins(pins);
      case AgentImportanceChanged(:final importance):
        _applyHostImportance(importance);
      case ContentionChanged(:final contention):
        final snapshot = _contentionSnapshot(contention);
        if (snapshot == null) return;
        contentionFeed.apply(snapshot);
      case OrgChanged(roles: final r, agents: final a):
        _refreshProgressSoon();
        roles = r;
        _setHostAgents(a);
        // 谁在用哪个模型跟着变了。
        final c = _client;
        if (c != null && isAdmin) unawaited(_loadModelSlots(c).then((_) => notifyListeners()));
      case SpendChanged(spend: final s):
        // 推费用的主机在结束事件之前推（D-52），收到一次就知道这台主机会推，之后不再在一轮结束后重拉。
        _hostPushesTurnUpdates = true;
        spend = s;
      case ReportsChanged(:final agentId, reports: final list):
        _hostPushesTurnUpdates = true;
        reports = [...reports.where((r) => r.agentId != agentId), ...list]
          ..sort((a, b) => b.modifiedMs.compareTo(a.modifiedMs));
      case SchedulesChanged():
        _refreshSchedulesSoon();
      case AttachmentDeleted(:final attachmentId):
        _markAttachmentDeleted(attachmentId);
      case UnknownEvent():
        return;
    }
    notifyListeners();
  }

  @override
  void dispose() {
    _disposed = true;
    _threadsTimer?.cancel();
    _reportsTimer?.cancel();
    _spendTimer?.cancel();
    _schedulesTimer?.cancel();
    _progressTimer?.cancel();
    _progressTicker?.cancel();
    _notifications.dispose();
    kernel?.removeListener(_onKernel);
    packImport.dispose();
    localTools?.dispose();
    unawaited(_disconnect());
    unawaited(contentionFeed.close());
    super.dispose();
  }
}

/// 把重要度交给主机的同步端口（m2-spec D-47）。主机上的员工交给主机；只建在本机的 Bot、旧主机、没连上时什么都不做。
class _HostImportanceSync implements ImportanceSyncPort {
  const _HostImportanceSync(this._state);

  final AppState _state;

  @override
  Future<void> syncOverride(PlanetImportanceOverride override) => _state._syncImportance(override.agentId, override);

  @override
  Future<void> clearOverride(String agentId) => _state._syncImportance(agentId, null);
}

/// 把小兵的建、改、删发给主机（m2-spec D-50）：小兵是带 `lead` 的员工，走 `create_agent`、`update_agent`、`delete_agent`。
/// 不能建在主机上（没连着、没有“管理”权限、组长只建在本机）时什么都不做，小兵只在本机。
/// 插话纠偏发到小兵最近的对话（`send`，m2-spec D-54）。主机的员工表里没有 `tools`，改工具开关不同步。
class HostSubAgentSyncPort implements SubAgentSyncPort {
  HostSubAgentSyncPort(this._state);

  final AppState _state;

  @override
  Future<void> syncSpawned(SubAgentRecord sub) async {
    final c = _state._client;
    final lead = _state.hostAgent(sub.parentAgentId);
    if (c == null || !_state.canEditOrg || lead == null) return;
    final saved = await c.createAgent(
      agentId: sub.id,
      role: lead.role,
      name: sub.name,
      tools: sub.tools,
      lead: lead.id,
      ephemeral: sub.lifecycle == SubAgentLifecycle.ephemeral,
      specialty: sub.specialty,
      charmStyle: sub.charm.wireId,
      charmTone: sub.tone.wireId,
      model: sub.model,
    );
    _state._hostSubAgents[saved.id] = saved;
  }

  @override
  Future<void> syncUpdated(SubAgentRecord sub) async {
    final c = _state._client;
    final was = _state._hostSubAgents[sub.id];
    if (c == null || !_state.canEditOrg || was == null) return;
    // 只发主机认的、变了的几项；字符串给空的是清掉。
    String? changed(String? now, String? before) => (now ?? '') == (before ?? '') ? null : (now ?? '');
    final ephemeral = sub.lifecycle == SubAgentLifecycle.ephemeral;
    final name = sub.name == was.name ? null : sub.name;
    final specialty = changed(sub.specialty, was.specialty);
    final charmStyle = changed(sub.charm.wireId, was.charmStyle ?? StoneCharmStyle.fromWire(null).wireId);
    final charmTone = changed(sub.tone.wireId, was.charmTone ?? StoneCharmTone.fromWire(null).wireId);
    final model = changed(sub.model, was.model);
    final lifecycle = ephemeral == was.ephemeral ? null : ephemeral;
    if ([name, specialty, charmStyle, charmTone, model, lifecycle].every((v) => v == null)) return;
    final saved = await c.updateAgent(
      sub.id,
      name: name,
      ephemeral: lifecycle,
      specialty: specialty,
      charmStyle: charmStyle,
      charmTone: charmTone,
      model: model,
    );
    _state._hostSubAgents[saved.id] = saved;
  }

  @override
  Future<void> syncSteered(String subAgentId, String instruction) async {
    // 插话是日常操作（`send`），不要“管理”权限；发到小兵最近的对话，没有就开一个新的（m2-spec D-54）。
    final c = _state._client;
    if (c == null || !_state.isHostSubAgent(subAgentId)) return;
    final threads = await c.listThreads(limit: 1, agentId: subAgentId);
    await c.send(instruction, agentId: subAgentId, threadId: threads.isEmpty ? null : threads.first.threadId);
  }

  @override
  Future<void> syncRemoved(String subAgentId) async {
    final c = _state._client;
    if (c == null || !_state.canEditOrg || !_state.isHostSubAgent(subAgentId)) return;
    await c.deleteAgent(subAgentId);
    _state._hostSubAgents.remove(subAgentId);
  }

  @override
  Future<void> syncPaused(String subAgentId, {required bool paused}) async {
    // 暂停、恢复是日常操作（m2-spec D-57），不要“管理”权限。
    final c = _state._client;
    if (c == null || !_state.isHostSubAgent(subAgentId)) return;
    final states = paused ? await c.pauseAgent(subAgentId) : await c.resumeAgent(subAgentId);
    _state._applyHostPauses([for (final s in states) (s.agentId, s.pausedBy)]);
  }
}
