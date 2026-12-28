// SPDX-License-Identifier: AGPL-3.0-only

// The ways to a report to the operators of servers, all over the app.

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/communities/community_page.dart';
import 'package:usir_app/features/communities/preview_page.dart';
import 'package:usir_app/features/communities/profile_page.dart';
import 'package:usir_app/features/messages/chat_info_page.dart';
import 'package:usir_app/features/messages/private_chat_page.dart';
import 'package:usir_app/features/messages/request_page.dart';
import 'package:usir_app/features/reports/operator_report_page.dart';
import 'package:usir_app/features/reports/operator_subject.dart';
import 'package:usir_app/features/reports/report_page.dart';
import 'package:usir_app/features/reports/sent_report_page.dart';

import '../conversation/conversations.dart' as talk;
import '../messages/pages.dart' as chats;
import '../messages/pages.dart' show requestOf;
import 'operators.dart';
import 'reports.dart';

const _chat = ChatInfoPage(chatId: 'chat');
const _request = RequestPage(chatId: 'chat');
const _preview = CommunityPreviewPage(
  communityId: hiking,
  serverName: elsewhere,
);

/// 小本's message in 综合聊天.
const _said = (channel: 'general', messageId: 'said');

void main() {
  /// Shows [page] on a phone high enough for all of it.
  Future<void> open(WidgetTester tester, MockUsirApp core, Widget page) {
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = const Size(400, 1600);
    addTearDown(tester.view.reset);
    return pumpPage(tester, core, page);
  }

  /// The page on which the user reports something to the operators.
  OperatorReportPage opened(WidgetTester tester) =>
      tester.widget<OperatorReportPage>(find.byType(OperatorReportPage));

  group('about a private chat', () {
    testWidgets('are in its details, once the other has done something', (
      tester,
    ) async {
      for (final state in ChatState.values) {
        final core = withBen(state: state, request: requestOf());
        await open(tester, core, _chat);
        expect(key('info.block'), findsOneWidget);
        expect(key('info.report'), switch (state) {
          ChatState.incoming ||
          ChatState.active ||
          ChatState.peerLeft => findsOneWidget,
          ChatState.requested || ChatState.declined => findsNothing,
        }, reason: state.name);
      }

      await open(tester, withBen(), _chat);
      await tapOn(tester, key('info.report'));
      final subject = opened(tester).subject as ReportedChat;
      expect(subject.chat.chatId, 'chat');
      expect(opened(tester).messages, isEmpty);
    });

    testWidgets('are in the menu of a message, which is picked then', (
      tester,
    ) async {
      final core = withBen();
      await pumpPage(tester, core, const PrivateChatPage(chatId: 'chat'));
      await tester.longPress(talk.bubble('threat'));
      await settle(tester);
      await tapOn(tester, find.byIcon(Icons.flag_outlined));
      expect((opened(tester).subject as ReportedChat).chat.chatId, 'chat');
      expect(opened(tester).messages, const [
        (channel: null, messageId: 'threat'),
      ]);
      await tapOn(tester, key('report.reason.violence'));
      await tapOn(tester, key('report.send'));
      expect(core.reportsApi.taken, hasLength(1));
      // Back at the messages, where the report began.
      await tapOn(tester, key('receipt.done'));
      expect(talk.bubble('threat'), findsOneWidget);
    });

    testWidgets('are on the page of a request', (tester) async {
      final core = withBen(state: ChatState.incoming, request: requestOf());
      await open(tester, core, _request);
      await tapOn(tester, key('request.report'));
      expect((opened(tester).subject as ReportedChat).isRequest, isTrue);
      // It waits for an answer all the same.
      await goBack(tester);
      expect(canTap(tester, key('request.accept')), isTrue);
    });
  });

  group('about a community', () {
    testWidgets('are for its members, but not for the owner', (tester) async {
      for (final role in CommunityRole.values) {
        final now = Reporting(role: role);
        await open(
          tester,
          now.core,
          const CommunityProfilePage(communityId: hiking),
        );
        expect(key('profile.reports'), findsOneWidget);
        if (role == CommunityRole.owner) {
          expect(key('report.community'), findsNothing);
          continue;
        }
        await tapOn(tester, key('report.community'));
        final subject = opened(tester).subject as ReportedCommunity;
        expect(subject.communityId, hiking);
        expect(subject.isMember, isTrue);
        expect(subject.hasMessages, isTrue);
        expect(find.textContaining('这里举报的是整个社群'), findsOneWidget);
      }
    });

    testWidgets('are for everybody who is not in it, or not any more', (
      tester,
    ) async {
      for (final (state, wasIn) in const [
        (CommunityState.invited(), false),
        (CommunityState.applied(), false),
        (CommunityState.rejected(), false),
        (CommunityState.left(), true),
        (CommunityState.removed(byOperator: false), true),
        (CommunityState.banned(byOperator: false), true),
        (CommunityState.blocked(block: CommunityBlock.communityHere), true),
        (CommunityState.dissolved(), true),
      ]) {
        final view = communityIn(state, wasIn: wasIn);
        final core = signedIn(TestCommunities(views: [view]));
        await open(tester, core, const CommunityPage(communityId: hiking));
        await tapOn(tester, key('report.community'));
        final subject = opened(tester).subject as ReportedCommunity;
        expect(subject.communityId, hiking, reason: '$state');
        expect(subject.name, '周末爬山');
        expect(subject.isMember, isFalse);
        // Only there can be messages where the user has been.
        expect(subject.hasMessages, wasIn);
      }
    });

    testWidgets('are for those who see it from outside, once they know its '
        'name', (tester) async {
      final communities = TestCommunities(
        error: MockCommunityErrors.remoteUnreachable,
      );
      await open(tester, signedIn(communities), _preview);
      expect(key('report.community'), findsNothing);

      await open(
        tester,
        signedIn(TestCommunities(preview: previewOf())),
        _preview,
      );
      await tapOn(tester, key('report.community'));
      final subject = opened(tester).subject as ReportedCommunity;
      expect(subject.communityId, hiking);
      expect(subject.name, '周末爬山');
      expect(subject.hasMessages, isFalse);
    });

    testWidgets('are for those who come back by a link', (tester) async {
      for (final (state, error) in const [
        (CommunityState.dissolved(), null),
        (CommunityState.banned(byOperator: false), null),
        (CommunityState.banned(byOperator: false), offline),
        (CommunityState.left(), null),
        (CommunityState.removed(byOperator: false), null),
      ]) {
        final communities = TestCommunities(
          views: [communityIn(state, wasIn: true)],
          preview: previewOf(),
          error: error,
        );
        await open(tester, signedIn(communities), _preview);
        await tapOn(tester, key('report.community'));
        final subject = opened(tester).subject as ReportedCommunity;
        expect(subject.view?.state, state);
        expect(subject.hasMessages, isTrue, reason: '$state');
      }
    });
  });

  testWidgets('are closed while the account can only be read', (tester) async {
    const phase = SessionPhase.readOnly;
    MockUsirApp withChat(ChatState state) => chats.signedIn(
      MockChatsApi(
        userId: me,
        chats: [chatWithBen(state: state, request: requestOf())],
      ),
      phase: phase,
    );

    await open(tester, withChat(ChatState.active), _chat);
    expect(tester.widget<SectionRow>(key('info.report')).onTap, isNull);
    await open(tester, withChat(ChatState.incoming), _request);
    expect(canTap(tester, key('request.report')), isFalse);

    for (final (state, page) in const [
      (
        CommunityState.member(),
        CommunityProfilePage(communityId: hiking) as Widget,
      ),
      (CommunityState.left(), CommunityPage(communityId: hiking)),
    ]) {
      final communities = TestCommunities(
        views: [communityIn(state, wasIn: true)],
      );
      await open(tester, signedIn(communities, phase: phase), page);
      final row = find.byWidgetPredicate(
        (widget) => widget is SectionRow && widget.title == '举报这个社群',
      );
      expect(tester.widget<SectionRow>(row).onTap, isNull, reason: '$state');
    }
    final communities = TestCommunities(preview: previewOf());
    await open(tester, signedIn(communities, phase: phase), _preview);
    final button = find.widgetWithText(UsirButton, '举报这个社群');
    expect(canTap(tester, button), isFalse);
  });

  group('in place of a report to the owner and the admins', () {
    /// [hiking] with nobody but its owner to run it.
    Reporting alone(CommunityRole role) => Reporting(
      role: role,
      members: [
        for (final member in people(role))
          if (member.role != CommunityRole.admin) member,
      ],
    );

    testWidgets('are where nobody would get that', (tester) async {
      final now = alone(CommunityRole.member);
      now.general.receive(
        talk.incoming('owners', '交了钱才能留在群里。', sender: talk.ada),
      );
      await open(
        tester,
        now.core,
        ReportPage(
          community: now.community.current,
          subject: now.about(
            const ChannelMessage(channel: 'general', messageId: 'owners'),
          ),
        ),
      );
      await tapOn(tester, key('report.instead'));
      expect((opened(tester).subject as ReportedCommunity).communityId, hiking);
      expect(opened(tester).messages, const [
        (channel: 'general', messageId: 'owners'),
      ]);
      // It is there in place of the page that did not help.
      await goBack(tester);
      expect(belowPage, findsOneWidget);

      // Without a message there is none to pick.
      await open(
        tester,
        now.core,
        now.page(const ReportedMember(handle: 'ada', name: 'Ada')),
      );
      await tapOn(tester, key('report.instead'));
      expect(opened(tester).messages, isEmpty);
    });

    testWidgets('are where nobody answered', (tester) async {
      for (final (target, messages) in [
        (const ReportTarget.member(handle: 'ben'), isEmpty),
        (const ReportTarget.message(message: said), equals(const [_said])),
      ]) {
        final now = Reporting();
        final id = now.sent(target: target);
        final page = SentReportPage(communityId: hiking, reportId: id);
        await open(tester, now.core, page);
        expect(key('report.instead'), findsNothing);
        now.reports.giveUp(id);
        await settle(tester);
        await tapOn(tester, key('report.instead'));
        expect(opened(tester).messages, messages);
        // The report that nobody answered stays.
        await goBack(tester);
        expect(find.byType(SentReportPage), findsOneWidget);
      }
    });

    testWidgets('are not for the owner', (tester) async {
      final now = alone(CommunityRole.owner);
      await open(tester, now.core, now.page(ben));
      expect(key('report.nobody'), findsOneWidget);
      expect(key('report.instead'), findsNothing);

      final owner = Reporting(role: CommunityRole.owner);
      final id = owner.sent();
      owner.reports.giveUp(id);
      await open(
        tester,
        owner.core,
        SentReportPage(communityId: hiking, reportId: id),
      );
      expect(find.text('一个星期没有人确认收到'), findsOneWidget);
      expect(key('report.instead'), findsNothing);
    });
  });

  group('besides a report to the owner and the admins', () {
    testWidgets('are where it is about harm to minors', (tester) async {
      final now = Reporting();
      await open(tester, now.core, now.page(now.about(said)));
      await tapOn(tester, key('report.reason.minors'));
      await tapOn(tester, key('report.send'));
      expect(find.byType(SentReportPage), findsOneWidget);
      expect(find.text('也可以告诉运营者'), findsOneWidget);
      await tapOn(tester, key('report.instead'));
      expect((opened(tester).subject as ReportedCommunity).communityId, hiking);
      expect(opened(tester).messages, const [_said]);
      await goBack(tester);

      // One way there is enough once nobody answered.
      now.reports.giveUp(now.reports.sent.single.reportId);
      await settle(tester);
      expect(key('report.minors'), findsNothing);
      expect(key('report.instead'), findsOneWidget);
    });

    testWidgets('are also there once somebody has it', (tester) async {
      final now = Reporting();
      final id = now.sent(reason: ReportReason.minors);
      now.reports.confirm(id, '@uada:usir.test');
      await open(
        tester,
        now.core,
        SentReportPage(communityId: hiking, reportId: id),
      );
      expect(find.text('已经送到'), findsOneWidget);
      expect(key('report.minors'), findsOneWidget);
    });

    testWidgets('are not for the owner', (tester) async {
      final owner = Reporting(role: CommunityRole.owner);
      final id = owner.sent(reason: ReportReason.minors);
      await open(
        tester,
        owner.core,
        SentReportPage(communityId: hiking, reportId: id),
      );
      expect(key('report.status'), findsOneWidget);
      expect(key('report.minors'), findsNothing);
      expect(key('report.instead'), findsNothing);
    });
  });
}
