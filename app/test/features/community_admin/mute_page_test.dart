// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:clock/clock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/communities/member_page.dart';
import 'package:usir_app/features/community_admin/mute_page.dart';

import 'people.dart';

const _page = MutePage(communityId: hiking);

/// [hiking] with two members who are muted, one whose mute is over, and one
/// who never was.
TestCommunities _communities({
  CommunityRole role = CommunityRole.admin,
  bool muted = true,
}) => TestCommunities(
  views: [managed(role: role)],
  members: [
    memberIn('ada', 'Ada', role: CommunityRole.owner, viewer: role),
    memberIn('me', '小满', role: role, viewer: role),
    if (muted) ...[
      memberIn('cleo', 'Cleo', viewer: role, muted: const Duration(hours: 3)),
      memberIn('mute', '小静', viewer: role, muted: const Duration(days: 7)),
    ],
    memberIn('over', '阿周', viewer: role, muted: -const Duration(hours: 1)),
    memberIn('noor', 'Noor', viewer: role),
  ],
);

bool _isOn(WidgetTester tester) =>
    tester.widget<SwitchRow>(find.byType(SwitchRow)).value;

void main() {
  setUpGoldens();

  pageGolden(
    'mute',
    page: () => _page,
    core: () => signedIn(_communities()),
    act: (tester) => tapOn(tester, key('mute.all')),
  );
  pageGolden(
    'mute_unconfirmed',
    page: () => _page,
    core: () {
      final communities = _communities(muted: false);
      communities.inside.confirmsChanges = false;
      return signedIn(communities);
    },
    act: (tester) => tapOn(tester, key('mute.all')),
  );
  pageGolden(
    'not_allowed',
    page: () => _page,
    core: () => signedIn(_communities(role: CommunityRole.member)),
  );

  testWidgets('mutes everyone and lifts that', (tester) async {
    final communities = _communities();
    bool isMuted() => isMutedAll(communities.inside.current);
    await pumpPage(tester, signedIn(communities), _page);
    expect(_isOn(tester), isFalse);
    await tapOn(tester, key('mute.all'));
    expect((_isOn(tester), isMuted()), (true, true));
    await tapOn(tester, key('mute.all'));
    expect((_isOn(tester), isMuted()), (false, false));
  });

  testWidgets('lists who is muted now, and leads to them', (tester) async {
    final communities = _communities();
    await pumpPage(tester, signedIn(communities), _page);
    expect(find.text('被禁言的成员（2）'), findsOneWidget);
    expect(keyStarting('muted.'), findsNWidgets(2));
    expect(find.text('禁言到 2026年7月1日 17:30'), findsOneWidget);
    await withClock(Clock.fixed(pictureTime), () async {
      await tapOn(tester, key('muted.cleo'));
      expect(find.byType(MemberPage), findsOneWidget);
      await tapOn(tester, key('member.unmute'));
      await goBack(tester);
      expect(key('muted.cleo'), findsNothing);
      expect(find.text('被禁言的成员（1）'), findsOneWidget);
    });
  });

  testWidgets('goes back when it did not go through, and says why', (
    tester,
  ) async {
    final communities = _communities();
    communities.inside.changeError = offline;
    await pumpPage(tester, signedIn(communities), _page);
    await tapOn(tester, key('mute.all'));
    expect(_isOn(tester), isFalse);
    expect(find.textContaining('连不上服务器'), findsOneWidget);
    communities.inside.changeError = null;
    await tapOn(tester, key('mute.all'));
    expect(_isOn(tester), isTrue);
    expect(find.textContaining('连不上服务器'), findsNothing);
  });

  testWidgets('shows what is in effect while the server has not confirmed it', (
    tester,
  ) async {
    final communities = _communities();
    communities.inside.confirmsChanges = false;
    await pumpPage(tester, signedIn(communities), _page);
    await tapOn(tester, key('mute.all'));
    expect(_isOn(tester), isFalse);
    expect(find.textContaining('它还没有确认'), findsOneWidget);
    communities.inside.applyUnconfirmed();
    await settle(tester);
    expect(_isOn(tester), isTrue);
    expect(find.textContaining('它还没有确认'), findsNothing);

    await tapOn(tester, key('mute.all'));
    communities.inside.rejectUnconfirmed(RejectReason.insufficientPower);
    await settle(tester);
    expect(_isOn(tester), isTrue);
    expect(find.text('全员禁言的改动没有生效'), findsOneWidget);
    expect(find.textContaining('已经没有这个权限了'), findsOneWidget);
  });

  testWidgets('follows the other admins', (tester) async {
    final communities = _communities();
    await pumpPage(tester, signedIn(communities), _page);
    await communities.inside.change(
      change: const CommunityChange.muteAll(muted: true),
    );
    await settle(tester);
    expect(_isOn(tester), isTrue);
  });

  testWidgets('is over for somebody who is no longer an admin', (tester) async {
    final communities = _communities();
    await pumpPage(tester, signedIn(communities), _page);
    communities.inside.demoted();
    await settle(tester);
    expect(find.byType(SwitchRow), findsNothing);
    expect(find.text('你现在不能管理这个社群'), findsOneWidget);
  });

  testWidgets('changes nothing while the account is read only', (tester) async {
    final communities = _communities();
    await pumpPage(
      tester,
      signedIn(communities, phase: SessionPhase.readOnly),
      _page,
    );
    await tapOn(tester, key('mute.all'));
    expect(_isOn(tester), isFalse);
    expect(isMutedAll(communities.inside.current), isFalse);
  });
}
