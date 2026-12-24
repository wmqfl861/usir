// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../common/common.dart';
import '../me/name_page.dart';
import 'l10n/messages_localizations.dart';

/// Says above [child], with which the user turns to other people, that
/// their account has no name, and lets them choose one first. Every new
/// account has none. Shows only [child] to somebody with a name.
class NamelessNote extends StatelessWidget {
  const NamelessNote({
    super.key,
    required this.text,
    required this.readOnly,
    required this.child,
  });

  /// What the others see instead of the name.
  final String text;

  /// Whether the user cannot change anything.
  final bool readOnly;

  /// What the user is about to do.
  final Widget child;

  @override
  Widget build(BuildContext context) => CoreValue(
    stream: (core) => core.settings().ownProfile(),
    builder: (context, profile) {
      if (profile == null || nameLine(profile.name) != null) return child;
      final texts = MessagesLocalizations.of(context);
      return Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: Gaps.m,
        children: [
          NoticeCard(
            key: const Key('nameless'),
            title: texts.messagesOwnNameless,
            text: text,
            actions: [
              UsirButton(
                key: const Key('nameless.choose'),
                label: texts.messagesOwnNameChoose,
                rank: ButtonRank.plain,
                expand: false,
                onPressed: readOnly
                    ? null
                    : () => openPage<void>(
                        context,
                        const NamePage(current: null),
                      ),
              ),
            ],
          ),
          child,
        ],
      );
    },
  );
}
