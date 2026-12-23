// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'l10n/account_localizations.dart';

/// Between the login and the first use, when the account is in use on
/// another phone: this phone takes it over once the user goes on, and
/// nothing more can come from the other one afterwards.
class TakeoverPage extends StatefulWidget {
  const TakeoverPage({super.key});

  @override
  State<TakeoverPage> createState() => _TakeoverPageState();
}

class _TakeoverPageState extends State<TakeoverPage> {
  final _complete = UserAction();
  final _stop = UserAction();

  @override
  void dispose() {
    _complete.dispose();
    _stop.dispose();
    super.dispose();
  }

  Future<void> _goWithoutMessages() async {
    final texts = AccountLocalizations.of(context);
    final auth = CoreScope.of(context).auth();
    final sure = await confirm(
      context,
      title: texts.accountTakeoverGoTitle,
      text: texts.accountTakeoverGoText,
      confirmLabel: texts.accountTakeoverGo,
    );
    if (!sure || !mounted) return;
    _stop.clear();
    await _complete.run(auth.completeTakeover);
  }

  Future<void> _giveUp() async {
    _complete.clear();
    final auth = CoreScope.of(context).auth();
    await _stop.run(() => auth.logOut(keepMessages: true));
  }

  @override
  Widget build(BuildContext context) {
    final texts = AccountLocalizations.of(context);
    return ListenableBuilder(
      listenable: Listenable.merge([_complete, _stop]),
      builder: (context, _) {
        final error = _complete.error ?? _stop.error;
        return StepPage(
          heading: texts.accountTakeoverHeading,
          intro: texts.accountTakeoverIntro,
          actions: [
            UsirButton(
              key: const Key('takeover.go'),
              label: texts.accountTakeoverGo,
              busy: _complete.running,
              onPressed: _stop.running ? null : _goWithoutMessages,
            ),
            UsirButton(
              key: const Key('takeover.stop'),
              label: texts.accountTakeoverStop,
              rank: ButtonRank.plain,
              busy: _stop.running,
              onPressed: _complete.running ? null : _giveUp,
            ),
          ],
          children: [if (error != null) ErrorNotice(error: error)],
        );
      },
    );
  }
}
