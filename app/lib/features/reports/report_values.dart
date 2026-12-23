// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/reports.dart';
import '../../core_api/list_changes.dart';
import '../../shell/core_values.dart';
import '../common/common.dart';
import '../communities/community_value.dart';

/// Builds on the reports that the user sent to the owner and admins of a
/// community, the latest first, and again whenever one changes. The
/// community is open for as long as this is there.
class SentReportsValue extends StatelessWidget {
  const SentReportsValue({
    super.key,
    required this.communityId,
    this.frame,
    required this.builder,
  });

  /// The community.
  final String communityId;

  /// Puts a page around what shows until the reports are there, where
  /// [builder] builds a whole page.
  final Widget Function(Widget body)? frame;

  /// Builds on the reports.
  final Widget Function(BuildContext context, List<SentReport> reports) builder;

  @override
  Widget build(BuildContext context) => OpenedCommunity(
    communityId: communityId,
    frame: frame,
    builder: (context, community) => CoreValue(
      stream: (_) => community.sentReports(),
      arguments: [community],
      builder: (context, reports) => reports == null
          ? frame?.call(const PageLoading()) ?? const PageLoading()
          : builder(context, reports),
    ),
  );
}

/// Builds on the reports that the user got as the owner or an admin of a
/// community, the latest first, and again whenever one changes. The
/// community is open for as long as this is there.
class ReceivedReportsValue extends StatelessWidget {
  const ReceivedReportsValue({
    super.key,
    required this.communityId,
    this.frame,
    required this.builder,
  });

  /// The community.
  final String communityId;

  /// Puts a page around what shows until the reports are there, where
  /// [builder] builds a whole page.
  final Widget Function(Widget body)? frame;

  /// Builds on the reports.
  final Widget Function(BuildContext context, List<ReceivedReport> reports)
  builder;

  @override
  Widget build(BuildContext context) => OpenedCommunity(
    communityId: communityId,
    frame: frame,
    builder: (context, community) =>
        CoreList<ReceivedReport, ReceivedReportListDiff>(
          stream: (_) => community.receivedReports(),
          arguments: [community],
          apply: applyReceivedReportChange,
          builder: (context, reports) => reports == null
              ? frame?.call(const PageLoading()) ?? const PageLoading()
              : builder(context, reports),
        ),
  );
}

/// Builds on how many reports in a community wait for the user, its owner or
/// an admin; on 0 until that is known.
class OpenReportsCount extends StatelessWidget {
  const OpenReportsCount({
    super.key,
    required this.communityId,
    required this.builder,
  });

  /// The community.
  final String communityId;

  /// Builds on the number.
  final Widget Function(BuildContext context, int count) builder;

  @override
  Widget build(BuildContext context) => ReceivedReportsValue(
    communityId: communityId,
    frame: (_) => builder(context, 0),
    builder: (context, reports) =>
        builder(context, reports.where((report) => !report.done).length),
  );
}
