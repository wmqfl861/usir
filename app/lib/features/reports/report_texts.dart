// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/reports.dart';
import '../communities/community_texts.dart';
import 'l10n/reports_localizations.dart';

/// The longest comment in a report, in characters without the white space
/// around it.
const maxReportComment = 1000;

/// The core library's error codes of the reports to the owner and admins of
/// a community (`Community::report`).
abstract final class ReportErrorCodes {
  /// Neither the owner nor an admin is left who could get the report.
  static const noRecipient = 'USIR_COMMUNITY_REPORT_NO_RECIPIENT';

  /// The user sent as many reports in this community within a day as there
  /// can be.
  static const tooMany = 'USIR_COMMUNITY_TOO_MANY_REPORTS';

  /// The member, the message or the report is not there.
  static const notFound = 'USIR_CLIENT_NOT_FOUND';
}

/// How the app shows why somebody or something is reported.
extension ReportReasonTexts on ReportReason {
  /// In a word or two.
  String label(BuildContext context) {
    final texts = ReportsLocalizations.of(context);
    return switch (this) {
      ReportReason.spam => texts.reportsSpam,
      ReportReason.scam => texts.reportsScam,
      ReportReason.harassment => texts.reportsHarassment,
      ReportReason.hate => texts.reportsHate,
      ReportReason.violence => texts.reportsViolence,
      ReportReason.sexual => texts.reportsSexual,
      ReportReason.minors => texts.reportsMinors,
      ReportReason.illegal => texts.reportsIllegal,
      ReportReason.impersonation => texts.reportsImpersonation,
      ReportReason.other => texts.reportsOther,
    };
  }
}

/// What a report is about, for a list of them: a member, or a message of
/// theirs. [reported] is `null` when nobody vouches for who sent the
/// message.
String reportedText(
  BuildContext context,
  ReportPerson? reported, {
  required bool message,
}) {
  final texts = ReportsLocalizations.of(context);
  if (reported == null) return texts.reportsMessageUnknown;
  final name = memberName(context, reported.displayName);
  return message ? texts.reportsMessageOf(name) : name;
}

/// Why something with a report to the owner and admins did not work.
String reportErrorText(BuildContext context, UsirError error) {
  final texts = ReportsLocalizations.of(context);
  return switch (error.code) {
    ReportErrorCodes.noRecipient => texts.reportsNobody,
    ReportErrorCodes.tooMany => texts.reportsTooMany,
    ReportErrorCodes.notFound => texts.reportsNotFound,
    _ => memberErrorText(context, error),
  };
}
