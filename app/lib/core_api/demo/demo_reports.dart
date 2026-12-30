// SPDX-License-Identifier: AGPL-3.0-only

import 'package:clock/clock.dart';

import '../generated/api/reports.dart';
import '../mock/mock_reports.dart';
import 'demo_communities.dart';
import 'demo_people.dart';

/// The reports of the account to the operators of servers, the newest first:
/// about communities and private chats that are on the phone and that are
/// not, and with everything that can come of one. More of them go in front.
MockReportsApi demoReportsApi() =>
    MockReportsApi(clock: () => clock.now().millisecondsSinceEpoch)
      ..own.addAll([
        // One of the directory (`demoCards`) that the user never joined.
        _report(
          'Ko4Xw1sQmB7tYpUe9RzHdA',
          const HandedInSubject.community(
            communityId: 'demo-listed-18',
            serverName: _elsewhere,
          ),
          ReportReason.scam,
          ago: const Duration(hours: 3),
          to: const [
            OperatorRecipient(
              kind: OperatorKind.communityServer,
              serverName: _elsewhere,
            ),
            OperatorRecipient(
              kind: OperatorKind.directory,
              serverName: MockReportsApi.directoryServer,
            ),
          ],
        ),
        _report(
          'c2VgTn8LrJ5yWq0ZfMxPiE',
          HandedInSubject.chat(chatId: 'demo-chat-${DemoPerson.yelan.name}'),
          ReportReason.harassment,
          ago: const Duration(days: 19),
          outcome: OperatorOutcome.actionTaken,
        ),
        _report(
          'u7HbSdR3kNvG1oXaCq6YlQ',
          HandedInSubject.community(
            communityId: DemoCommunity.left.id,
            serverName: DemoCommunity.left.server,
          ),
          ReportReason.spam,
          ago: const Duration(days: 33),
          outcome: OperatorOutcome.nothingWrong,
        ),
        // The user has deleted that chat, and a newer server said something
        // that this app does not know.
        _report(
          'F9wZe5IjTg2DhBn8UyKsMw',
          const HandedInSubject.chat(),
          ReportReason.impersonation,
          ago: const Duration(days: 58),
          to: const [
            OperatorRecipient(
              kind: OperatorKind.peerServer,
              serverName: _elsewhere,
            ),
          ],
          outcome: OperatorOutcome.other,
        ),
      ]);

/// The server that somebody else runs, of the demo.
const _elsewhere = 'community.example';

/// A report from [ago], which the operator decided about a day later if
/// there is an [outcome]. It went to the account's server and to [to].
HandedInReport _report(
  String number,
  HandedInSubject subject,
  ReportReason reason, {
  required Duration ago,
  List<OperatorRecipient> to = const [],
  OperatorOutcome? outcome,
}) => HandedInReport(
  reportId: 'r_$number',
  subject: subject,
  reason: reason,
  atMs: demoTime(ago),
  recipients: [
    OperatorRecipient(
      kind: OperatorKind.ownServer,
      serverName: DemoPerson.me.server,
    ),
    ...to,
  ],
  decision: outcome == null
      ? null
      : OperatorDecision(
          outcome: outcome,
          atMs: demoTime(ago - const Duration(hours: 26)),
        ),
);
