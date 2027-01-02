// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/core_api/mock/mock_reports.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/features/reports/report_page.dart';
import 'package:usir_app/features/reports/report_texts.dart';
import 'package:usir_app/features/reports/sent_report_page.dart';

import '../../support/read_aloud.dart';
import 'reports.dart';

/// [hiking] with nobody but its owner to run it.
Reporting _withoutAdmins(CommunityRole role) => Reporting(
  role: role,
  members: [
    for (final member in people(role))
      if (member.role != CommunityRole.admin) member,
  ],
);

void main() {
  setUpGoldens();

  Future<void> open(
    WidgetTester tester,
    Reporting now, [
    ReportSubject subject = ben,
  ]) => pumpPage(tester, now.core, now.page(subject));

  /// Goes on to the page that sends the report.
  Future<void> choose(
    WidgetTester tester, [
    ReportReason reason = ReportReason.scam,
  ]) => tapOn(tester, key('report.reason.${reason.name}'));

  /// The names of those with [role] who get the report, as the page shows
  /// them.
  String? names(WidgetTester tester, CommunityRole role) {
    final row = key('report.to.${role.name}');
    return row.evaluate().isEmpty
        ? null
        : tester.widget<SectionRow>(row).subtitle;
  }

  pageGolden(
    'report_member',
    core: () => Reporting().core,
    page: () => Reporting().page(ben),
  );
  pageGolden(
    'report_message',
    core: () => Reporting().core,
    page: () {
      final now = Reporting();
      return now.page(now.about(said));
    },
  );
  pageGolden(
    'report_send',
    core: () => Reporting().core,
    page: () {
      final now = Reporting();
      return now.page(now.about(said));
    },
    act: (tester) async {
      await choose(tester);
      await typeInto(tester, key('report.comment'), '我问能不能当面交，他说只收预付款。');
    },
  );
  pageGolden(
    'report_failed',
    core: () {
      final now = Reporting();
      for (var i = 0; i < MockCommunityReports.perDay; i++) {
        now.sent();
      }
      return now.core;
    },
    page: () => Reporting().page(ben),
    act: (tester) async {
      await choose(tester, ReportReason.harassment);
      await tapOn(tester, key('report.send'));
    },
  );
  // Whoever runs the community alone can do something about it themselves.
  // The others can only keep away from the owner.
  pageGolden(
    'report_nobody_owner',
    core: () => _withoutAdmins(CommunityRole.owner).core,
    page: () {
      final now = _withoutAdmins(CommunityRole.owner);
      return now.page(now.about(said));
    },
  );
  pageGolden(
    'report_nobody',
    core: () => _withoutAdmins(CommunityRole.member).core,
    page: () =>
        _withoutAdmins(CommunityRole.member)
            .page(const ReportedMember(handle: 'ada', name: 'Ada')),
  );

  testWidgets('goes out with the reason and what the user adds', (
    tester,
  ) async {
    final now = Reporting();
    await open(tester, now);
    expect(find.text('举报“小本”'), findsOneWidget);
    await choose(tester);
    expect(find.text('诈骗'), findsOneWidget);
    await typeInto(tester, key('report.comment'), '  先收了我的定金。\n');
    expect(now.reports.sent, isEmpty);

    await tapOn(tester, key('report.send'));
    final report = now.reports.sent.single;
    expect(report.reason, ReportReason.scam);
    expect(report.comment, '先收了我的定金。');
    expect(report.reported!.handle, 'ben');
    expect(report.message, isNull);
    // How far it is shows in place of the pages that sent it.
    expect(
      tester.widget<SentReportPage>(find.byType(SentReportPage)).reportId,
      report.reportId,
    );
    expect(find.text('已经发出'), findsOneWidget);
    await goBack(tester);
    expect(belowPage, findsOneWidget);
  });

  testWidgets('goes out below what the user opens meanwhile', (tester) async {
    final now = Reporting();
    final answer = now.community.answer = Completer<void>();
    await open(tester, now);
    await choose(tester);
    await tapOn(tester, key('report.send'));
    await goOnMeanwhile(tester, answer);
    expect(now.reports.sent, hasLength(1));
    expect(find.byType(SentReportPage), findsOneWidget);
    await goBack(tester);
    expect(belowPage, findsOneWidget);
  });

  testWidgets('needs a reason, but nothing in the user’s own words', (
    tester,
  ) async {
    for (final reason in ReportReason.values) {
      final now = Reporting();
      await open(tester, now);
      await choose(tester, reason);
      // Only white space is as good as nothing.
      await typeInto(tester, key('report.comment'), ' \n ');
      await tapOn(tester, key('report.send'));
      expect(now.reports.sent.single.reason, reason);
      expect(now.reports.sent.single.comment, isNull);
    }
  });

  testWidgets('names the message, and shows the user which one it is', (
    tester,
  ) async {
    final now = Reporting();
    await open(tester, now, now.about(said));
    expect(find.text('举报这条消息'), findsOneWidget);
    expect(find.text('小本'), findsOneWidget);
    expect(find.textContaining('低价出全套登山装备'), findsOneWidget);
    await choose(tester);
    expect(find.textContaining('不带消息的内容'), findsOneWidget);
    await tapOn(tester, key('report.send'));
    expect(now.reports.sent.single.message, said);
    expect(now.reports.sent.single.reported!.handle, 'ben');
  });

  testWidgets('is about a file as well', (tester) async {
    final now = Reporting();
    await open(tester, now, now.about(uploaded));
    expect(find.text('举报这个文件'), findsOneWidget);
    expect(find.textContaining('内部名单.xlsx'), findsOneWidget);
    await choose(tester);
    await tapOn(tester, key('report.send'));
    expect(now.reports.sent.single.message, uploaded);
  });

  testWidgets('names nobody for a message that nobody vouches for', (
    tester,
  ) async {
    final now = Reporting();
    await open(tester, now, now.about(unvouched));
    expect(find.text('小本'), findsNothing);
    await choose(tester);
    await tapOn(tester, key('report.send'));
    expect(now.reports.sent.single.message, unvouched);
    expect(now.reports.sent.single.reported, isNull);
  });

  testWidgets('goes to the owner and the admins, except whom it is about', (
    tester,
  ) async {
    for (final (role, about, owner, admins) in [
      (CommunityRole.member, 'ben', 'Ada', 'Cleo'),
      (CommunityRole.member, 'cleo', 'Ada', null),
      (CommunityRole.member, 'ada', null, 'Cleo'),
      (CommunityRole.admin, 'ben', 'Ada', 'Cleo'),
      (CommunityRole.owner, 'ben', null, 'Ada、Cleo'),
      (CommunityRole.owner, 'cleo', null, 'Ada'),
    ]) {
      final now = Reporting(role: role);
      await open(tester, now, ReportedMember(handle: about));
      await choose(tester);
      final reason = '${role.name} reports $about';
      expect(names(tester, CommunityRole.owner), owner, reason: reason);
      expect(names(tester, CommunityRole.admin), admins, reason: reason);
    }
  });

  testWidgets('says that whoever gets it learns who the user is', (
    tester,
  ) async {
    await open(tester, Reporting());
    await choose(tester);
    expect(find.textContaining('他们看得到是你举报的'), findsOneWidget);
    expect(find.textContaining('被举报的人不会收到'), findsOneWidget);
    // Nothing about a message where there is none.
    expect(find.textContaining('不带消息的内容'), findsNothing);
  });

  testWidgets('offers no reasons where nobody would get it', (tester) async {
    for (final (role, about, text) in [
      (CommunityRole.member, 'ada', '你可以拉黑对方，或者退出这个社群。'),
      (CommunityRole.owner, 'ben', '在成员资料里能禁言、移出和拉黑。'),
    ]) {
      final now = _withoutAdmins(role);
      await open(tester, now, ReportedMember(handle: about));
      expect(find.text('没有人能收到这份举报'), findsOneWidget);
      expect(find.textContaining(text), findsOneWidget);
      expect(keyStarting('report.reason.'), findsNothing);
    }
  });

  testWidgets('keeps what the user wrote when it does not go out', (
    tester,
  ) async {
    final now = Reporting();
    await open(tester, now);
    await choose(tester);
    await typeInto(tester, key('report.comment'), '先收了我的定金。');
    now.communities.openError = offline;
    await tapOn(tester, key('report.send'));
    expect(find.byType(ErrorNotice), findsOneWidget);
    expect(find.text('先收了我的定金。'), findsOneWidget);
    // The error is of the last try, not of what the user writes now.
    await typeInto(tester, key('report.comment'), '先收了我的定金，不退。');
    expect(find.byType(ErrorNotice), findsNothing);
    now.communities.openError = null;
    await tapOn(tester, key('report.send'));
    expect(now.reports.sent.single.comment, '先收了我的定金，不退。');
    expect(find.byType(SentReportPage), findsOneWidget);
  });

  testWidgets('says what is in the way', (tester) async {
    for (final (happens, text) in <(void Function(Reporting now), String)>[
      (
        (now) {
          for (var i = 0; i < MockCommunityReports.perDay; i++) {
            now.sent();
          }
        },
        '你一天里在这个社群举报了太多次',
      ),
      (
        (now) => now.community
          ..memberLeft('ada')
          ..memberLeft('cleo'),
        '没有人能收到这份举报',
      ),
      (
        (now) =>
            now.community.out(const CommunityState.removed(byOperator: false)),
        '你可能已经不在这个社群里',
      ),
    ]) {
      final now = Reporting();
      await open(tester, now);
      await choose(tester);
      happens(now);
      final before = now.reports.sent.length;
      await tapOn(tester, key('report.send'));
      expect(find.textContaining(text), findsOneWidget);
      expect(now.reports.sent, hasLength(before));
    }
  });

  testWidgets('has room for 1000 characters', (tester) async {
    final now = Reporting();
    await open(tester, now);
    await choose(tester);
    final most = '字' * maxReportComment;
    await typeInto(tester, key('report.comment'), '$most多');
    expect(find.text('最多 1,000 个字'), findsOneWidget);
    expect(canTap(tester, key('report.send')), isFalse);
    // The white space around it does not go out.
    await typeInto(tester, key('report.comment'), ' $most ');
    expect(find.text('最多 1,000 个字'), findsNothing);
    await tapOn(tester, key('report.send'));
    expect(now.reports.sent.single.comment, most);
  });

  testWidgets('says when whom or what it is about is gone, and looks again', (
    tester,
  ) async {
    final now = Reporting();
    final about = now.about(said);
    now.community.channels['general'] = MockConversation('room-general');
    await open(tester, now, about);
    expect(find.textContaining('找不到被举报的人或消息了'), findsOneWidget);
    expect(keyStarting('report.reason.'), findsNothing);
    now.community.channels['general'] = now.general;
    await tapOn(tester, key('page.retry'));
    expect(key('report.reason.scam'), findsOneWidget);
  });

  testWidgets('goes back to the reasons, with nothing sent and nothing lost', (
    tester,
  ) async {
    final now = Reporting();
    await open(tester, now);
    await choose(tester);
    await typeInto(tester, key('report.comment'), '先收了我的定金。');
    await goBack(tester);
    expect(keyStarting('report.reason.'), findsNWidgets(10));
    expect(now.reports.sent, isEmpty);
    await choose(tester, ReportReason.hate);
    expect(find.text('仇恨、歧视'), findsOneWidget);
    await tapOn(tester, key('report.send'));
    expect(now.reports.sent.single.reason, ReportReason.hate);
    expect(now.reports.sent.single.comment, '先收了我的定金。');
  });

  testWidgets('reads who gets it before the way to send it', (tester) async {
    final semantics = tester.ensureSemantics();
    final now = Reporting();
    await open(tester, now, now.about(said));
    // The message is one piece: who wrote it, and what.
    expect(readAloud(tester), contains('小本\n低价出全套登山装备，先付款再发货，加我私聊。'));
    await choose(tester);
    final read = readAloud(tester);
    final send = read.indexOf('提交举报');
    for (final part in [
      '他们看得到是你举报的。被举报的人不会收到。',
      '群主\nAda',
      '管理员\nCleo',
      '原因\n诈骗',
    ]) {
      expect(read.indexOf(part), inInclusiveRange(0, send), reason: part);
    }
    semantics.dispose();
  });
}
