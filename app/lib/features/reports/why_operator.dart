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
  });

  /// Asks the server; it gives `null` when the server has nothing to say, like
  /// one that is too old for that.
  final Future<ToldByOperator?> Function(UsirApp core) ask;

  /// The title of when the operator did it.
  final String at;

  /// What stands for the reason while the server has nothing to say; `null`
  /// for the same as when the operator gave none.
  final String? unknown;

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
      builder: (context, _) => switch (_ask.error) {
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
        null when _isAnswered => _why(context),
        null => ProgressLine(
          label: ReportsLocalizations.of(context).reportsWhyAsking,
        ),
      },
    );
  }

  Widget _why(BuildContext context) {
    final texts = ReportsLocalizations.of(context);
    final told = _told;
    final message = told?.message;
    final reason =
        told?.reason?.label(context) ??
        switch (told) {
          null => widget.unknown ?? texts.reportsWhyNone,
          _ when message == null => texts.reportsWhyNone,
          _ => null,
        };
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: Gaps.xl,
      children: [
        Section(
          children: [
            if (told != null)
              SectionRow(
                title: widget.at,
                subtitle: fullTime(
                  context,
                  DateTime.fromMillisecondsSinceEpoch(told.atMs),
                ),
              ),
            if (reason != null)
              SectionRow(title: texts.reportsWhyReason, subtitle: reason),
          ],
        ),
        if (message != null)
          OperatorWords(key: const Key('why.words'), text: message),
      ],
    );
  }
}
