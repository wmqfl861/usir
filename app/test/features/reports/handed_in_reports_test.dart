// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_reports.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/account/operator_contact.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/features/communities/community_page.dart';
import 'package:usir_app/features/communities/preview_page.dart';
import 'package:usir_app/features/messages/private_chat_page.dart';
import 'package:usir_app/features/reports/handed_in_report_page.dart';
import 'package:usir_app/features/reports/handed_in_reports.dart';
import 'package:usir_app/features/reports/handed_in_reports_page.dart';
import 'package:usir_app/generated/usir_constants.g.dart';

import '../../support/clipboard.dart';
import '../messages/pages.dart' as chats;
import 'operators.dart';
import 'reports.dart';

const _official = UsirConstants.officialServerName;
const _here = 'usir.test';
const _time = Duration(hours: 1);

const _list = HandedInReportsPage();

int _at(Duration ago) => pictureTime.subtract(ago).millisecondsSinceEpoch;

/// A report about [subject], or about [hiking] on the server [elsewhere], of
/// an account on [server], decided with [outcome] if there is one.
HandedInReport _report({
  String id = 'report',
  HandedInSubject subject = const HandedInSubject.community(
    communityId: hiking,
    serverName: elsewhere,
  ),
  String server = _here,
  bool forwarded = true,
  OperatorOutcome? outcome,
}) => HandedInReport(
  reportId: id,
  subject: subject,
  reason: ReportReason.harassment,
  atMs: _at(const Duration(days: 1)),
  recipients: [
    OperatorRecipient(kind: OperatorKind.ownServer, serverName: server),
    if (forwarded)
      const OperatorRecipient(
        kind: OperatorKind.communityServer,
        serverName: elsewhere,
      ),
  ],
  decision: outcome == null
      ? null
      : OperatorDecision(outcome: outcome, atMs: _at(_time)),
);

const _chat = HandedInSubject.chat(chatId: 'chat');

/// A page with each of [reports].
HandedInPage _page(List<HandedInReport> reports, [String? next]) =>
    HandedInPage(items: reports, nextCursor: next);

/// The account on a mock core whose server has [reports].
MockUsirApp _core(MockReportsApi reports) => Reporting(operators: reports).core;

/// Scrolls the page on top down to [target].
Future<void> _scrollTo(WidgetTester tester, Finder target) async {
  await tester.scrollUntilVisible(
    target,
    200,
    scrollable: find.byType(Scrollable).last,
  );
  await settle(tester);
}

/// The report that a row or a page is about.
Finder _row(String id) => key('handedIn.$id');

final _status = key('handedIn.status');
final _disagree = key('handedIn.disagree');
final _subject = key('handedIn.subject');

void main() {
  setUpGoldens();

  pageGolden('handed_in', core: demoCore, page: () => _list);
  pageGolden('handed_in_none', core: () => Reporting().core, page: () => _list);
  pageGolden(
    'handed_in_too_old',
    core: () => _core(MockReportsApi()..tells = false),
    page: () => _list,
  );
  // About a private chat, on the official server.
  pageGolden(
    'handed_in_acted',
    core: demoCore,
    page: () => HandedInReportPage(report: demoReportsApi().own[1]),
    size: const Size(360, 860),
  );
  pageGolden(
    'handed_in_nothing_wrong',
    core: () => Reporting().core,
    page: () => HandedInReportPage(
      report: _report(
        id: 'r_Gd6JpT0sWx4NcVb9LhRkUa',
        outcome: OperatorOutcome.nothingWrong,
      ),
    ),
    size: const Size(360, 960),
  );

  group('The list', () {
    testWidgets('says of each what it was about and what came of it', (
      tester,
    ) async {
      await pumpPage(tester, demoCore(), _list);
      expect(
        [
          for (final row in tester.widgetList<ListRow>(
            find.descendant(
              of: find.byType(HandedInReportsPage),
              matching: find.byType(ListRow),
            ),
          ))
            (
              row.title,
              row.line!.toPlainText(),
              (row.below.single as Text).data,
            ),
        ],
        [
          ('community.example 上的社群', '诈骗', '还没有处理'),
          ('和“叶兰”的私聊', '骚扰、辱骂', '采取了措施'),
          ('社群“早起打卡”', '垃圾广告、刷屏', '没有发现问题'),
          ('一段私聊', '冒充别人', '处理过了'),
        ],
      );
      expect(find.textContaining('服务器就不再记得是谁举报的'), findsOneWidget);

      final second = demoReportsApi().own[1].reportId;
      await tapOn(tester, _row(second));
      expect(
        tester
            .widget<HandedInReportPage>(find.byType(HandedInReportPage))
            .report
            .reportId,
        second,
      );
    });

    testWidgets('has what the user reported, and asks again when it opens', (
      tester,
    ) async {
      final now = Reporting(directory: listing());
      final core = now.core;
      final taken = await core.reports().submit(
        report: const OperatorReport(
          target: OperatorReportTarget.community(
            communityId: hiking,
            messages: [said],
          ),
          reason: ReportReason.scam,
          forward: true,
        ),
      );
      await pumpPage(tester, core, _list);
      expect(find.text('还没有处理'), findsOneWidget);
      core.reportsApi.decide(taken.reportId, OperatorOutcome.actionTaken);
      await pumpPage(tester, core, _list);
      expect(find.text('采取了措施'), findsOneWidget);
      expect(find.text('还没有处理'), findsNothing);
    });

    testWidgets('gets the next page once the user comes near', (tester) async {
      final reports = MockReportsApi()
        ..pageSize = 20
        ..own.addAll([
          for (var i = 0; i < 45; i++)
            _report(id: 'r$i', subject: const HandedInSubject.chat()),
        ]);
      await pumpPage(tester, _core(reports), _list);
      expect(_row('r0'), findsOneWidget);
      expect(_row('r20'), findsNothing);
      await _scrollTo(tester, _row('r20'));
      expect(key('handedIn.end'), findsNothing);
      await _scrollTo(tester, _row('r44'));
      await _scrollTo(tester, key('handedIn.end'));
    });

    testWidgets('says why it cannot tell, and tries again', (tester) async {
      final reports = MockReportsApi()
        ..error = MockErrors.offline
        ..own.add(_report());
      await pumpPage(tester, _core(reports), _list);
      expect(find.byType(PageError), findsOneWidget);
      expect(_row('report'), findsNothing);
      reports.error = null;
      await tapOn(tester, key('page.retry'));
      expect(_row('report'), findsOneWidget);
    });

    testWidgets('keeps what is there when the next page does not come', (
      tester,
    ) async {
      final reports = MockReportsApi()
        ..pageSize = 12
        ..own.addAll([
          for (var i = 0; i < 15; i++)
            _report(id: 'r$i', subject: const HandedInSubject.chat()),
        ]);
      await pumpPage(tester, _core(reports), _list);
      reports.error = MockErrors.offline;
      await _scrollTo(tester, key('handedIn.retry'));
      expect(_row('r11'), findsOneWidget);
      reports.error = null;
      await tapOn(tester, key('handedIn.retry'));
      await _scrollTo(tester, _row('r14'));
      expect(key('handedIn.retry'), findsNothing);
    });

    testWidgets('sends the user to the operator of a server too old for it', (
      tester,
    ) async {
      final reports = MockReportsApi()
        ..tells = false
        ..own.add(_report());
      await pumpPage(tester, _core(reports), _list);
      expect(find.text('你的服务器还说不出处理的结果'), findsOneWidget);
      expect(find.textContaining('把举报编号告诉它的运营者'), findsOneWidget);
      expect(_row('report'), findsNothing);
    });
  });

  group('A report', () {
    /// Shows the page about [report] on [core].
    Future<void> open(
      WidgetTester tester,
      HandedInReport report, {
      UsirApp? core,
    }) => pumpPage(
      tester,
      core ?? Reporting().core,
      HandedInReportPage(report: report),
    );

    testWidgets('says what the operator decided and when', (tester) async {
      for (final (outcome, title, text) in [
        (null, '还没有处理', '$_here 的运营者还没有处理这份举报'),
        (
          OperatorOutcome.actionTaken,
          '采取了措施',
          '$_here 的运营者在 2026年7月1日 13:30 处理了这份举报。具体做了什么涉及别人',
        ),
        (
          OperatorOutcome.nothingWrong,
          '没有发现问题',
          '$_here 的运营者在 2026年7月1日 13:30 看过这份举报',
        ),
        (OperatorOutcome.other, '处理过了', '这个版本的 App 认不出结果'),
      ]) {
        await open(tester, _report(outcome: outcome));
        final card = tester.widget<NoticeCard>(_status);
        expect(card.title, title);
        expect(card.text, contains(text));
        // There is nothing to disagree with yet.
        expect(
          _disagree,
          outcome == null ? findsNothing : findsOneWidget,
          reason: title,
        );
      }
    });

    testWidgets('gives the number for asking the operator', (tester) async {
      final copied = watchClipboard(tester);
      await open(tester, _report(id: 'r_number'));
      await tapOn(tester, key('handedIn.number'));
      expect(copied, ['r_number']);
    });

    testWidgets('leads to the operator who can look at it again', (
      tester,
    ) async {
      await open(tester, _report(outcome: OperatorOutcome.nothingWrong));
      expect(
        tester.widget<NoticeCard>(_disagree).text,
        '把举报编号告诉 $_here 的运营者，请他们再看一次。那台服务器不是我们运营的。',
      );
      expect(key('handedIn.how'), findsNothing);

      await open(
        tester,
        _report(server: _official, outcome: OperatorOutcome.nothingWrong),
      );
      expect(
        tester.widget<NoticeCard>(_disagree).text,
        contains('写信告诉我们，附上举报编号'),
      );
      await tapOn(tester, key('handedIn.how'));
      expect(systemOf(tester).opened, [
        'https://${UsirConstants.websiteDomain}/appeals',
      ]);
    });

    testWidgets('says how to reach the operator', (tester) async {
      final core = Reporting().core;
      core.phone.servers[_here]!.update(contact: hereContact);
      // Whoever still waits for the decision may want to ask, too.
      for (final outcome in [null, OperatorOutcome.nothingWrong]) {
        await open(tester, _report(outcome: outcome), core: core);
        await _scrollTo(tester, find.text('help@usir.test'));
        expect(find.text('怎样找到 $_here 的运营者'), findsOneWidget);
      }
      await open(tester, _report(server: _official), core: core);
      await _scrollTo(tester, _subject);
      expect(find.byType(OperatorContactSection), findsNothing);
    });

    testWidgets('says that the others decide for themselves', (tester) async {
      await open(tester, _report());
      await _scrollTo(tester, key('handedIn.to.communityServer'));
      expect(find.textContaining('别的运营者各自处理'), findsOneWidget);

      await open(tester, _report(forwarded: false));
      await _scrollTo(tester, key('handedIn.to.ownServer'));
      expect(key('handedIn.to.communityServer'), findsNothing);
      expect(find.textContaining('别的运营者各自处理'), findsNothing);
    });

    testWidgets('leads to the community, and asks before another server', (
      tester,
    ) async {
      await open(tester, _report());
      SectionRow row() => tester.widget<SectionRow>(_subject);
      expect((row().title, row().subtitle), ('社群“周末爬山”', elsewhere));
      await tapOn(tester, _subject);
      expect(find.byType(CommunityPage), findsOneWidget);

      CommunityPreviewPage opened() => tester.widget<CommunityPreviewPage>(
        find.byType(CommunityPreviewPage),
      );
      for (final (server, asks) in [(elsewhere, true), (_here, false)]) {
        await open(
          tester,
          _report(
            subject: HandedInSubject.community(
              communityId: 'unknown',
              serverName: server,
            ),
          ),
        );
        expect((row().title, row().subtitle), ('$server 上的社群', null));
        await tapOn(tester, _subject);
        expect(opened().communityId, 'unknown');
        expect(opened().askFirst, asks, reason: server);
      }
    });

    testWidgets('leads to the private chat while it is there', (tester) async {
      final report = _report(subject: _chat);
      await open(tester, report, core: withBen());
      final row = tester.widget<SectionRow>(_subject);
      expect((row.title, row.subtitle), ('和“Ben”的私聊', benHere));
      await tapOn(tester, _subject);
      expect(
        tester.widget<PrivateChatPage>(find.byType(PrivateChatPage)).chatId,
        'chat',
      );

      final gone = chats.signedIn(MockChatsApi(userId: me));
      await open(tester, report, core: gone);
      final left = tester.widget<SectionRow>(_subject);
      expect((left.title, left.subtitle), ('一段私聊', '这台手机上已经没有了'));
      expect(left.onTap, isNull);
    });
  });

  group('The pages', () {
    test('come one after another, and none twice at a time', () async {
      final asked = <(String?, Completer<HandedInPage?>)>[];
      final reports = HandedInReports((cursor) {
        final answer = Completer<HandedInPage?>();
        asked.add((cursor, answer));
        return answer.future;
      });
      addTearDown(reports.dispose);
      final first = reports.more();
      await reports.more();
      expect(reports.loading, isTrue);
      asked.single.$2.complete(_page([_report(id: 'b')], 'after b'));
      await first;
      expect((reports.loading, reports.finished), (false, false));
      final second = reports.more();
      expect(asked.last.$1, 'after b');
      asked.last.$2.complete(_page([_report(id: 'a')]));
      await second;
      expect([for (final report in reports.items) report.reportId], ['b', 'a']);
      expect(reports.finished, isTrue);
      await reports.more();
      expect(asked, hasLength(2));
    });

    test('end with one that has nothing, whatever the server says', () async {
      var asked = 0;
      final reports = HandedInReports((_) async {
        asked++;
        return _page(const [], 'more');
      });
      addTearDown(reports.dispose);
      await reports.more();
      await reports.more();
      expect((asked, reports.finished, reports.tooOld), (1, true, false));
    });

    test('that come after the user left change nothing', () async {
      for (final answer in <Future<HandedInPage?> Function()>[
        () async => _page([_report()]),
        () async => throw MockErrors.offline,
      ]) {
        final wait = Completer<void>();
        final reports = HandedInReports((_) async {
          await wait.future;
          return answer();
        });
        final loading = reports.more();
        reports.dispose();
        wait.complete();
        await loading;
        expect(reports.items, isEmpty);
        expect(reports.error, isNull);
      }
    });
  });
}
