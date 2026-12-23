// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/auth.dart';
import '../../design/design.dart';
import 'l10n/communities_localizations.dart';

/// The numbers of days among which the owner of a community chooses how long
/// [server] keeps its chat messages, the shortest first: a few usual ones
/// that the server allows, the most that it allows, its default and the
/// [current] one. Of a server that does not say what it allows there are
/// only the last two.
List<int> retentionChoices(ServerRetention server, {int? current}) {
  const usual = [7, 30, 90, 180, 365];
  final ServerRetention(
    communityDaysMin: min,
    communityDaysMax: max,
    communityDaysDefault: standard,
  ) = server;
  final allowed = min == null || max == null
      ? const <int>[]
      : usual.where((days) => days >= min && days <= max);
  return {
    // The least of what is allowed is of use only where the usual ones do
    // not reach as far down.
    if (allowed.isEmpty) ?min,
    ...allowed,
    if (min != null) ?max,
    ?standard,
    ?current,
  }.toList()..sort();
}

/// Lets the owner of a community choose how long its chat messages are kept.
class RetentionChoice extends StatelessWidget {
  const RetentionChoice({
    super.key,
    required this.choices,
    required this.days,
    required this.onChange,
  });

  /// The days to choose from.
  final List<int> choices;

  /// The chosen ones.
  final int? days;

  /// Takes another choice; without it there is none now.
  final ValueChanged<int>? onChange;

  @override
  Widget build(BuildContext context) => Section(
    children: [
      for (final choice in choices)
        ChoiceRow(
          key: Key('retention.$choice'),
          title: CommunitiesLocalizations.of(context)
              .communitiesRetentionDays(choice),
          selected: choice == days,
          onTap: onChange == null ? null : () => onChange!(choice),
        ),
    ],
  );
}
