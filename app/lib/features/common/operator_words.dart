// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import 'l10n/common_localizations.dart';

/// What the operator of a server or of the directory wrote to the user, by
/// itself below a title that says whose words these are: the app vouches for
/// none of them.
class OperatorWords extends StatelessWidget {
  const OperatorWords({super.key, required this.text});

  /// The words.
  final String text;

  @override
  Widget build(BuildContext context) => Column(
    crossAxisAlignment: CrossAxisAlignment.stretch,
    spacing: Gaps.s,
    children: [
      const OperatorNeeds(),
      NoticeCard(
        title: CommonLocalizations.of(context).commonOperatorWords,
        text: text,
      ),
    ],
  );
}

/// What no operator needs, in the app's own words. It goes above what an
/// operator wrote, which may be from somebody who got into their account:
/// however long that is, the user has read this first.
class OperatorNeeds extends StatelessWidget {
  const OperatorNeeds({super.key});

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(horizontal: Gaps.l),
    child: Text(
      CommonLocalizations.of(context).commonOperatorNeeds,
      style: Theme.of(context).textTheme.bodyMedium!
          .copyWith(color: UsirColors.of(context).muted),
    ),
  );
}
