// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/communities/channels_page.dart';
import 'package:usir_app/features/communities/file_row.dart';
import 'package:usir_app/features/communities/member_page.dart';
import 'package:usir_app/features/community_admin/admin_page.dart';
import 'package:usir_app/features/reports/received_report_page.dart';
import 'package:usir_app/features/reports/received_reports_page.dart';
import 'package:usir_app/features/reports/report_parts.dart';
import 'package:usir_app/shell/user_action.dart';

import '../../support/read_aloud.dart';
import '../conversation/conversations.dart' show bubble;
import 'reports.dart';

const _list = ReceivedReportsPage(communityId: hiking);

ReceivedReportPage _page(String report) =>
    ReceivedReportPage(communityId: hiking, reportId: report);

/// [hiking] with the user as an admin.
Reporting _admin({List<MemberEntry>? members}) =>
    Reporting(role: CommunityRole.admin, members: members);

extension on Reporting {
  /// Ada has reported [target], 小本 unless it says something else. Gives the
  /// ID of the report.
  String received({
    ReportTarget target = const ReportTarget.member(handle: 'ben'),
    ReportReason reason = ReportReason.harassment,
    String? comment,
    int? sentAtMs,
    String? claimedSender,
  }) => reports.receive(
    reporter: 'ada',
    target: target,
    reason: reason,
    comment: comment,
    sentAtMs: sentAtMs,
    claimedSender: claimedSender,
  );

  /// Whether the user has dealt with the report [id].
  bool done(String id) =>
      reports.received.singleWhere((report) => report.reportId == id).done;
}

/// A report about [message].
ReportTarget _about(ChannelMessage message) =>
    ReportTarget.message(message: message);

final _mark = key('report.mark');

void main() {
  setUpGoldens();

  ReceivedReportsPage list(DemoCommunity community) =>
      ReceivedReportsPage(communityId: community.id);

  /// The report number [number] in one of the demo communities.
  ReceivedReportPage report(DemoCommunity community, int number) =>
      ReceivedReportPage(
        communityId: community.id,
        reportId: 'mock-report-$number',
      );

  pageGolden(
    'received_reports',
    core: demoCore,
    page: () => list(DemoCommunity.translation),
  );
  pageGolden(
    'received_reports_none',
    core: demoCore,
    page: () => list(DemoCommunity.hiking),
  );
  pageGolden(
    'received_report',
    core: demoCore,
    page: () => report(DemoCommunity.translation, 3),
  );
  pageGolden(
    'received_report_message',
    core: demoCore,
    page: () => report(DemoCommunity.translation, 1),
  );
  pageGolden(
    'received_report_unconfirmed',
    core: demoCore,
    page: () => report(DemoCommunity.translation, 2),
  );
  // The channel opens at the message and marks it for a moment.
  pageGolden(
    'received_report_channel',
    core: demoCore,
    page: () => report(DemoCommunity.translation, 1),
    act: (tester) => tapOn(tester, key('report.message')),
  );
  pageGolden(
    'received_report_file',
    core: () =>
        (_admin()..received(
              target: _about(uploaded),
              reason: ReportReason.illegal,
            ))
            .core,
    page: () => _page('mock-report-1'),
    act: (tester) => tapOn(tester, key('report.file')),
  );

  group('The list', () {
    testWidgets('has what waits for the user first', (tester) async {
      final now = _admin();
      final done = now.received();
      final waits = [
        now.received(target: _about(said)),
        now.received(
          target: _about(unvouched),
          reason: ReportReason.other,
          comment: '头像和群主一样，\n名字也一样。',
        ),
      ];
      now.reports.setDone(done, done: true);
      await pumpPage(tester, now.core, _list);
      expect(tester.widgetList(keyStarting('report.')).map((row) => row.key), [
        for (final id in [...waits.reversed, done]) Key('report.$id'),
      ]);
      expect(find.text('没有处理'), findsOneWidget);
      expect(find.text('处理完了'), findsOneWidget);
      expect(find.text('“小本”的消息'), findsOneWidget);
      expect(find.text('不知道是谁发的消息'), findsOneWidget);
      expect(find.text('“Ada”举报的'), findsNWidgets(3));
      expect(find.text('其他：头像和群主一样， 名字也一样。'), findsOneWidget);
    });

    testWidgets('grows as reports come in, and leads to each', (tester) async {
      final now = _admin();
      await pumpPage(tester, now.core, _list);
      expect(find.text('没有举报'), findsOneWidget);
      final id = now.received();
      await settle(tester);
      expect(find.text('没有处理'), findsOneWidget);
      expect(find.text('处理完了'), findsNothing);
      await tapOn(tester, key('report.$id'));
      expect(
        tester
            .widget<ReceivedReportPage>(find.byType(ReceivedReportPage))
            .reportId,
        id,
      );
    });

    testWidgets('says why it does not show, and tries again', (tester) async {
      final now = _admin();
      final id = now.received();
      now.communities.openError = offline;
      await pumpPage(tester, now.core, _list);
      expect(key('report.$id'), findsNothing);
      now.communities.openError = null;
      await tapOn(tester, key('page.retry'));
      expect(key('report.$id'), findsOneWidget);
    });
  });

  testWidgets('shows who reports whom, why and when', (tester) async {
    final now = _admin();
    final id = now.received(
      target: _about(said),
      reason: ReportReason.scam,
      comment: '先收了我的定金。',
      sentAtMs: before(const Duration(hours: 5)),
    );
    await pumpPage(tester, now.core, _page(id));
    expect(find.text('诈骗'), findsOneWidget);
    expect(find.text('先收了我的定金。'), findsOneWidget);
    expect(find.text('2026年7月1日 09:30'), findsOneWidget);
    expect(find.text('@uben:usir.test'), findsOneWidget);
    expect(find.text('@uada:usir.test'), findsOneWidget);
    for (final handle in ['ben', 'ada']) {
      await tapOn(tester, key('report.person.$handle'));
      expect(
        tester.widget<MemberPage>(find.byType(MemberPage)).memberId,
        handle,
      );
      await goBack(tester);
    }
  });

  testWidgets('leads to the message in its channel', (tester) async {
    final now = _admin();
    final id = now.received(target: _about(said));
    await pumpPage(tester, now.core, _page(id));
    await tapOn(tester, key('report.message'));
    await settle(tester);
    expect(find.byType(ChannelsPage), findsOneWidget);
    expect(bubble(said.messageId), findsOneWidget);
    expect(find.text('找不到这条消息了'), findsNothing);
  });

  testWidgets('says when the message is no longer in its channel', (
    tester,
  ) async {
    final now = _admin();
    final id = now.received(target: _about(said));
    now.community.channels['general'] = MockConversation(
      'room-general',
      items: [now.general.items.first],
    );
    await pumpPage(tester, now.core, _page(id));
    await tapOn(tester, key('report.message'));
    await settle(tester);
    expect(find.text('找不到这条消息了'), findsOneWidget);
    // The rest of the channel shows all the same.
    expect(bubble('asked'), findsOneWidget);
  });

  testWidgets('leads to the file, with what can be done about it', (
    tester,
  ) async {
    final now = _admin();
    now.files.receive(fileOf('another', '路线图.pdf'));
    final id = now.received(target: _about(uploaded));
    await pumpPage(tester, now.core, _page(id));
    await tapOn(tester, key('report.file'));
    await settle(tester);
    expect(find.byType(ReportedFilePage), findsOneWidget);
    // Only this one, not everything in the channel.
    expect(find.byType(FileRow), findsOneWidget);
    expect(find.textContaining('内部名单.xlsx'), findsOneWidget);
    now.files.recallByOther(uploaded.messageId);
    await settle(tester);
    expect(find.text('找不到这个文件了'), findsOneWidget);
  });

  testWidgets('shows no message that only the reporter knows', (tester) async {
    final now = _admin();
    final id = now.received(
      target: _about(
        const ChannelMessage(channel: 'general', messageId: 'recalled'),
      ),
      claimedSender: 'ben',
    );
    await pumpPage(tester, now.core, _page(id));
    expect(find.text('只有举报人这么说'), findsOneWidget);
    expect(key('report.person.ben'), findsOneWidget);
    expect(key('report.message'), findsNothing);
  });

  testWidgets('names nobody whom nobody vouches for', (tester) async {
    final now = _admin();
    final id = now.received(target: _about(unvouched));
    await pumpPage(tester, now.core, _page(id));
    expect(keyStarting('report.person.'), findsOneWidget);
    expect(key('report.person.ada'), findsOneWidget);
    expect(key('report.message'), findsOneWidget);
    expect(find.textContaining('点名字打开成员资料'), findsNothing);
  });

  testWidgets('says what the user can do about an ordinary member', (
    tester,
  ) async {
    final now = _admin();
    final id = now.received();
    await pumpPage(tester, now.core, _page(id));
    final hint = find.textContaining('点名字打开成员资料');
    expect(hint, findsOneWidget);
    now.community.memberLeft('ben');
    await settle(tester);
    expect(find.text('已离开'), findsOneWidget);
    expect(hint, findsNothing);
    // An admin cannot do anything about another one.
    final admin = now.received(
      target: const ReportTarget.member(handle: 'cleo'),
    );
    await pumpPage(tester, now.core, _page(admin));
    expect(key('report.person.cleo'), findsOneWidget);
    expect(hint, findsNothing);
  });

  group('What the user has dealt with', () {
    testWidgets('is marked, and the next one waits in the list', (
      tester,
    ) async {
      final now = _admin();
      final id = now.received();
      await pumpPage(tester, now.core, _list);
      await tapOn(tester, key('report.$id'));
      await tapOn(tester, _mark);
      expect(now.done(id), isTrue);
      expect(find.byType(ReceivedReportsPage), findsOneWidget);
      expect(find.text('已标为处理完'), findsOneWidget);
      expect(find.text('处理完了'), findsOneWidget);
      expect(find.text('没有处理'), findsNothing);
    });

    testWidgets('can wait again', (tester) async {
      final now = _admin();
      final id = now.received();
      now.reports.setDone(id, done: true);
      await pumpPage(tester, now.core, _page(id));
      expect(find.text('改回没有处理'), findsOneWidget);
      await tapOn(tester, _mark);
      expect(now.done(id), isFalse);
      // The user is not through with it.
      expect(find.byType(ReceivedReportPage), findsOneWidget);
      expect(find.text('标为处理完'), findsOneWidget);
    });

    testWidgets('stays as it is when the mark fails', (tester) async {
      final now = _admin();
      final id = now.received();
      await pumpPage(tester, now.core, _page(id));
      now.communities.openError = offline;
      await tapOn(tester, _mark);
      expect(now.done(id), isFalse);
      expect(
        find.descendant(
          of: find.byType(ActionError),
          matching: find.byType(NoticeCard),
        ),
        findsOneWidget,
      );
      expect(canTap(tester, _mark), isTrue);
    });
  });

  testWidgets('closes to those who do not run the community any more', (
    tester,
  ) async {
    for (final page in [(String _) => _list, _page]) {
      final now = _admin();
      final id = now.received();
      await pumpPage(tester, now.core, page(id));
      expect(keyStarting('report.'), findsWidgets);
      now.community.demoted();
      await settle(tester);
      expect(keyStarting('report.'), findsNothing);
      expect(find.byType(NotAllowed), findsOneWidget);
    }
  });

  testWidgets('stay while the community is being closed', (tester) async {
    final now = _admin();
    final id = now.received(target: _about(uploaded));
    now.communities.inside.close(dissolvesAtMs: dissolution);
    await pumpPage(tester, now.core, _list);
    await tapOn(tester, key('report.$id'));
    await tapOn(tester, key('report.file'));
    expect(find.byType(ReportedFilePage), findsOneWidget);
    expect(key('admin.closing'), findsNothing);
    await goBack(tester);
    await tapOn(tester, _mark);
    expect(now.done(id), isTrue);

    await pumpPage(tester, now.core, _page('gone'));
    expect(find.byType(ReportGone), findsOneWidget);
  });

  testWidgets('says when a report is no longer there', (tester) async {
    await pumpPage(tester, _admin().core, _page('gone'));
    expect(find.byType(ReportGone), findsOneWidget);
    expect(_mark, findsNothing);
  });

  testWidgets('reads whom it is about first, then why, and who says so', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = const Size(400, 1200);
    addTearDown(tester.view.reset);
    final now = _admin();
    final id = now.received(target: _about(said), comment: '先收了我的定金。');
    await pumpPage(tester, now.core, _page(id));
    final read = readAloud(tester);
    final order = [
      for (final part in [
        '小本\n@uben:usir.test',
        '看这条消息\n在频道“综合聊天”里',
        '原因\n骚扰、辱骂',
        '说明\n先收了我的定金。',
        'Ada\n@uada:usir.test\n群主',
        '标为处理完',
      ])
        read.indexOf(part),
    ];
    expect(order, isNot(contains(-1)), reason: read.join('\n--\n'));
    expect(order, [...order]..sort());
    semantics.dispose();
  });
}
