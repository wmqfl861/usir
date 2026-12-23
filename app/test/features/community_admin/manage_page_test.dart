// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/communities/profile_page.dart';
import 'package:usir_app/features/community_admin/applications_page.dart';
import 'package:usir_app/features/community_admin/invite_page.dart';
import 'package:usir_app/features/community_admin/manage_page.dart';
import 'package:usir_app/features/community_admin/waiting_page.dart';

import 'people.dart';

const _page = ManagePage(communityId: hiking);

/// [hiking] with somebody who applied and somebody who was not invited into
/// every channel yet.
TestCommunities _communities({
  CommunityRole role = CommunityRole.admin,
  JoinMode joinMode = JoinMode.approval,
}) => TestCommunities(
  views: [managed(role: role, joinMode: joinMode, applications: 1)],
  members: [memberIn('noor', 'Noor', viewer: role)],
  applications: [applicationOf(songci, '宋词')],
  waiting: [
    waitingFor(noor, 'Noor', ['general']),
  ],
);

/// The number next to a row.
int? _count(WidgetTester tester, String row) {
  final badge = find.descendant(
    of: key(row),
    matching: find.byType(CountBadge),
  );
  return badge.evaluate().isEmpty
      ? null
      : tester.widget<CountBadge>(badge).count;
}

void main() {
  setUpGoldens();

  pageGolden(
    'manage',
    page: () => ManagePage(communityId: DemoCommunity.hiking.id),
    core: demoCore,
  );

  testWidgets('leads to what the owner and admins look after', (tester) async {
    await pumpPage(
      tester,
      signedIn(_communities()),
      const CommunityProfilePage(communityId: hiking),
    );
    expect(_count(tester, 'profile.manage'), 2);
    await tapOn(tester, key('profile.manage'));
    expect(find.byType(ManagePage), findsOneWidget);
    for (final (row, count, page) in [
      ('manage.applications', 1, ApplicationsPage),
      ('manage.waiting', 1, WaitingPage),
      ('manage.invite', null, InvitePage),
    ]) {
      expect(_count(tester, row), count, reason: row);
      await tapOn(tester, key(row));
      expect(find.byType(page), findsOneWidget, reason: row);
      await goBack(tester);
    }
  });

  testWidgets('counts along', (tester) async {
    final communities = _communities();
    await pumpPage(tester, signedIn(communities), _page);
    communities.inside
      ..receiveApplication(applicationOf('@ulate:usir.test', '晚到'))
      ..withdrawApplication(songci)
      ..withdrawApplication('@ulate:usir.test');
    await communities.inside.removeMember(userId: noor);
    await settle(tester);
    expect(_count(tester, 'manage.applications'), isNull);
    // There is a list of unfinished invitations only while there are some.
    expect(key('manage.waiting'), findsNothing);
  });

  testWidgets('offers no applications where nobody can apply', (tester) async {
    for (final joinMode in [JoinMode.open, JoinMode.invite]) {
      await pumpPage(tester, signedIn(_communities(joinMode: joinMode)), _page);
      expect(key('manage.applications'), findsNothing, reason: '$joinMode');
      expect(key('manage.invite'), findsOneWidget, reason: '$joinMode');
    }
  });

  testWidgets('is nothing for other members', (tester) async {
    await pumpPage(
      tester,
      signedIn(_communities(role: CommunityRole.member)),
      const CommunityProfilePage(communityId: hiking),
    );
    expect(key('profile.manage'), findsNothing);
  });

  testWidgets('closes to what is left when the user is removed', (
    tester,
  ) async {
    final communities = _communities();
    await pumpPage(tester, signedIn(communities), _page);
    communities.inside.out(const CommunityState.removed(byOperator: false));
    await settle(tester);
    expect(keyStarting('manage.'), findsNothing);
    expect(find.text('你被移出了社群'), findsOneWidget);
  });

  testWidgets('shows how things stand on a phone that can only read', (
    tester,
  ) async {
    await pumpPage(
      tester,
      signedIn(_communities(), phase: SessionPhase.readOnly),
      _page,
    );
    expect(_count(tester, 'manage.applications'), 1);
    expect(_count(tester, 'manage.waiting'), 1);
  });
}
