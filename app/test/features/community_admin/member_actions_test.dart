// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'dart:async';

import 'package:clock/clock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/features/communities/member_page.dart';
import 'package:usir_app/features/community_admin/reason_page.dart';

import 'people.dart';

/// [hiking] with one member of every kind, for the user as [viewer].
TestCommunities _communities({CommunityRole viewer = CommunityRole.owner}) =>
    TestCommunities(
      views: [managed(role: viewer)],
      members: [
        memberIn('ada', 'Ada', role: CommunityRole.owner, viewer: viewer),
        memberIn('ben', '小本', role: CommunityRole.admin, viewer: viewer),
        memberIn('cleo', 'Cleo', viewer: viewer),
        memberIn('mute', '小静', viewer: viewer, muted: const Duration(hours: 3)),
        memberIn('dora', '朵拉', viewer: viewer, invited: true),
        memberIn('me', '小满', role: viewer, viewer: viewer),
      ],
    );

MemberPage _page(String handle) =>
    MemberPage(communityId: hiking, memberId: handle);

/// What the list says of the member [handle]; null once they are out.
MemberEntry? _member(TestCommunities communities, String handle) => communities
    .inside
    .memberList
    .where((member) => member.handle == handle)
    .firstOrNull;

/// The rows for the owner and the admins, from above.
List<String> _offered(WidgetTester tester) => [
  for (final widget in tester.widgetList(keyStarting('member.')))
    (widget.key! as ValueKey<String>).value.substring('member.'.length),
].where((row) => !{'chat', 'verify', 'report', 'block'}.contains(row)).toList();

const _unconfirmed = '它还没有确认';

void main() {
  setUpGoldens();

  pageGolden(
    'member_admin',
    page: () => _page('ben'),
    core: () => signedIn(_communities()),
  );
  pageGolden(
    'member_mute',
    page: () => _page('cleo'),
    core: () => signedIn(_communities()),
    act: (tester) => tapOn(tester, key('member.mute')),
  );
  pageGolden(
    'member_unconfirmed',
    page: () => _page('mute'),
    core: () {
      final communities = _communities(viewer: CommunityRole.admin);
      communities.inside.confirmsChanges = false;
      return signedIn(communities);
    },
    act: (tester) => tapOn(tester, key('member.unmute')),
    ends: true,
    size: const Size(360, 900),
  );
  pageGolden(
    'member_remove',
    page: () => _page('cleo'),
    core: () => signedIn(_communities()),
    act: (tester) async {
      await tapOn(tester, key('member.remove'));
      await tapOn(tester, key('reason.further'));
    },
  );

  testWidgets('offers what the user may do, and nothing against the others who '
      'manage', (tester) async {
    for (final (viewer, member, rows) in [
      (CommunityRole.owner, 'ben', ['revokeAdmin', 'remove']),
      (CommunityRole.owner, 'cleo', ['mute', 'makeAdmin', 'remove']),
      (CommunityRole.owner, 'mute', ['unmute', 'mute', 'makeAdmin', 'remove']),
      (CommunityRole.owner, 'dora', ['takeBack']),
      (CommunityRole.owner, 'me', <String>[]),
      (CommunityRole.admin, 'ada', <String>[]),
      (CommunityRole.admin, 'ben', <String>[]),
      (CommunityRole.admin, 'cleo', ['mute', 'remove']),
      (CommunityRole.admin, 'mute', ['unmute', 'mute', 'remove']),
      (CommunityRole.admin, 'dora', ['takeBack']),
      for (final member in ['ada', 'ben', 'cleo', 'mute', 'dora'])
        (CommunityRole.member, member, <String>[]),
    ]) {
      await pumpPage(
        tester,
        signedIn(_communities(viewer: viewer)),
        _page(member),
      );
      expect(_offered(tester), rows, reason: '${viewer.name} on $member');
    }
  });

  testWidgets('mutes a member for as long as the user chooses', (tester) async {
    final communities = _communities();
    await pumpPage(tester, signedIn(communities), _page('cleo'));
    await tapOn(tester, key('member.mute'));
    // The sheet goes away without a choice.
    await tester.tapAt(const Offset(10, 10));
    await settle(tester);
    expect(_member(communities, 'cleo')!.mutedUntilMs, isNull);

    await withClock(Clock.fixed(pictureTime), () async {
      await tapOn(tester, key('member.mute'));
      expect(find.textContaining('禁言“Cleo”多久？'), findsOneWidget);
      await tapOn(tester, find.text('12 小时'));
    });
    expect(
      _member(communities, 'cleo')!.mutedUntilMs,
      before(const Duration(hours: -12)),
    );
    expect(find.text('禁言到 2026年7月2日 02:30'), findsWidgets);
  });

  testWidgets('ends a mute early, or changes how long it is', (tester) async {
    final communities = _communities(viewer: CommunityRole.admin);
    await pumpPage(tester, signedIn(communities), _page('mute'));
    await withClock(Clock.fixed(pictureTime), () async {
      await tapOn(tester, find.text('改禁言的时间'));
      await tapOn(tester, find.text('7 天'));
      expect(
        _member(communities, 'mute')!.mutedUntilMs,
        before(const Duration(days: -7)),
      );
      await tapOn(tester, key('member.unmute'));
    });
    expect(_member(communities, 'mute')!.mutedUntilMs, isNull);
    expect(find.text('已经解除禁言'), findsOneWidget);
    expect(_offered(tester), ['mute', 'remove']);
  });

  testWidgets('says what was done when the list knows it before', (
    tester,
  ) async {
    final communities = _communities(viewer: CommunityRole.admin);
    await pumpPage(tester, signedIn(communities), _page('mute'));
    final answer = communities.inside.answer = Completer<void>();
    await withClock(Clock.fixed(pictureTime), () async {
      await tapOn(tester, key('member.unmute'));
    });
    expect(key('member.unmute'), findsNothing);
    expect(find.text('已经解除禁言'), findsNothing);
    answer.complete();
    await settle(tester);
    expect(find.text('已经解除禁言'), findsOneWidget);
  });

  testWidgets('makes an admin and takes the role away, each after a question', (
    tester,
  ) async {
    final communities = _communities();
    CommunityRole role() => _member(communities, 'cleo')!.role;
    await pumpPage(tester, signedIn(communities), _page('cleo'));
    await tapOn(tester, key('member.makeAdmin'));
    expect(find.text('让“Cleo”当管理员？'), findsOneWidget);
    await tapOn(tester, refuse);
    expect(role(), CommunityRole.member);
    await tapOn(tester, key('member.makeAdmin'));
    await tapOn(tester, agree);
    expect(role(), CommunityRole.admin);
    expect(find.text('“Cleo”现在是管理员'), findsOneWidget);
    expect(_offered(tester), ['revokeAdmin', 'remove']);

    await tapOn(tester, key('member.revokeAdmin'));
    await tapOn(tester, refuse);
    expect(role(), CommunityRole.admin);
    await tapOn(tester, key('member.revokeAdmin'));
    await tapOn(tester, agree);
    expect(role(), CommunityRole.member);
    expect(find.text('“Cleo”现在是普通成员'), findsOneWidget);
  });

  testWidgets('removes a member, with a reason or without', (tester) async {
    for (final reason in [null, '连续三个月没有参加活动。']) {
      final communities = _communities();
      await pumpPage(tester, signedIn(communities), _page('cleo'));
      await tapOn(tester, key('member.remove'));
      expect(find.text('把“Cleo”移出社群'), findsOneWidget);
      if (reason != null) {
        await typeInto(tester, key('reason.field'), ' $reason ');
      }
      await tapOn(tester, key('reason.send'));
      expect(communities.inside.removed, [('@ucleo:usir.test', reason)]);
      expect(_member(communities, 'cleo'), isNull);
      expect(communities.inside.bannedList, isEmpty);
      // Nothing is left to do on the page about them.
      expect(belowPage, findsOneWidget);
      expect(find.text('“Cleo”已经移出社群'), findsOneWidget);
    }
  });

  testWidgets('bans with the removal once the user ticks that', (tester) async {
    final communities = _communities(viewer: CommunityRole.admin);
    await pumpPage(tester, signedIn(communities), _page('cleo'));
    await tapOn(tester, key('member.remove'));
    await tapOn(tester, key('reason.further'));
    await tapOn(tester, key('reason.further'));
    expect(find.text('移出'), findsOneWidget);
    await tapOn(tester, key('reason.further'));
    expect(find.text('移出并拉黑'), findsOneWidget);
    await typeInto(tester, key('reason.field'), '反复发布广告。');
    await tapOn(tester, key('reason.send'));
    final banned = communities.inside.bannedList.single;
    expect(banned.userId, '@ucleo:usir.test');
    expect(banned.reason, '反复发布广告。');
    expect(communities.inside.removed, isEmpty);
    expect(_member(communities, 'cleo'), isNull);
    expect(belowPage, findsOneWidget);
    expect(find.text('“Cleo”已经移出并拉黑'), findsOneWidget);
  });

  testWidgets('takes back an invitation that is not accepted yet', (
    tester,
  ) async {
    final communities = _communities(viewer: CommunityRole.admin);
    await pumpPage(tester, signedIn(communities), _page('dora'));
    await tapOn(tester, key('member.takeBack'));
    expect(find.text('收回给“朵拉”的邀请？'), findsOneWidget);
    await tapOn(tester, refuse);
    expect(_member(communities, 'dora'), isNotNull);

    communities.inside.changeError = offline;
    await tapOn(tester, key('member.takeBack'));
    await tapOn(tester, agree);
    expect(find.textContaining('连不上服务器'), findsOneWidget);

    communities.inside.changeError = null;
    await tapOn(tester, key('member.takeBack'));
    await tapOn(tester, agree);
    expect(_member(communities, 'dora'), isNull);
    expect(belowPage, findsOneWidget);
    expect(find.text('邀请已经收回'), findsOneWidget);
  });

  testWidgets('says why something did not work', (tester) async {
    for (final (error, text) in [
      (offline, '连不上服务器'),
      (MockCommunityErrors.forbidden, '也可能权限变了'),
      (MockErrors.notFound, '对方已经不在这个社群里了'),
      (MockCommunityErrors.overLimit('muted_members', 200), '已经有 200 个'),
      (MockCommunityErrors.limitExceeded, '到了服务器的上限'),
      (_invalidMuteTarget, '对方现在是群主或管理员'),
      (MockCommunityErrors.unsupportedChange, '服务器不允许这样改'),
      (_invalidState, '服务器没有接受这项改动'),
    ]) {
      final communities = _communities();
      communities.inside.changeError = error;
      await pumpPage(tester, signedIn(communities), _page('cleo'));
      await tapOn(tester, key('member.mute'));
      await tapOn(tester, find.text('10 分钟'));
      expect(find.textContaining(text), findsOneWidget, reason: error.code);
      expect(_member(communities, 'cleo')!.mutedUntilMs, isNull);
    }
  });

  testWidgets('keeps the reason when the removal did not work', (tester) async {
    final communities = _communities();
    communities.inside.changeError = offline;
    await pumpPage(tester, signedIn(communities), _page('cleo'));
    await tapOn(tester, key('member.remove'));
    await typeInto(tester, key('reason.field'), '路上不等人');
    await tapOn(tester, key('reason.send'));
    expect(find.byType(ReasonPage), findsOneWidget);
    expect(find.text('路上不等人'), findsOneWidget);
    expect(find.textContaining('连不上服务器'), findsOneWidget);

    // They left meanwhile.
    communities.inside
      ..changeError = null
      ..memberLeft('cleo');
    await tapOn(tester, key('reason.send'));
    expect(find.text('对方已经不在这个社群里了。'), findsOneWidget);
    await goBack(tester);
    expect(find.text('已经不在这个社群里'), findsOneWidget);
  });

  testWidgets('says that the server has still to confirm it, until it does', (
    tester,
  ) async {
    final communities = _communities();
    communities.inside.confirmsChanges = false;
    await pumpPage(tester, signedIn(communities), _page('cleo'));
    await tapOn(tester, key('member.makeAdmin'));
    await tapOn(tester, agree);
    expect(find.textContaining(_unconfirmed), findsOneWidget);
    // It is not so yet, and the user can ask again.
    expect(_offered(tester), contains('makeAdmin'));
    communities.inside.applyUnconfirmed();
    await settle(tester);
    expect(find.textContaining(_unconfirmed), findsNothing);
    expect(_offered(tester), contains('revokeAdmin'));
  });

  testWidgets('says that the server rejected it after all', (tester) async {
    final communities = _communities();
    communities.inside.confirmsChanges = false;
    await pumpPage(tester, signedIn(communities), _page('cleo'));
    await tapOn(tester, key('member.mute'));
    await tapOn(tester, find.text('1 天'));
    expect(find.textContaining(_unconfirmed), findsOneWidget);
    communities.inside.rejectUnconfirmed(RejectReason.limitExceeded);
    await settle(tester);
    expect(find.textContaining(_unconfirmed), findsNothing);
    expect(find.text('有一项禁言的改动没有生效'), findsOneWidget);
    expect(find.text('超过了服务器的上限。'), findsOneWidget);
    // It can have been about somebody else.
    await pumpPage(tester, signedIn(communities), _page('mute'));
    expect(find.text('有一项禁言的改动没有生效'), findsNothing);
  });

  testWidgets('changes nothing while the account is read only', (tester) async {
    await pumpPage(
      tester,
      signedIn(_communities(), phase: SessionPhase.readOnly),
      _page('cleo'),
    );
    for (final row in ['mute', 'makeAdmin', 'remove']) {
      await tapOn(tester, key('member.$row'));
    }
    expect(agree, findsNothing);
    expect(find.text('10 分钟'), findsNothing);
    expect(find.byType(ReasonPage), findsNothing);
  });
}

const _invalidMuteTarget = UsirError(
  kind: ErrorKind.forbidden,
  code: 'USIR_COMMUNITY_INVALID_MUTE_TARGET',
  message: 'mock error for tests',
);
const _invalidState = UsirError(
  kind: ErrorKind.forbidden,
  code: 'USIR_COMMUNITY_INVALID_STATE',
  message: 'mock error for tests',
);
