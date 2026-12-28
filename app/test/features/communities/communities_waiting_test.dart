// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/features/communities/communities_waiting.dart';

import 'communities.dart';

void main() {
  testWidgets('counts unread messages and invitations', (tester) async {
    CommunityView inside(String id, int unread) =>
        communityIn(const CommunityState.member(), id: id, unread: unread);
    final communities = TestCommunities(
      views: [
        inside('first', 3),
        inside('second', 0),
        communityIn(const CommunityState.invited(), id: 'invited'),
        communityIn(
          const CommunityState.left(),
          id: 'left',
          wasIn: true,
          unread: 7,
        ),
        communityIn(const CommunityState.applied(), id: 'applied'),
      ],
    );
    await pumpPage(
      tester,
      signedIn(communities),
      CommunitiesWaiting(builder: (context, count) => Text('$count wait')),
    );
    expect(find.text('4 wait'), findsOneWidget);

    communities.community('second')!.current = inside('second', 2);
    await settle(tester);
    expect(find.text('6 wait'), findsOneWidget);

    await communities.community('first')!.setMuted(muted: true);
    await settle(tester);
    expect(find.text('3 wait'), findsOneWidget);

    communities.community('second')!.current = inside('second', 0);
    await settle(tester);
    expect(find.text('1 wait'), findsOneWidget);
  });
}
