// 小兵接上主机（m2-spec D-50）：主机员工表里带 lead 的不画成行星，合进小兵；建、改、删走 create_agent、update_agent、delete_agent。

import 'package:flutter_test/flutter_test.dart';
import 'package:ip_app/src/ui/shell/sub_agent.dart';

import 'fake_host.dart';
import 'harness.dart';

Harness _admin() {
  final h = Harness();
  h.host.handlers['who_am_i'] = (_) => {
    'device': {'id': 'd1', 'name': '张三的电脑', 'scope': 'admin', 'paired_at_ms': 1, 'last_seen_ms': 1, 'online': true},
    'scope': 'admin',
  };
  h.host.handlers['list_roles'] = (_) => [
    {
      'id': 'macro',
      'name': '宏观研究员',
      'description': 'd',
      'model': {'default': 'fake/m'},
    },
  ];
  h.host.handlers['list_agents'] = (_) => [
    {'id': 'lead-1', 'role': 'macro', 'name': '小宏'},
    {
      'id': 's-1',
      'role': 'macro',
      'name': '核对兵',
      'lead': 'lead-1',
      'specialty': '只核对口径',
      'charm_style': 'comet',
      'charm_tone': 'gold',
    },
  ];
  h.host.handlers['create_agent'] = (req) => {
    'id': req['agent_id'],
    'role': req['role'],
    'name': req['name'],
    'lead': ?req['lead'],
    'specialty': ?req['specialty'],
    'charm_style': ?req['charm_style'],
    'charm_tone': ?req['charm_tone'],
    'model': ?req['model'],
  };
  h.host.handlers['update_agent'] = (req) => {
    'id': req['agent_id'],
    'role': 'macro',
    'name': '核对兵',
    'lead': 'lead-1',
    'specialty': '只核对口径',
    'charm_style': 'comet',
    'charm_tone': req['charm_tone'] ?? 'gold',
  };
  h.host.handlers['delete_agent'] = (_) => null;
  return h;
}

void main() {
  testWidgets('主机上的小兵合进组长麾下；建、改、删发给主机，主机拒绝时退回去', (tester) async {
    final h = _admin();
    await h.savePaired();
    await h.start(tester);

    expect(h.state.agents.map((a) => a.id), ['lead-1'], reason: '小兵不画成行星');
    final s1 = h.state.subAgentById('s-1')!;
    expect(s1.parentAgentId, 'lead-1');
    expect(s1.charm, StoneCharmStyle.comet);
    expect(s1.tone, StoneCharmTone.gold);
    expect(s1.specialty, '只核对口径');
    expect(h.state.isHostSubAgent('s-1'), isTrue);

    // 建：带 lead 的 create_agent，岗位跟组长。
    final created = h.state.createSubAgent(
      const CreateSubAgentDraft(
        parentAgentId: 'lead-1',
        name: 'Fetcher',
        charm: StoneCharmStyle.cloud,
        specialty: '抓数据',
      ),
    );
    expect(await h.state.lastSubAgentSync, isNull);
    final create = h.host.requests.lastWhere((r) => r['type'] == 'create_agent');
    expect(create, containsPair('agent_id', created.id));
    expect(create, containsPair('lead', 'lead-1'));
    expect(create, containsPair('role', 'macro'));
    expect(create, containsPair('charm_style', 'cloud'));
    expect(create, containsPair('specialty', '抓数据'));
    expect(create.containsKey('lifecycle'), isFalse, reason: '常驻的不写');

    // 改材质：只发变了的一项。暂停不发 update_agent（走 pause_agent，见下面的测试）。
    h.state.updateSubAgent('s-1', (cur) => cur.copyWith(tone: StoneCharmTone.stone));
    expect(await h.state.lastSubAgentSync, isNull);
    final update = h.host.requests.lastWhere((r) => r['type'] == 'update_agent');
    expect(update, containsPair('charm_tone', 'stone'));
    expect(update.containsKey('specialty'), isFalse);
    final updates = h.host.requests.where((r) => r['type'] == 'update_agent').length;
    h.state.toggleSubAgentPause('s-1');
    await h.state.lastSubAgentSync;
    expect(h.host.requests.where((r) => r['type'] == 'update_agent').length, updates);

    // 删。
    h.state.removeSubAgent('s-1');
    expect(await h.state.lastSubAgentSync, isNull);
    expect(h.host.requests.last, containsPair('type', 'delete_agent'));
    expect(h.host.requests.last, containsPair('agent_id', 's-1'));

    // 主机拒绝：本机的小兵退回去，给出错误。
    h.host.handlers['create_agent'] = (_) => throw '小兵 x：model `nope/m` 应写成 `<端点>/<模型>`';
    final refused = h.state.createSubAgent(
      const CreateSubAgentDraft(parentAgentId: 'lead-1', name: 'Bad', charm: StoneCharmStyle.starlet, model: 'nope/m'),
    );
    expect(await h.state.lastSubAgentSync, contains('nope/m'));
    expect(h.state.subAgentById(refused.id), isNull);

    // 主机推新的员工表：s-1 没了就拿掉。
    h.host.event({
      'type': 'org_changed',
      'roles': [
        {
          'id': 'macro',
          'name': '宏观研究员',
          'description': 'd',
          'model': {'default': 'fake/m'},
        },
      ],
      'agents': [
        {'id': 'lead-1', 'role': 'macro', 'name': '小宏'},
        {'id': created.id, 'role': 'macro', 'name': 'Fetcher', 'lead': 'lead-1', 'charm_style': 'cloud'},
      ],
    });
    await tester.pumpAndSettle();
    expect(h.state.subAgentsForParent('lead-1').map((s) => s.id), [created.id]);
    expect(h.state.agents.map((a) => a.id), ['lead-1']);

    await h.stop(tester);
  });

  test('没连主机时小兵只在本机，不发请求', () async {
    final h = Harness();
    h.state.createSubAgent(
      const CreateSubAgentDraft(parentAgentId: 'alpha', name: '检索兵', charm: StoneCharmStyle.crescent),
    );
    expect(await h.state.lastSubAgentSync, isNull);
    expect(h.host.requests, isEmpty);
  });

  testWidgets('插话发到小兵最近的对话，面板的步骤从主机拉（D-54）', (tester) async {
    final h = _admin();
    h.host.handlers['list_threads'] = (req) => req['agent_id'] == 's-1'
        ? [
            {
              'thread_id': 't-s1',
              'last_at_ms': 3000,
              'message_count': 2,
              'preview': '口径一致',
              'last_agent_id': 's-1',
              'kind': 'sub_agent',
            },
          ]
        : [];
    h.host.handlers['history'] = (req) => [
      message('m1', 't-s1', human: '张三', text: '只看同比', at: 1000),
      message('m2', 't-s1', agent: 's-1', text: '口径一致', at: 2000),
    ];
    h.host.handlers['send'] = (req) => {
      'message': message('m3', 't-s1', human: '张三的电脑', text: req['text'] as String, at: 4000),
      'agent_id': 's-1',
      'decision': null,
      'approval_id': null,
    };
    await h.savePaired();
    await h.start(tester);

    await h.state.refreshSubAgentFromHost('s-1');
    final sub = h.state.subAgentById('s-1')!;
    expect(sub.steps.map((s) => s.detail), ['只看同比', '口径一致']);
    expect(sub.currentAction, '口径一致');
    final pulled = h.host.requests.lastWhere((r) => r['type'] == 'list_threads');
    expect(pulled, containsPair('agent_id', 's-1'));

    h.state.steerSubAgent('s-1', '再核对一下环比');
    expect(await h.state.lastSubAgentSync, isNull);
    final sent = h.host.requests.lastWhere((r) => r['type'] == 'send');
    expect(sent, containsPair('agent_id', 's-1'));
    expect(sent, containsPair('thread_id', 't-s1'));
    expect(sent, containsPair('text', '再核对一下环比'));
    expect(h.state.subAgentById('s-1')!.steps.last.detail, '再核对一下环比');

    await h.stop(tester);
  });

  testWidgets('暂停、恢复、全停发给主机，状态跟着主机的推送走（D-57）', (tester) async {
    final h = _admin();
    // 连上时 s-1 已经被别人暂停了。
    h.host.handlers['list_paused_agents'] = (_) => [
      {'agent_id': 's-1', 'paused_by': '李四'},
    ];
    Object pauseReply(Map<String, Object?> req, String? by) => [
      {'agent_id': req['agent_id'], 'paused_by': ?by},
    ];
    h.host.handlers['pause_agent'] = (req) => pauseReply(req, '张三的电脑');
    h.host.handlers['resume_agent'] = (req) => pauseReply(req, null);
    await h.savePaired();
    await h.start(tester);

    var s1 = h.state.subAgentById('s-1')!;
    expect(s1.status, SubAgentStatus.paused);
    expect(h.state.pausedAgents, {'s-1': '李四'});
    expect(h.state.canPauseSubAgent(s1), isFalse, reason: '按钮是“恢复”');

    // 恢复：发 resume_agent，没在干活时回到待命。
    h.state.toggleSubAgentPause('s-1');
    expect(await h.state.lastSubAgentSync, isNull);
    expect(h.host.requests.last, containsPair('type', 'resume_agent'));
    expect(h.host.requests.last, containsPair('agent_id', 's-1'));
    expect(h.host.requests.last.containsKey('cascade'), isFalse);
    s1 = h.state.subAgentById('s-1')!;
    expect(s1.status, SubAgentStatus.idle);
    expect(h.state.pausedAgents, isEmpty);
    expect(h.state.canPauseSubAgent(s1), isTrue, reason: '待命的主机小兵也能暂停');

    // 全停：每个没暂停的主机小兵各发一个 pause_agent，组长自己不停。
    h.state.stopSubAgentsForLead('lead-1');
    expect(h.state.subAgentById('s-1')!.status, SubAgentStatus.paused);
    expect(await h.state.lastSubAgentSync, isNull);
    final paused = h.host.requests.where((r) => r['type'] == 'pause_agent').toList();
    expect(paused.map((r) => r['agent_id']), ['s-1']);
    expect(h.state.pausedAgents, {'s-1': '张三的电脑'});

    // 别处恢复了：主机推 agent_pause_changed。
    h.host.event({'type': 'agent_pause_changed', 'agent_id': 's-1'});
    await tester.pump(const Duration(milliseconds: 50));
    expect(h.state.subAgentById('s-1')!.status, SubAgentStatus.idle);
    h.host.event({'type': 'agent_pause_changed', 'agent_id': 's-1', 'paused_by': '王五'});
    await tester.pump(const Duration(milliseconds: 50));
    expect(h.state.subAgentById('s-1')!.status, SubAgentStatus.paused);
    expect(h.state.subAgentById('s-1')!.currentAction, '王五 暂停了');

    // 暂停停下的一轮：对话底部说恢复后接着做。
    h.host.event({
      'type': 'turn_cancelled',
      'agent_id': 'lead-1',
      'thread_id': 't-9',
      'by': '王五',
      'dropped': <Object>[],
      'paused': true,
    });
    await tester.pump(const Duration(milliseconds: 50));
    expect(h.state.turnNote['t-9'], '王五 暂停了 小宏，恢复后接着做');

    // 主机拒绝：退回暂停着。
    h.host.handlers['resume_agent'] = (_) => throw '没有员工 s-1';
    h.state.toggleSubAgentPause('s-1');
    expect(h.state.subAgentById('s-1')!.status, SubAgentStatus.idle);
    expect(await h.state.lastSubAgentSync, contains('没有员工 s-1'));
    expect(h.state.subAgentById('s-1')!.status, SubAgentStatus.paused);

    await h.stop(tester);
  });
}
