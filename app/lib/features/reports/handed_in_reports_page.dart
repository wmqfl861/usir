// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/reports.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../common/common.dart';
import 'handed_in_report_page.dart';
import 'handed_in_reports.dart';
import 'handed_in_subject.dart';
import 'l10n/reports_localizations.dart';
import 'report_texts.dart';

/// The reports that the user handed in to the operators of servers, the
/// newest first, and what came of each. Only the account's server has them:
/// the page asks it when it opens.
class HandedInReportsPage extends StatefulWidget {
  const HandedInReportsPage({super.key});

  @override
  State<HandedInReportsPage> createState() => _HandedInReportsPageState();
}

class _HandedInReportsPageState extends State<HandedInReportsPage> {
  late final _reports = HandedInReports(
    (cursor) => CoreScope.of(context).reports().handedIn(cursor: cursor),
  );
  bool _started = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_started) return;
    _started = true;
    unawaited(_reports.more());
  }

  @override
  void dispose() {
    _reports.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => UsirPage.custom(
    title: ReportsLocalizations.of(context).reportsOperators,
    body: KnownSubjectsValue(
      builder: (context, known) => ListenableBuilder(
        listenable: _reports,
        builder: (context, _) => known == null || _reports.items.isEmpty
            ? _nothing(context)
            : _list(context, known),
      ),
    ),
  );

  Widget _list(BuildContext context, KnownSubjects known) {
    final reports = _reports.items;
    return ContentWidth(
      child: ListView.separated(
        // The end is one of the rows, so that it is there only once the user
        // comes near it.
        itemCount: reports.length + 1,
        itemBuilder: (context, index) => index == reports.length
            ? _End(reports: _reports)
            : _row(context, known, reports[index]),
        separatorBuilder: (context, index) => index == reports.length - 1
            ? const SizedBox.shrink()
            : const ListRowDivider(),
      ),
    );
  }

  Widget _row(
    BuildContext context,
    KnownSubjects known,
    HandedInReport report,
  ) {
    final (:tone, :title) = report.status(context);
    return ListRow(
      key: Key('handedIn.${report.reportId}'),
      leading: known.picture(report.subject),
      title: known.title(context, report.subject),
      wholeTitle: true,
      time: listTime(context, DateTime.fromMillisecondsSinceEpoch(report.atMs)),
      line: TextSpan(text: report.reason.label(context)),
      wholeLine: true,
      below: [
        Text(
          title,
          style: Theme.of(context).textTheme.bodyMedium!.copyWith(
            color: tone == Tone.success
                ? tone.ink(UsirColors.of(context))
                : UsirColors.of(context).muted,
          ),
        ),
      ],
      onTap: () => openPage<void>(context, HandedInReportPage(report: report)),
    );
  }

  /// The page while there is no report on it.
  Widget _nothing(BuildContext context) {
    final texts = ReportsLocalizations.of(context);
    if (_reports.error case final error?) {
      return PageError(error: error, onRetry: _reports.more);
    }
    if (!_reports.finished || _reports.items.isNotEmpty) {
      return const PageLoading();
    }
    return _reports.tooOld
        ? PagePlaceholder(
            icon: Icons.update_disabled,
            title: texts.reportsOperatorsTooOld,
            text: texts.reportsOperatorsTooOldText,
          )
        : PagePlaceholder(
            icon: Icons.flag_outlined,
            title: texts.reportsMineNone,
            text:
                '${texts.reportsOperatorsNoneText}\n'
                '${texts.reportsOperatorsForgets}',
          );
  }
}

/// The end of the reports that are here so far. It gets the next ones as soon
/// as the user comes near it, and after the last one says where the rest is.
class _End extends StatelessWidget {
  const _End({required this.reports});

  final HandedInReports reports;

  @override
  Widget build(BuildContext context) {
    final error = reports.error;
    if (!reports.finished && !reports.loading && error == null) {
      // Not while the page is being built.
      WidgetsBinding.instance.addPostFrameCallback((_) => reports.more());
    }
    return SafeArea(
      top: false,
      child: Padding(
        padding: const EdgeInsets.all(Gaps.l),
        child: error != null
            ? ErrorNotice(
                error: error,
                actions: [
                  UsirButton(
                    key: const Key('handedIn.retry'),
                    label: CommonLocalizations.of(context).commonRetry,
                    rank: ButtonRank.plain,
                    expand: false,
                    onPressed: reports.more,
                  ),
                ],
              )
            : reports.finished
            ? Text(
                ReportsLocalizations.of(context).reportsOperatorsForgets,
                key: const Key('handedIn.end'),
                style: Theme.of(context).textTheme.bodySmall!
                    .copyWith(color: UsirColors.of(context).muted),
              )
            : const SizedBox(height: 64, child: PageLoading()),
      ),
    );
  }
}
