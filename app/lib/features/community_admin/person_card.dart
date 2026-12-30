// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../common/common.dart';
import '../messages/l10n/messages_localizations.dart';

/// One person who waits for a decision of the user: who they are, by the
/// account as well as by the name they chose, and what there is to know and
/// to do.
class PersonCard extends StatelessWidget {
  const PersonCard({
    super.key,
    required this.userId,
    this.name,
    this.atMs,
    this.rows = const [],
    required this.children,
  });

  /// The account.
  final String userId;

  /// The name they chose.
  final String? name;

  /// Since when they wait, milliseconds since the Unix epoch.
  final int? atMs;

  /// What else there is to know, one row each.
  final List<Widget> rows;

  /// What the user can do, or what came of it.
  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    final styles = Theme.of(context).textTheme;
    // As in a [ListRow]: a large date leaves no room for the name next to it.
    final isLarge = TextSizes.areLarge(context);
    final who = Text(
      nameLine(name) ?? texts.messagesNameless,
      style: styles.titleMedium,
    );
    final when = switch (atMs) {
      null => null,
      final at => Text(
        listTime(context, DateTime.fromMillisecondsSinceEpoch(at)),
        style: styles.bodySmall!.copyWith(color: UsirColors.of(context).muted),
      ),
    };
    return Section(
      children: [
        Padding(
          padding: const EdgeInsets.symmetric(
            horizontal: Gaps.l,
            vertical: Gaps.m,
          ),
          child: MergeSemantics(
            child: Row(
              spacing: Gaps.m,
              children: [
                Avatar(id: userId, name: name, size: ListRow.leadingSize),
                Expanded(
                  child: isLarge
                      ? Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          spacing: Gaps.xs,
                          children: [who, ?when],
                        )
                      : who,
                ),
                if (!isLarge) ?when,
              ],
            ),
          ),
        ),
        CopyRow(title: texts.messagesAccountId, value: userId),
        ...rows,
        Padding(
          padding: const EdgeInsets.all(Gaps.l),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: Gaps.m,
            children: children,
          ),
        ),
      ],
    );
  }
}

/// A row of a [PersonCard] with something to know: a [title] and, below it,
/// the whole of it.
class PersonFact extends StatelessWidget {
  const PersonFact({super.key, required this.title, required this.child});

  /// What it is.
  final String title;

  /// The text, or whatever says it.
  final Widget child;

  @override
  Widget build(BuildContext context) => MergeSemantics(
    child: Padding(
      padding: const EdgeInsets.symmetric(horizontal: Gaps.l, vertical: Gaps.m),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        spacing: Gaps.xs,
        children: [
          Text(
            title,
            style: Theme.of(context).textTheme.bodyMedium!
                .copyWith(color: UsirColors.of(context).muted),
          ),
          child,
        ],
      ),
    ),
  );
}
