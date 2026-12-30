// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/account/operator_contact.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/features/communities/community_page.dart';
import 'package:usir_app/features/communities/profile_page.dart';
import 'package:usir_app/features/community_admin/closing_page.dart';
import 'package:usir_app/features/community_admin/manage_page.dart';
import 'package:usir_app/generated/usir_constants.g.dart';

import '../../support/fake_system.dart';
import 'people.dart';

const _page = ClosingPage(communityId: hiking);
const _official = UsirConstants.officialServerName;

/// What an operator may write, with a line break.
const _words = '群里有三个人冒充客服收押金，提醒以后还在发。\n想申诉的话，说明你会怎样处理他们。';

/// [hiking] on [server], for the user as its [role], while the operator of
/// that server closes it and says why.
TestCommunities _closing({
  String server = _official,
  CommunityRole role = CommunityRole.owner,
  ReportReason? reason,
  String? message,
}) {
  final communities = TestCommunities(
    views: [managed(server: server, role: role)],
    members: [memberIn('me', '小满', role: role)],
  );
  communities.inside.close(
    dissolvesAtMs: dissolution,
    reason: reason,
    message: message,
  );
  return communities;
}

final _why = key('closing.why');
final _appeal = key('closing.appeal');
final _said = key('why.words');

/// The row with [title], and what it says.
Finder _row(String title, String text) => find.byWidgetPredicate(
  (widget) =>
      widget is SectionRow && widget.title == title && widget.subtitle == text,
);

void main() {
  setUpGoldens();

  pageGolden(
    'closing',
    size: Size(phone.width, 900),
    page: () => _page,
    core: () => signedIn(_closing(reason: ReportReason.scam, message: _words)),
  );
  pageGolden(
    'closing_own_server',
    page: () => _page,
    core: () => signedIn(_closing(server: elsewhere)),
  );
  pageGolden(
    'closing_over',
    page: () => _page,
    core: () => signedIn(_closing()..inside.close(dissolvesAtMs: null)),
  );

  testWidgets('says since when, which rule, and what the operator wrote', (
    tester,
  ) async {
    await pumpPage(
      tester,
      signedIn(_closing(reason: ReportReason.scam, message: _words)),
      _page,
    );
    expect(find.textContaining('2026年7月8日 14:30 解散'), findsOneWidget);
    expect(_row('开始关闭的时间', '2026年7月1日 14:30'), findsOneWidget);
    expect(_row('理由', '诈骗'), findsOneWidget);
    // Their words are by themselves, below a title that says whose they are,
    // and nothing in them can be tapped.
    final note = find.descendant(of: _said, matching: find.byType(NoticeCard));
    final card = tester.widget<NoticeCard>(note);
    expect(card.title, '运营者写给你的话');
    expect(card.text, _words);
    expect(card.actions, isEmpty);
    await tester.tap(find.text(_words));
    await settle(tester);
    expect(systemOf(tester).opened, isEmpty);
    // Before them the app says in its own what no operator needs.
    final needs = find.byType(OperatorNeeds);
    expect(find.descendant(of: note, matching: needs), findsNothing);
    expect(
      tester.getBottomLeft(needs).dy,
      lessThan(tester.getTopLeft(note).dy),
    );
  });

  testWidgets('says that there is no reason only when there are no words', (
    tester,
  ) async {
    final asksThem = find.text('运营者没有写明，可以去问。');
    await pumpPage(tester, signedIn(_closing(message: _words)), _page);
    expect(find.text('理由'), findsNothing);
    expect(_said, findsOneWidget);

    await pumpPage(tester, signedIn(_closing()), _page);
    expect(_row('开始关闭的时间', '2026年7月1日 14:30'), findsOneWidget);
    expect(asksThem, findsOneWidget);
    expect(_said, findsNothing);

    // Nor does a server say that is too old for that.
    final old = _closing(reason: ReportReason.scam, message: _words);
    old.inside.tellsWhyItCloses = false;
    await pumpPage(tester, signedIn(old), _page);
    expect(asksThem, findsOneWidget);
    expect(find.text('开始关闭的时间'), findsNothing);
    expect(_said, findsNothing);
    expect(_appeal, findsOneWidget);
  });

  testWidgets('says how to appeal to the official server', (tester) async {
    await pumpPage(tester, signedIn(_closing()), _page);
    await tester.scrollUntilVisible(key('closing.how'), 100);
    final card = tester.widget<NoticeCard>(_appeal);
    expect(card.text, contains('请在 2026年7月8日 14:30 以前写信来申诉'));
    expect(card.text, contains('不要自己解散社群'));
    await tapOn(tester, key('closing.how'));
    expect(systemOf(tester).opened, [
      'https://${UsirConstants.websiteDomain}/appeals',
    ]);
  });

  testWidgets('sends the owner to the operator of another server', (
    tester,
  ) async {
    await pumpPage(tester, signedIn(_closing(server: elsewhere)), _page);
    await tester.scrollUntilVisible(_appeal, 100);
    final card = tester.widget<NoticeCard>(_appeal);
    expect(card.text, contains('这台服务器不是我们运营的'));
    expect(card.text, contains('请在 2026年7月8日 14:30 以前直接找它的运营者'));
    expect(card.text, contains('不要自己解散社群'));
    expect(key('closing.how'), findsNothing);
  });

  testWidgets('says how to reach the operator of their server', (tester) async {
    for (final words in [null, _words]) {
      final core = signedIn(_closing(server: here, message: words));
      core.phone.servers[here]!.update(contact: hereContact);
      await pumpPage(tester, core, _page);
      await tester.scrollUntilVisible(find.text('help@usir.test'), 100);
      expect(find.text('怎样找到 $here 的运营者'), findsOneWidget);
      // What no operator needs stands there once, wherever that is.
      final needs = find.textContaining('运营者用不着', skipOffstage: false);
      expect(needs, findsOneWidget, reason: '$words');
    }

    // That of the official one is on the website, and the phone asks no
    // other server.
    for (final server in [_official, elsewhere]) {
      await pumpPage(tester, signedIn(_closing(server: server)), _page);
      await tester.scrollUntilVisible(_appeal, 100);
      expect(find.byType(OperatorContactSection), findsNothing, reason: server);
    }
  });

  testWidgets('opens from everywhere that says so, for the owner alone', (
    tester,
  ) async {
    for (final (role, page) in [
      (CommunityRole.owner, const CommunityProfilePage(communityId: hiking)),
      (CommunityRole.owner, const ManagePage(communityId: hiking)),
      (CommunityRole.owner, const CommunityPage(communityId: hiking)),
      (CommunityRole.admin, const CommunityProfilePage(communityId: hiking)),
      (CommunityRole.admin, const ManagePage(communityId: hiking)),
      (CommunityRole.admin, const CommunityPage(communityId: hiking)),
      (CommunityRole.member, const CommunityProfilePage(communityId: hiking)),
      (CommunityRole.member, const CommunityPage(communityId: hiking)),
    ]) {
      final reason = '$role, $page';
      await pumpPage(
        tester,
        signedIn(_closing(role: role, reason: ReportReason.scam)),
        page,
      );
      expect(find.textContaining('正在关闭'), findsWidgets, reason: reason);
      final entry = page is CommunityPage ? key('channels.closing') : _why;
      if (role != CommunityRole.owner && page is! CommunityPage) {
        expect(entry, findsNothing, reason: reason);
        continue;
      }
      await tapOn(tester, entry);
      expect(
        find.byType(ClosingPage),
        role == CommunityRole.owner ? findsOneWidget : findsNothing,
        reason: reason,
      );
    }
  });

  testWidgets('tells an owner whose account is suspended as well', (
    tester,
  ) async {
    await pumpPage(
      tester,
      signedIn(
        _closing(reason: ReportReason.scam, message: _words),
        phase: SessionPhase.readOnly,
      ),
      const CommunityProfilePage(communityId: hiking),
    );
    await tapOn(tester, _why);
    expect(_row('理由', '诈骗'), findsOneWidget);
    expect(_said, findsOneWidget);
  });

  testWidgets('has nothing for anybody else', (tester) async {
    final communities = _closing(role: CommunityRole.admin);
    await pumpPage(tester, signedIn(communities), _page);
    expect(find.text('你现在不能管理这个社群'), findsOneWidget);
    expect(_appeal, findsNothing);
    expect(communities.inside.closingAsked, 0);
  });

  testWidgets('asks the server once, and again when that fails', (
    tester,
  ) async {
    final communities = _closing(reason: ReportReason.scam);
    final community = communities.inside
      ..closingWaits = Completer()
      ..closingError = offline;
    await pumpPage(tester, signedIn(communities), _page);
    expect(find.text('正在问服务器为什么'), findsOneWidget);
    // How to appeal does not depend on the answer.
    expect(_appeal, findsOneWidget);

    community.closingWaits!.complete();
    await settle(tester);
    expect(find.text('正在问服务器为什么'), findsNothing);
    expect(find.textContaining('连不上服务器'), findsOneWidget);
    expect(find.text('理由'), findsNothing);
    expect(_appeal, findsOneWidget);

    community.closingError = null;
    await tapOn(tester, key('why.retry'));
    expect(find.textContaining('连不上服务器'), findsNothing);
    expect(_row('理由', '诈骗'), findsOneWidget);

    // Whatever else changes in the community meanwhile.
    community.current = MockCommunity.copyView(community.current, unread: 3);
    await settle(tester);
    expect(community.closingAsked, 2);
  });

  testWidgets('is over once the operator takes it back', (tester) async {
    final communities = _closing(reason: ReportReason.scam);
    await pumpPage(
      tester,
      signedIn(communities),
      const ManagePage(communityId: hiking),
    );
    await tapOn(tester, _why);
    communities.inside.close(dissolvesAtMs: null);
    await settle(tester);
    expect(find.text('不再关闭了'), findsOneWidget);
    expect(find.text('理由'), findsNothing);
    expect(_appeal, findsNothing);

    // The next time it may be for another reason.
    communities.inside.close(
      dissolvesAtMs: before(-const Duration(days: 9)),
      reason: ReportReason.spam,
    );
    await settle(tester);
    expect(find.text('不再关闭了'), findsNothing);
    expect(_row('理由', '垃圾广告、刷屏'), findsOneWidget);
    expect(find.textContaining('2026年7月10日 14:30 解散'), findsOneWidget);
  });

  testWidgets('closes to what is left once the community is gone', (
    tester,
  ) async {
    final communities = _closing(reason: ReportReason.scam);
    await pumpPage(tester, signedIn(communities), _page);
    communities.inside.out(CommunityState.dissolved(atMs: dissolution));
    await settle(tester);
    expect(find.text('社群已经解散'), findsOneWidget);
    expect(_appeal, findsNothing);
  });
}
