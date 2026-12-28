// 第一次在这台电脑上用时的引导页（docs/ip/desktop.md 第 7 节）：选模型填 key → 导入 I.P. 包 → 进对话页。

import 'package:flutter/material.dart';

import '../app_state.dart';
import '../l10n/l10n.dart';
import '../pack_import.dart';
import 'common.dart';
import 'import_pack.dart';
import 'model_form.dart';

class OnboardingPage extends StatelessWidget {
  const OnboardingPage({super.key});

  @override
  Widget build(BuildContext context) {
    final state = AppScope.of(context);
    final theme = Theme.of(context);
    final muted = TextStyle(color: theme.hintColor, height: 1.5);
    final step = state.onboarding ?? OnboardingStep.importPack;
    final sandbox = _sandboxNote(theme.platform);
    return Scaffold(
      body: SafeArea(
        child: Center(
          child: SingleChildScrollView(
            padding: const EdgeInsets.all(24),
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 560),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  Text(tr('第 {n} 步，共 3 步', {'n': step.index + 1}), style: TextStyle(color: theme.hintColor)),
                  const SizedBox(height: 4),
                  ...switch (step) {
                    OnboardingStep.model => [
                      Text(tr('选模型，填 key'), style: theme.textTheme.headlineSmall),
                      const SizedBox(height: 8),
                      Text(tr('数字员工用你自己的模型账号干活，费用由服务商直接向你收。'), style: muted),
                      if (state.modelNote case final note?) ...[
                        const SizedBox(height: 8),
                        Text(note, style: TextStyle(color: theme.colorScheme.error)),
                      ],
                      const SizedBox(height: 20),
                      ModelForm(submitLabel: tr('下一步')),
                      if (sandbox != null) ...[const SizedBox(height: 16), Text(sandbox, style: muted)],
                      const SizedBox(height: 16),
                      Align(
                        alignment: Alignment.centerLeft,
                        child: TextButton(onPressed: state.cancelOnboarding, child: Text(tr('改为连接已有主机'))),
                      ),
                    ],
                    OnboardingStep.importPack => [
                      Text(tr('导入 I.P. 包'), style: theme.textTheme.headlineSmall),
                      const SizedBox(height: 8),
                      Text(tr('I.P. 包里是现成的岗位、数字员工和团队上下文。App 自己不带任何岗位，包要另外下载。'), style: muted),
                      const SizedBox(height: 20),
                      const ImportPanel(),
                      const SizedBox(height: 20),
                      // 只有导入好了才是主按钮：预览时主按钮是“导入并重启内核”，跳过不能比它显眼。
                      if (state.packImport.stage == ImportStage.done)
                        FilledButton(
                          key: const ValueKey('onboarding-start'),
                          onPressed: state.finishOnboarding,
                          child: Text(tr('开始用')),
                        )
                      else
                        TextButton(
                          key: const ValueKey('onboarding-skip-import'),
                          onPressed: state.packImport.busy ? null : state.finishOnboarding,
                          child: Text(tr('先跳过，以后再导入')),
                        ),
                    ],
                  },
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }

  /// 员工的命令没有隔离时要先说清楚（desktop.md 6.2）。Linux 上有没有 bubblewrap 由内核判断，这里两种都写。
  static String? _sandboxNote(TargetPlatform platform) => switch (platform) {
    TargetPlatform.windows => tr('在 Windows 上，员工要运行的每条命令都会先问你。你批准的命令以你自己的身份运行，能读写你的全部文件，也能联网。'),
    TargetPlatform.linux => tr(
      '员工的命令靠 bubblewrap 隔离。这台电脑上没有可用的 bubblewrap 时，每条命令都会先问你；你批准的命令以你自己的身份运行，能读写你的全部文件，也能联网。',
    ),
    _ => null,
  };
}
