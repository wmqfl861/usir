// SPDX-License-Identifier: AGPL-3.0-only

import 'package:intl/intl.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/diagnostics.dart';
import '../../design/design.dart';
import '../common/common.dart';
import 'l10n/measure_localizations.dart';
import 'measurement_log.dart';

/// How fast some steps have to be (R15-25).
const _limits = {
  'archive_list': Duration(seconds: 2),
  'archive_first_chat': Duration(milliseconds: 300),
  'archive_chat': Duration(milliseconds: 300),
  'archive_first_page': Duration(milliseconds: 100),
  'archive_page': Duration(milliseconds: 100),
};

/// What [results] say, one row for each step; for direct connections how many
/// there were comes first.
class StepRows extends StatelessWidget {
  const StepRows({super.key, required this.results});

  /// The results.
  final List<Measurement> results;

  @override
  Widget build(BuildContext context) => Section(
    title: MeasureLocalizations.of(context).measureResults,
    children: [
      if (DirectSummary.of(results) case final summary?)
        ..._directRows(context, summary),
      for (final step in StepSummary.of(results))
        // The connections that failed are in the rows above.
        if (step.step != 'p2p') _StepRow(step: step),
    ],
  );

  static List<Widget> _directRows(BuildContext context, DirectSummary summary) {
    final texts = MeasureLocalizations.of(context);
    final limit = _limitText(context, DirectSummary.limit);
    return [
      for (final (title, count) in [
        (texts.measureSumDirect, summary.direct),
        (texts.measureSumRelayed, summary.relayed),
        (texts.measureSumInTime(limit), summary.inTime),
      ])
        SectionRow(
          title: title,
          value: texts.measureSumOf(count, summary.attempts),
        ),
      if (summary.failed > 0)
        SectionRow(
          title: texts.measureSumFailed,
          value: texts.measureSumOf(summary.failed, summary.attempts),
          subtitle: _reasons(texts, summary.errors),
          trailing: Icon(
            Icons.error_outline,
            color: UsirColors.of(context).warning,
          ),
        ),
    ];
  }
}

class _StepRow extends StatelessWidget {
  const _StepRow({required this.step});

  final StepSummary step;

  @override
  Widget build(BuildContext context) {
    final texts = MeasureLocalizations.of(context);
    final colors = UsirColors.of(context);
    final slow = step.ninetieth;
    final limit = _limits[step.step];
    final met = slow == null || limit == null
        ? null
        : slow <= limit.inMilliseconds;
    return SectionRow(
      title: switch (step.family) {
        final family? => texts.measureFamilyStep(
          stepName(texts, step.step),
          _families[family] ?? family,
        ),
        null => stepName(texts, step.step),
      },
      value: switch (step.median) {
        final median? => durationText(context, median),
        null => texts.measureNever,
      },
      subtitle: [
        if (step.times.length > 1)
          texts.measureSpread(step.times.length, durationText(context, slow!)),
        if (limit != null && met != null)
          met
              ? texts.measureLimitMet(_limitText(context, limit))
              : texts.measureLimitMissed(_limitText(context, limit)),
        if (step.errors.isNotEmpty) _failures(texts),
      ].join('\n').nullIfEmpty,
      trailing: switch ((met, step.errors.isEmpty)) {
        (true, true) => Icon(Icons.check, color: colors.success),
        (false, _) ||
        (_, false) => Icon(Icons.error_outline, color: colors.warning),
        _ => null,
      },
    );
  }

  String _failures(MeasureLocalizations texts) => texts.measureFailed(
    step.attempts - step.times.length,
    _reasons(texts, step.errors),
  );

  static const _families = {'ipv4': 'IPv4', 'ipv6': 'IPv6'};
}

/// What went wrong; how often, too, when it was more than one thing.
String _reasons(MeasureLocalizations texts, Map<String, int> errors) =>
    errors.length == 1
    ? errorName(texts, errors.keys.single)
    : [
        for (final MapEntry(key: error, value: count) in errors.entries)
          texts.measureReasonTimes(errorName(texts, error), count),
      ].join(texts.measureReasonComma);

extension on String {
  String? get nullIfEmpty => isEmpty ? null : this;
}

/// [ms] milliseconds in words, with three digits that count.
String durationText(BuildContext context, double ms) {
  final texts = MeasureLocalizations.of(context);
  final language = Localizations.localeOf(context).languageCode;
  String number(double value, int digits) => NumberFormat.decimalPatternDigits(
    locale: language,
    decimalDigits: digits,
  ).format(value);
  if (ms >= 120000) {
    final min = ms / 60000;
    return texts.measureMinutes(number(min, min < 10 ? 1 : 0));
  }
  if (ms >= 1000) {
    final s = ms / 1000;
    return texts.measureSeconds(number(s, s < 10 ? 2 : 0));
  }
  return texts.measureMilliseconds(number(ms, ms < 10 ? 1 : 0));
}

/// A limit in words, without digits after the point: "2 s".
String _limitText(BuildContext context, Duration limit) {
  final texts = MeasureLocalizations.of(context);
  return limit.inMilliseconds % 1000 == 0
      ? texts.measureSeconds('${limit.inSeconds}')
      : texts.measureMilliseconds('${limit.inMilliseconds}');
}

/// The name of [way], also of its results.
String wayName(MeasureLocalizations texts, NoticeTestWay way) => switch (way) {
  NoticeTestWay.apple => texts.measureWayApple,
  NoticeTestWay.google => texts.measureWayGoogle,
  NoticeTestWay.unifiedPush => texts.measureWayUnifiedPush,
  NoticeTestWay.ownConnection => texts.measureWayOwnConnection,
};

/// The name of [step], one of the steps of `core/usir-measure`.
String stepName(MeasureLocalizations texts, String step) => switch (step) {
  'dns' => texts.measureStepDns,
  'tcp' => texts.measureStepTcp,
  'tls' => texts.measureStepTls,
  'versions' => texts.measureStepVersions,
  'server_info' => texts.measureStepServerInfo,
  'stun_udp' => texts.measureStepStunUdp,
  'stun_tcp' => texts.measureStepStunTcp,
  'stun_tcp_443' => texts.measureStepStunTcp443,
  'app_start' => texts.measureStepAppStart,
  'archive_fill' => texts.measureStepArchiveFill,
  'archive_fill_slowest' => texts.measureStepArchiveFillSlowest,
  'archive_receive' => texts.measureStepArchiveReceive,
  'archive_open' => texts.measureStepArchiveOpen,
  'archive_list' => texts.measureStepArchiveList,
  'archive_other_previews' => texts.measureStepArchiveOtherPreviews,
  'archive_first_chat' => texts.measureStepArchiveFirstChat,
  'archive_first_page' => texts.measureStepArchiveFirstPage,
  'archive_chat' => texts.measureStepArchiveChat,
  'archive_page' => texts.measureStepArchivePage,
  'archive_jump' => texts.measureStepArchiveJump,
  'archive_export' => texts.measureStepArchiveExport,
  'archive_delete_chat' => texts.measureStepArchiveDeleteChat,
  'notice_apple' => wayName(texts, NoticeTestWay.apple),
  'notice_google' => wayName(texts, NoticeTestWay.google),
  'notice_unified_push' => wayName(texts, NoticeTestWay.unifiedPush),
  'notice_own_connection' => wayName(texts, NoticeTestWay.ownConnection),
  'p2p_answer' => texts.measureStepP2pAnswer,
  'p2p_candidates' => texts.measureStepP2pCandidates,
  'p2p_handshake' => texts.measureStepP2pHandshake,
  'p2p_direct' => texts.measureStepP2pDirect,
  'p2p_relayed' => texts.measureStepP2pRelayed,
  'p2p_direct_rtt' => texts.measureStepP2pDirectRtt,
  'p2p_relayed_rtt' => texts.measureStepP2pRelayedRtt,
  // A step that is newer than this page.
  _ => step,
};

/// Why a step failed, from the word in `Measurement.error`. The codes are
/// those of `usir_types::transport`.
String errorName(MeasureLocalizations texts, String error) => switch (error) {
  'dns' => texts.measureErrorDns,
  'timeout' || CoreErrorCodes.timeout => texts.measureErrorTimeout,
  'refused' => texts.measureErrorRefused,
  'reset' => texts.measureErrorReset,
  'closed' => texts.measureErrorClosed,
  'tls' => texts.measureErrorTls,
  'certificate' => texts.measureErrorCertificate,
  'unreachable' => texts.measureErrorUnreachable,
  'answer' => texts.measureErrorAnswer,
  'missing' => texts.measureErrorMissing,
  'USIR_P2P_CONNECT_FAILED' => texts.measureErrorNoPath,
  'USIR_P2P_PEER_LEFT' => texts.measureErrorPeerLeft,
  'USIR_P2P_UNREACHABLE' => texts.measureErrorPeerUnreachable,
  _ when error.startsWith('http_') => texts.measureErrorHttp(
    error.substring('http_'.length),
  ),
  _ => texts.measureErrorOther(error),
};
