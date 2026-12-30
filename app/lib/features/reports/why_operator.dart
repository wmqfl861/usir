// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/reports.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'l10n/reports_localizations.dart';
import 'report_texts.dart';

/// What the operator of a server tells somebody about what they did to
/// something of theirs: when that was, which rule it broke, and a few words.
typedef ToldByOperator = ({int atMs, ReportReason? reason, String? message});

/// Why the operator of a server did something to what belongs to the user.
/// Nobody pushes that: this asks the server when it appears.
class WhyOperator extends StatefulWidget {
  const WhyOperator({
    super.key,
    required this.ask,
    required this.at,
    this.unknown,
    required this.below,
  });

  /// Asks the server; it gives `null` when the server has nothing to say, like
  /// one that is too old for that.
  final Future<ToldByOperator?> Function(UsirApp core) ask;

  /// The title of when the operator did it.
  final String at;

  /// What stands for the reason while the server has nothing to say; `null`
  /// for the same as when the operator gave none.
  final String? unknown;

  /// What stands below: what the user can do about it. It is there from the
  /// beginning, with `null` until the server has said something.
  final List<Widget> Function(ToldByOperator? told) below;

  @override
  State<WhyOperator> createState() => _WhyOperatorState();
}

class _WhyOperatorState extends State<WhyOperator>
    with AutomaticKeepAliveClientMixin {
  final _ask = UserAction();
  bool _hasAsked = false;
  bool _isAnswered = false;
  ToldByOperator? _told;

  /// It does not ask again when the user has been at the end of the page.
  @override
  bool get wantKeepAlive => true;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_hasAsked) return;
    _hasAsked = true;
    unawaited(_load());
  }

  @override
  void dispose() {
    _ask.dispose();
    super.dispose();
  }

  Future<void> _load() => _ask.run(() async {
    final told = await widget.ask(CoreScope.of(context));
    if (!mounted) return;
    setState(() {
      _isAnswered = true;
      _told = told;
    });
  });

  @override
  Widget build(BuildContext context) {
    super.build(context);
    return ListenableBuilder(
      listenable: _ask,
      builder: (context, _) => Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        // As between the parts of the page.
        spacing: Gaps.xl,
        children: [
          switch (_ask.error) {
            final error? => ErrorNotice(
              error: error,
              actions: [
                UsirButton(
                  key: const Key('why.retry'),
                  label: CommonLocalizations.of(context).commonRetry,
                  rank: ButtonRank.plain,
                  expand: false,
                  onPressed: _load,
                ),
              ],
            ),
            null when _isAnswered => OperatorTold(
              _told,
              at: widget.at,
              unknown: widget.unknown,
            ),
            null => ProgressLine(
              label: ReportsLocalizations.of(context).reportsWhyAsking,
            ),
          },
          ...widget.below(_told),
        ],
      ),
    );
  }
}

/// What an operator [told] the user: when they did it, which rule that
/// broke, and their words.
class OperatorTold extends StatelessWidget {
  const OperatorTold(this.told, {super.key, this.at, this.unknown});

  /// What the server says; `null` when it has nothing to say.
  final ToldByOperator? told;

  /// The title of when the operator did it; `null` where the page says that
  /// itself.
  final String? at;

  /// What stands for the reason while [told] is `null`; `null` for the same
  /// as when the operator gave none.
  final String? unknown;

  @override
  Widget build(BuildContext context) {
    final texts = ReportsLocalizations.of(context);
    final told = this.told;
    final message = told?.message;
    final reason =
        told?.reason?.label(context) ??
        switch (told) {
          null => unknown ?? texts.reportsWhyNone,
          _ when message == null => texts.reportsWhyNone,
          _ => null,
        };
    final rows = [
      if (at case final at? when told != null)
        SectionRow(
          title: at,
          subtitle: fullTime(
            context,
            DateTime.fromMillisecondsSinceEpoch(told.atMs),
          ),
        ),
      if (reason != null)
        SectionRow(title: texts.reportsWhyReason, subtitle: reason),
    ];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: Gaps.xl,
      children: [
        if (rows.isNotEmpty) Section(children: rows),
        if (message != null)
          OperatorWords(key: const Key('why.words'), text: message),
      ],
    );
  }
}
