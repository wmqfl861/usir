// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:clock/clock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/features/community_admin/applications_page.dart';
import 'package:usir_app/features/messages/notices_page.dart';
import 'package:usir_app/features/messages/private_chat_page.dart';
import 'package:usir_app/features/messages/request_page.dart';
import 'package:usir_app/features/reports/handed_in_reports_page.dart';
import 'package:usir_app/features/reports/received_reports_page.dart';
import 'package:usir_app/features/reports/sent_reports_page.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../../support/fake_system.dart';
import '../../support/page_goldens.dart';
import 'pages.dart';

void main() {
  setUpGoldens();

  // One of every kind.
  pageGolden('notices', page: () => const NoticesPage(), core: demoCore);

  pageGolden('notices_empty', page: () => const NoticesPage());

  pageGolden(
    'notices_loading',
    page: () => const NoticesPage(),
    core: () => signedIn(SilentChats()),
  );

  testWidgets('says the whole of what they are on a small phone', (
    tester,
  ) async {
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = smallPhone;
    addTearDown(tester.view.reset);
    await withClock(Clock.fixed(pictureTime), () async {
      final core = demoCore();
      await tester.pumpWidget(
        UsirShell(
          core: core,
          system: FakeSystem(core),
          locale: const Locale('en'),
          home: const NoticesPage(),
        ),
      );
      await settle(tester);
    });
    for (final words in [
      'Application to join',
      'Identity does not match',
      'No answer to your report',
    ]) {
      expect(showsWhole(tester, words), isTrue, reason: words);
    }
  });

  testWidgets('opens the request and the chat they are about', (tester) async {
    await pumpPage(tester, demoCore(), const NoticesPage());

    await tapOn(tester, key('notice.request:demo-chat-hemiao'));
    expect(find.byType(RequestPage), findsOneWidget);
    await goBack(tester);

    await tapOn(tester, key('notice.demo-notice-3'));
    expect(find.byType(PrivateChatPage), findsOneWidget);
    expect(key('alert.identityChanged'), findsOneWidget);
  });

  testWidgets('opens the lists that the others are about', (tester) async {
    final core = demoCore();
    await pumpPage(tester, core, const NoticesPage());
    for (final (kind, page) in [
      (NoticeKind.joinRequest, ApplicationsPage),
      (NoticeKind.reportDecided, HandedInReportsPage),
      (NoticeKind.report, ReceivedReportsPage),
      (NoticeKind.reportUnanswered, SentReportsPage),
    ]) {
      final notice = core.noticeList.value.firstWhere((n) => n.kind == kind);
      await tapOn(tester, key('notice.${notice.id}'));
      expect(find.byType(page), findsOneWidget, reason: kind.name);
      await goBack(tester);
    }
  });

  testWidgets('an answered request goes, whatever the notices say', (
    tester,
  ) async {
    final chats = MockChatsApi();
    final chat = chats.receiveRequest(from: ada, name: 'Ada')!;
    final core = signedIn(chats)
      ..noticeList.value = [
        Notice(
          id: 'notice',
          kind: NoticeKind.dmRequest,
          subjectId: chat,
          createdAtMs: 0,
        ),
      ];
    await pumpPage(tester, core, const NoticesPage());
    expect(find.text('私聊请求'), findsOneWidget);
    expect(find.text('Ada'), findsOneWidget);

    await chats.declineRequest(chatId: chat);
    await settle(tester);
    expect(find.text('没有通知'), findsOneWidget);
  });

  testWidgets('what came of a report is no news once the user has looked', (
    tester,
  ) async {
    final core = signedIn(MockChatsApi())
      ..noticeList.value = const [
        Notice(
          id: 'report-decided',
          kind: NoticeKind.reportDecided,
          subjectId: '',
          createdAtMs: 0,
        ),
      ];
    await pumpPage(tester, core, const NoticesPage());
    expect(find.text('运营者处理了你的举报'), findsOneWidget);
    // A page that cannot be loaded has shown nothing.
    core.reportsApi.error = MockErrors.offline;
    await tapOn(tester, key('notice.report-decided'));
    expect(find.byType(HandedInReportsPage), findsOneWidget);
    await goBack(tester);
    expect(find.text('运营者处理了你的举报'), findsOneWidget);

    core.reportsApi.error = null;
    await tapOn(tester, key('notice.report-decided'));
    await goBack(tester);
    expect(find.text('没有通知'), findsOneWidget);
  });

  testWidgets('names no community that the app does not know', (tester) async {
    final core = signedIn(MockChatsApi())
      ..noticeList.value = const [
        Notice(
          id: 'application',
          kind: NoticeKind.joinRequest,
          subjectId: 'unknown',
          createdAtMs: 0,
        ),
        Notice(
          id: 'report',
          kind: NoticeKind.report,
          subjectId: 'unknown',
          createdAtMs: 0,
        ),
      ];
    await pumpPage(tester, core, const NoticesPage());
    expect(find.text('入群申请'), findsOneWidget);
    expect(find.text('新的举报'), findsOneWidget);

    // Nothing to review there either.
    await tapOn(tester, key('notice.application'));
    expect(find.byType(ApplicationsPage), findsOneWidget);
    expect(keyStarting('approve.'), findsNothing);
  });
}
