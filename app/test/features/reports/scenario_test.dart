// SPDX-License-Identifier: AGPL-3.0-only

// The scenario of the reports to operators on the mock core. The same one runs
// with two people on two real servers (integration_test/two_people_test.dart).

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/core_api/mock/mock_reports.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../../scenarios/communities.dart';
import '../../scenarios/private_chats.dart';
import '../../scenarios/reports.dart';
import '../../support/pictures.dart';
import '../conversation/conversations.dart' as talk;
import 'operators.dart';
import 'reports.dart';

Future<void> _show(WidgetTester tester, UsirApp core) =>
    tester.pumpWidget(UsirShell(core: core, locale: const Locale('zh')));

void main() {
  testWidgets('somebody reports a private chat', (tester) async {
    final operators = MockReportsApi()
      ..checks['again'] = EvidenceResult.unverified;
    await _show(tester, withBen(operators: operators));
    await enterChat(tester);
    await reportMessages(
      tester,
      held: '我知道你住在哪里，你最好回我。',
      unheld: '不回我，我就到你公司门口等你。',
      reason: ReportReason.violence,
      comment: '在活动上见过一次的人',
    );
    final OperatorReport(:target, :reason, :comment, :forward) =
        operators.taken.single;
    final OperatorReportTarget_Chat(:chatId, :messageIds) =
        target as OperatorReportTarget_Chat;
    expect(chatId, 'chat');
    expect(messageIds, unorderedEquals(['threat', 'again']));
    expect(reason, ReportReason.violence);
    expect(comment, '在活动上见过一次的人');
    expect(forward, isTrue);
  });

  // On an iPhone the pages come in from the side.
  testWidgets('somebody reports a picture in an encrypted community', (
    tester,
  ) async {
    final operators = MockReportsApi();
    final now = Reporting(operators: operators);
    now.general
      ..receive(
        talk.incoming(
          'photo',
          '',
          ago: Duration.zero,
          content: imageOf('合影.jpg'),
        ),
      )
      ..thumbnailBytes['photo'] = await plainPicture(
        tester,
        const Color(0xff2f5d8a),
      );
    await _show(tester, now.core);
    await enterCommunity(
      tester,
      name: now.community.current.name,
      mode: JoinMode.approval,
    );
    await reportCommunity(
      tester,
      reason: ReportReason.harassment,
      comment: '没有问过我就发了',
      withPicture: true,
      to: const [OperatorKind.ownServer, OperatorKind.communityServer],
    );
    final OperatorReport(:target, :reason, :comment, :forward) =
        operators.taken.single;
    final OperatorReportTarget_Community(:communityId, :messages) =
        target as OperatorReportTarget_Community;
    expect(communityId, hiking);
    expect(messages, const [
      ChannelMessage(channel: 'general', messageId: 'photo'),
    ]);
    expect(reason, ReportReason.harassment);
    expect(comment, '没有问过我就发了');
    expect(forward, isTrue);
  }, variant: TargetPlatformVariant.mobile());

  testWidgets('somebody reports a community of the directory', (tester) async {
    final operators = MockReportsApi();
    final now = Reporting(directory: listing(), operators: operators);
    await _show(tester, now.core);
    await enterCommunity(
      tester,
      name: now.community.current.name,
      mode: JoinMode.approval,
    );
    await reportCommunity(
      tester,
      reason: ReportReason.scam,
      comment: '要先交钱',
      to: const [
        OperatorKind.ownServer,
        OperatorKind.communityServer,
        OperatorKind.directory,
      ],
    );
    final OperatorReport(:target, :reason, :comment, :forward) =
        operators.taken.single;
    final OperatorReportTarget_Community(:communityId, :messages) =
        target as OperatorReportTarget_Community;
    expect(communityId, hiking);
    expect(messages, isEmpty);
    expect(reason, ReportReason.scam);
    expect(comment, '要先交钱');
    expect(forward, isTrue);

    // What came of it.
    Future<void> read(String status) => readWhatCameOfIt(
      tester,
      name: now.community.current.name,
      reason: ReportReason.scam,
      status: status,
    );
    await read('还没有处理');
    operators.decide(
      operators.own.single.reportId,
      OperatorOutcome.actionTaken,
    );
    await read('采取了措施');
  });
}
