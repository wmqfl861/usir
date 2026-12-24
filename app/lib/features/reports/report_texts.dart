// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/error.dart';
import '../../core_api/generated/api/reports.dart';
import '../../generated/usir_error_codes.g.dart';
import '../common/common.dart';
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

/// The error codes of the reports to the operators of servers
/// (`ReportsApi`), besides those of the contracts.
abstract final class OperatorErrorCodes {
  /// The server has something else in the place of one of the messages than
  /// this phone shows, or the phone does not have its key.
  static const messageDiffers = 'USIR_REPORT_MESSAGE_DIFFERS';

  /// The operator of the user's server suspended the account.
  static const suspended = 'M_USER_SUSPENDED';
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

/// How the app shows the operators who get a report.
extension OperatorKindTexts on OperatorKind {
  /// Who it is.
  String label(BuildContext context) {
    final texts = ReportsLocalizations.of(context);
    return switch (this) {
      OperatorKind.ownServer => texts.reportsOwnOperator,
      OperatorKind.communityServer => texts.reportsCommunityOperator,
      OperatorKind.peerServer => texts.reportsPeerOperator,
      OperatorKind.directory => texts.reportsProject,
    };
  }
}

/// Why the app cannot tell who would get a report to the operators.
String operatorErrorText(BuildContext context, UsirError error) {
  final texts = ReportsLocalizations.of(context);
  return switch (error.code) {
    UsirErrorCodes.governanceTargetInvalid => texts.reportsTargetInvalid,
    OperatorErrorCodes.suspended => texts.reportsSuspended,
    _ => errorText(context, error),
  };
}

/// Why a report to the operators did not go through. It was about a request
/// for a private chat, or else took along so many [messages].
String submitErrorText(
  BuildContext context,
  UsirError error, {
  required bool isRequest,
  required int messages,
}) {
  final texts = ReportsLocalizations.of(context);
  return switch (error) {
    UsirError(code: OperatorErrorCodes.messageDiffers) =>
      texts.reportsMessageDiffers,
    UsirError(code: UsirErrorCodes.governanceTargetInvalid) =>
      texts.reportsTargetInvalid,
    // The page makes sure of the rest.
    UsirError(kind: ErrorKind.invalidInput) => texts.reportsTooManyMessages,
    UsirError(kind: ErrorKind.notFound) when isRequest =>
      texts.reportsRequestGone,
    UsirError(kind: ErrorKind.notFound) when messages > 0 =>
      texts.reportsMessageGone,
    UsirError(kind: ErrorKind.notFound) => texts.reportsTargetInvalid,
    UsirError(kind: ErrorKind.rateLimited) => texts.reportsTooManyToday,
    UsirError(kind: ErrorKind.network || ErrorKind.unavailable) =>
      texts.reportsNobodyKnows,
    _ => operatorErrorText(context, error),
  };
}
