// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'message_texts.dart';

/// Why something that the user did in a conversation did not work, until they
/// close it.
class ActionProblem extends StatelessWidget {
  const ActionProblem({
    super.key,
    required this.action,
    required this.describe,
  });

  /// What they did.
  final UserAction action;

  /// What to tell them about the error.
  final DescribeError describe;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: action,
    builder: (context, _) => switch (action.error) {
      null => const SizedBox.shrink(),
      final error => ContentWidth(
        child: Padding(
          padding: const EdgeInsets.fromLTRB(Gaps.m, 0, Gaps.m, Gaps.s),
          child: ErrorNotice(
            error: error,
            text: describe(context, error),
            actions: [
              UsirButton(
                key: const Key('conversation.closeError'),
                label: MaterialLocalizations.of(context).okButtonLabel,
                rank: ButtonRank.plain,
                expand: false,
                onPressed: action.clear,
              ),
            ],
          ),
        ),
      ),
    },
  );
}
