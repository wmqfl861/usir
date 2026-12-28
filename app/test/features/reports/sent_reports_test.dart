// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:clock/clock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/communities/channels_page.dart';
import 'package:usir_app/features/communities/file_row.dart';
import 'package:usir_app/features/communities/member_page.dart';
import 'package:usir_app/features/messages/verify_in_person_page.dart';
import 'package:usir_app/features/reports/report_parts.dart';
import 'package:usir_app/features/reports/sent_report_page.dart';
import 'package:usir_app/features/reports/sent_reports_page.dart';
import 'package:usir_app/shell/user_action.dart';

import '../../support/read_aloud.dart';
import '../conversation/conversations.dart' show bubble;
import 'reports.dart';

const _list = SentReportsPage(communityId: hiking);

SentReportPage _page(String report) =>
    SentReportPage(communityId: hiking, reportId: report);

/// A report about [message].
ReportTarget _about(ChannelMessage message) =>
    ReportTarget.message(message: message);

/// Accounts of those who run [hiking].
const _ada = '@uada:usir.test';
const _cleo = '@ucleo:usir.test';

/// The demo account with a report in every state in one of its communities:
/// the one that nobody confirmed is there anyway.
MockUsirApp _several() {
  final core = demoCore();
  final community = core.communitiesApi.community(DemoCommunity.games.id)!;
  final reports = community.reports;
  String at(Duration ago, ReportTarget target, ReportReason reason) =>
      withClock(
        Clock.fixed(pictureTime.subtract(ago)),
        () => reports.send(target, reason, null).reportId,
      );
  final tomas = ReportTarget.member(handle: demoHandle(DemoPerson.tomas));
  ReportTarget message(int index) => _about(
    ChannelMessage(
      channel: 'general',
      messageId: 'demo-room-games-general-$index',
    ),
  );
  reports.confirm(
    at(const Duration(days: 1), message(0), ReportReason.harassment),
    DemoPerson.mika.id,
  );
  reports.online = false;
  at(const Duration(hours: 5), message(2), ReportReason.other);
  reports.online = true;
  community.identityProblems[DemoPerson.noor.id] =
      MockCommunityErrors.identityChanged;
  at(const Duration(minutes: 20), tomas, ReportReason.scam);
  return core;
}

/// The card about a recipient who does not get the report.
Finder _held(String handle) => key('report.held.$handle');

/// What the page says about a recipient.
Finder _at(String handle, String text) => find.descendant(
  of: key('report.person.$handle'),
  matching: find.text(text),
);

void main() {
  setUpGoldens();

  pageGolden(
    'sent_reports',
    core: _several,
    page: () => SentReportsPage(communityId: DemoCommunity.games.id),
  );
  pageGolden(
    'sent_reports_none',
    core: demoCore,
    page: () => SentReportsPage(communityId: DemoCommunity.film.id),
  );

  // The mock core numbers the reports of a community from 1.
  const first = 'mock-report-1';
  pageGolden(
    'sent_report_held_back',
    core: demoCore,
    page: () =>
        SentReportPage(communityId: DemoCommunity.reading.id, reportId: first),
    size: const Size(360, 1080),
  );
  pageGolden(
    'sent_report_unanswered',
    core: demoCore,
    page: () =>
        SentReportPage(communityId: DemoCommunity.games.id, reportId: first),
    size: const Size(360, 960),
  );
  pageGolden(
    'sent_report_arrived',
    core: () {
      final now = Reporting()..sent(target: _about(said));
      now.reports.confirm(first, _ada);
      return now.core;
    },
    page: () => _page(first),
    size: const Size(360, 960),
  );
  pageGolden(
    'sent_report_minors',
    core: () => (Reporting()..sent(reason: ReportReason.minors)).core,
    page: () => _page(first),
    size: const Size(360, 960),
  );
  pageGolden(
    'sent_report_forget',
    core: () => (Reporting()..sent()).core,
    page: () => _page(first),
    act: (tester) => tapOn(tester, key('report.forget')),
  );
  pageGolden(
    'sent_report_gone',
    core: () => Reporting().core,
    page: () => _page(first),
  );

  group('The list', () {
    testWidgets('has the latest first, and leads to each', (tester) async {
      final now = Reporting();
      final ids = [
        now.sent(),
        now.sent(target: _about(said)),
        now.sent(target: _about(unvouched)),
      ];
      await pumpPage(tester, now.core, _list);
      expect(tester.widgetList(keyStarting('report.')).map((row) => row.key), [
        for (final id in ids.reversed) Key('report.$id'),
      ]);
      expect(find.text('小本'), findsOneWidget);
      expect(find.text('“小本”的消息'), findsOneWidget);
      expect(find.text('不知道是谁发的消息'), findsOneWidget);
      await tapOn(tester, key('report.${ids[1]}'));
      expect(
        tester.widget<SentReportPage>(find.byType(SentReportPage)).reportId,
        ids[1],
      );
    });

    testWidgets('says where the user has to do something', (tester) async {
      final now = Reporting();
      now.community.identityProblems.addAll({
        _ada: MockCommunityErrors.identityChanged,
        _cleo: MockCommunityErrors.identityUpdating,
      });
      await pumpPage(tester, now.core, _list);
      expect(find.text('没有举报'), findsOneWidget);
      now.sent();
      await settle(tester);
      expect(find.text('有人没有收到，要你看一下'), findsOneWidget);
      // The rest comes by itself.
      await now.community.confirmRecipient(handle: 'ada');
      await settle(tester);
      expect(find.text('已经发出'), findsOneWidget);
    });
  });

  testWidgets('follows how far a report is', (tester) async {
    final now = Reporting();
    now.reports.online = false;
    final id = now.sent();
    await pumpPage(tester, now.core, _page(id));
    expect(find.textContaining('连上网以后，这台手机会自己送'), findsOneWidget);
    expect(_at('ada', '还没有送出去'), findsOneWidget);

    now.reports.online = true;
    await settle(tester);
    expect(find.text('已经发出'), findsOneWidget);
    expect(_at('ada', '已送出，还没有确认收到'), findsOneWidget);

    now.reports.confirm(id, _ada);
    await settle(tester);
    expect(find.text('已经送到'), findsOneWidget);
    expect(_at('ada', '手机收到了'), findsOneWidget);
    expect(_at('cleo', '已送出，还没有确认收到'), findsOneWidget);
  });

  testWidgets('says when nobody confirmed it for a week', (tester) async {
    final now = Reporting();
    now.community.identityProblems[_cleo] = MockCommunityErrors.identityChanged;
    final id = now.sent();
    await pumpPage(tester, now.core, _page(id));
    expect(_held('cleo'), findsOneWidget);
    now.reports.giveUp(id);
    await settle(tester);
    expect(find.text('一个星期没有人确认收到'), findsOneWidget);
    // It does not go out any more, whatever the user says about them.
    expect(_held('cleo'), findsNothing);
    expect(_at('cleo', '没有交给对方'), findsOneWidget);
  });

  group('Somebody whom this phone is not sure of', () {
    testWidgets('is named with what can be done about it', (tester) async {
      for (final (problem, text, verifies, confirms) in [
        (MockCommunityErrors.identityChanged, '对方的加密身份和这台手机记着的不一样', true, true),
        (MockCommunityErrors.identityNoRecord, '不记得对方当时的身份', true, true),
        (MockCommunityErrors.identityNotSetUp, '还没有设置好加密', false, false),
        (MockCommunityErrors.identityUpdating, '正在更换密钥', false, false),
        (MockCommunityErrors.identityUnproven, '拿不出身份证明', true, false),
        (MockCommunityErrors.identityWarning, '服务器给出的身份证明不对', true, false),
        (MockErrors.unsupported, '', false, false),
      ]) {
        final now = Reporting();
        now.community.identityProblems[_ada] = problem;
        final id = now.sent();
        await pumpPage(tester, now.core, _page(id));
        final card = _held('ada');
        Finder inCard(Finder what) => find.descendant(of: card, matching: what);
        final reason = problem.code;
        expect(inCard(find.text('没有交给“Ada”')), findsOneWidget, reason: reason);
        expect(inCard(find.textContaining(text)), findsWidgets, reason: reason);
        expect(
          inCard(find.byType(VerifyButton)),
          verifies ? findsOneWidget : findsNothing,
          reason: reason,
        );
        expect(
          inCard(key('report.confirm.ada')),
          confirms ? findsOneWidget : findsNothing,
          reason: reason,
        );
        expect(_held('cleo'), findsNothing);
        // The others have it nevertheless.
        expect(find.text('已经发出'), findsOneWidget);
      }
    });

    testWidgets('gets it once the user says that it is them', (tester) async {
      final now = Reporting();
      now.community.identityProblems.addAll({
        _ada: MockCommunityErrors.identityChanged,
        _cleo: MockCommunityErrors.identityNoRecord,
      });
      final id = now.sent();
      await pumpPage(tester, now.core, _page(id));
      expect(find.textContaining('现在还不能交给任何人'), findsOneWidget);
      await tapOn(tester, key('report.confirm.ada'));
      expect(find.textContaining('还没有问过，就先不要确认'), findsOneWidget);
      await tapOn(tester, refuse);
      expect(_held('ada'), findsOneWidget);

      await tapOn(tester, key('report.confirm.ada'));
      await tapOn(tester, agree);
      expect(_held('ada'), findsNothing);
      expect(_at('ada', '已送出，还没有确认收到'), findsOneWidget);
      // About Cleo the user has not said anything.
      expect(_held('cleo'), findsOneWidget);
      expect(find.text('已经发出'), findsOneWidget);
    });

    testWidgets('gets it once the user has scanned their code', (tester) async {
      await pumpPage(
        tester,
        demoCore(),
        SentReportPage(communityId: DemoCommunity.reading.id, reportId: first),
      );
      final owner = demoHandle(DemoPerson.shuqing);
      expect(_held(owner), findsOneWidget);
      await tapOn(tester, key('verify.open'));
      systemOf(tester).showCode(demoUserLink(DemoPerson.shuqing));
      await settle(tester);
      await tapOn(tester, key('verify.done'));
      expect(find.byType(VerifyInPersonPage), findsNothing);
      expect(_held(owner), findsNothing);
      expect(find.text('已经发出'), findsOneWidget);
    });

    testWidgets('does not get it when they changed again meanwhile', (
      tester,
    ) async {
      for (final (error, text) in [
        (MockCommunityErrors.identityChanged, '刚才对方的身份又变了'),
        (MockErrors.notFound, '现在还不能确认，过一会儿再试'),
        (offline, '网络'),
      ]) {
        final now = Reporting();
        now.community.identityProblems[_ada] =
            MockCommunityErrors.identityChanged;
        final id = now.sent();
        await pumpPage(tester, now.core, _page(id));
        now.community.confirmError = error;
        await tapOn(tester, key('report.confirm.ada'));
        await tapOn(tester, agree);
        expect(
          find.descendant(
            of: _held('ada'),
            matching: find.textContaining(text),
          ),
          findsOneWidget,
          reason: error.code,
        );
        expect(_at('ada', '没有交给对方'), findsOneWidget);
      }
    });
  });

  group('Deleting a report', () {
    testWidgets('needs a question, and closes the page', (tester) async {
      final now = Reporting();
      final id = now.sent();
      await pumpPage(tester, now.core, _page(id));
      await tapOn(tester, key('report.forget'));
      expect(find.textContaining('这台手机不再送它'), findsOneWidget);
      await tapOn(tester, refuse);
      expect(now.reports.sent, hasLength(1));

      await tapOn(tester, key('report.forget'));
      await tapOn(tester, agree);
      expect(now.reports.sent, isEmpty);
      expect(belowPage, findsOneWidget);
      expect(find.text('已删除'), findsOneWidget);
    });

    testWidgets('leaves it with those who have it', (tester) async {
      final now = Reporting();
      final id = now.sent();
      now.reports.confirm(id, _ada);
      await pumpPage(tester, now.core, _page(id));
      await tapOn(tester, key('report.forget'));
      expect(find.textContaining('已经收到的人那里还有'), findsOneWidget);
      expect(find.textContaining('不再送它'), findsNothing);
    });

    testWidgets('says why it did not work', (tester) async {
      final now = Reporting();
      final id = now.sent();
      await pumpPage(tester, now.core, _page(id));
      now.communities.openError = offline;
      await tapOn(tester, key('report.forget'));
      await tapOn(tester, agree);
      expect(find.byType(ActionError), findsOneWidget);
      expect(find.byType(SentReportPage), findsOneWidget);
      expect(now.reports.sent, hasLength(1));
    });

    testWidgets('elsewhere leaves nothing on the page', (tester) async {
      final now = Reporting();
      final id = now.sent();
      await pumpPage(tester, now.core, _page(id));
      now.reports.dismiss(id);
      await settle(tester);
      expect(find.byType(ReportGone), findsOneWidget);
      expect(key('report.forget'), findsNothing);
    });
  });

  testWidgets('leads to whom and what it is about', (tester) async {
    final now = Reporting();
    final message = now.sent(
      target: _about(said),
      reason: ReportReason.scam,
      comment: '先收了我的定金。',
    );
    await pumpPage(tester, now.core, _page(message));
    expect(find.text('诈骗'), findsOneWidget);
    expect(find.text('先收了我的定金。'), findsOneWidget);
    expect(find.text('2026年7月1日 14:30'), findsOneWidget);
    // Accounts are only for those who run the community.
    expect(find.textContaining('usir.test'), findsNothing);
    await tapOn(tester, key('report.person.ben'));
    expect(tester.widget<MemberPage>(find.byType(MemberPage)).memberId, 'ben');
    await goBack(tester);
    expect(find.text('在频道“综合聊天”里'), findsOneWidget);
    await tapOn(tester, key('report.message'));
    await settle(tester);
    expect(find.byType(ChannelsPage), findsOneWidget);
    expect(bubble(said.messageId), findsOneWidget);

    final file = now.sent(target: _about(uploaded));
    await pumpPage(tester, now.core, _page(file));
    await tapOn(tester, key('report.file'));
    await settle(tester);
    expect(find.byType(ReportedFilePage), findsOneWidget);
    expect(find.byType(FileRow), findsOneWidget);
  });

  testWidgets('says who is no longer in the community', (tester) async {
    final now = Reporting();
    final id = now.sent();
    await pumpPage(tester, now.core, _page(id));
    expect(find.text('已离开'), findsNothing);
    now.community
      ..memberLeft('ben')
      ..memberLeft('cleo');
    await settle(tester);
    expect(_at('ben', '已离开'), findsOneWidget);
    expect(_at('cleo', '已离开'), findsOneWidget);
    expect(_at('ada', '群主'), findsOneWidget);
  });

  testWidgets('says nothing like that when the phone cannot know', (
    tester,
  ) async {
    // Without a login only the owner and the admins have a role.
    final now = Reporting(phase: SessionPhase.readOnly);
    final id = now.sent();
    now.community.memberLeft('ben');
    await pumpPage(tester, now.core, _page(id));
    expect(key('report.person.ben'), findsOneWidget);
    expect(find.text('已离开'), findsNothing);
    expect(_at('ada', '群主'), findsOneWidget);
    expect(_at('cleo', '管理员'), findsOneWidget);
  });

  testWidgets('says when the channel of the message is deleted', (
    tester,
  ) async {
    final now = Reporting();
    final id = now.sent(target: _about(said));
    await pumpPage(tester, now.core, _page(id));
    final view = now.community.current;
    now.community.current = MockCommunity.copyView(
      view,
      channels: [
        for (final channel in view.channels)
          if (channel.key != said.channel) channel,
      ],
    );
    await settle(tester);
    expect(find.text('消息所在的频道已经删除了'), findsOneWidget);
    expect(key('report.message'), findsNothing);
  });

  testWidgets('stays there while the community is being closed', (
    tester,
  ) async {
    final core = _several();
    core.communitiesApi
        .community(DemoCommunity.games.id)!
        .close(dissolvesAtMs: dissolution);
    await pumpPage(
      tester,
      core,
      SentReportsPage(communityId: DemoCommunity.games.id),
    );
    await tapOn(tester, keyStarting('report.').first);
    expect(key('report.status'), findsOneWidget);
    expect(key('admin.closing'), findsNothing);

    await pumpPage(
      tester,
      core,
      SentReportPage(communityId: DemoCommunity.games.id, reportId: 'gone'),
    );
    expect(find.byType(ReportGone), findsOneWidget);
  });

  testWidgets('stays there for those who left the community', (tester) async {
    final now = Reporting();
    final id = now.sent();
    now.community.out(const CommunityState.left());
    await pumpPage(tester, now.core, _list);
    await tapOn(tester, key('report.$id'));
    expect(find.text('垃圾广告、刷屏'), findsOneWidget);
    // There are no members to look at any more.
    final row = tester.widget<SectionRow>(
      find.byWidgetPredicate(
        (widget) => widget is SectionRow && widget.title == '小本',
      ),
    );
    expect(row.onTap, isNull);
  });

  testWidgets('reads how far it is first, and each person as one', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = const Size(400, 1200);
    addTearDown(tester.view.reset);
    final now = Reporting();
    now.community.identityProblems[_ada] = MockCommunityErrors.identityChanged;
    final id = now.sent();
    await pumpPage(tester, now.core, _page(id));
    final read = readAloud(tester);
    final order = [
      for (final start in ['已经发出', '没有交给“Ada”', 'Ada', 'Cleo', '小本', '原因'])
        read.indexWhere((text) => text.startsWith(start)),
    ];
    expect(order, isNot(contains(-1)));
    expect(order, [...order]..sort());
    expect(read, contains('Ada\n没有交给对方\n群主'));
    semantics.dispose();
  });
}
