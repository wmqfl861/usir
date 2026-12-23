// SPDX-License-Identifier: AGPL-3.0-only

// The golden images are drawn on Linux, as in CI.
@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/communities/community_link_page.dart';
import 'package:usir_app/features/communities/profile_page.dart';

import '../../support/clipboard.dart';
import 'communities.dart';

void main() {
  setUpGoldens();

  const page = CommunityLinkPage(communityId: hiking);

  for (final (name, community) in [
    ('link_approval', DemoCommunity.hiking),
    ('link_open', DemoCommunity.games),
    ('link_invite', DemoCommunity.reading),
  ]) {
    pageGolden(
      name,
      core: demoCore,
      page: () => CommunityLinkPage(communityId: community.id),
    );
  }

  /// The user in [hiking] as a [member](CommunityState.member).
  TestCommunities inside({JoinMode joinMode = JoinMode.approval}) =>
      TestCommunities(
        views: [communityIn(const CommunityState.member(), joinMode: joinMode)],
      );

  testWidgets('copies the link that the code shows', (tester) async {
    final communities = inside();
    final link = communities.inside.current.link!;
    final copied = watchClipboard(tester);
    await pumpPage(tester, signedIn(communities), page);
    expect(tester.widget<QrCodeImage>(key('community.code')).data, link);
    await tapOn(tester, key('community.copyLink'));
    expect(copied, [link]);
  });

  testWidgets('opens from the page about the community, on a phone that can '
      'only read as well', (tester) async {
    await pumpPage(
      tester,
      signedIn(inside(), phase: SessionPhase.readOnly),
      const CommunityProfilePage(communityId: hiking),
    );
    await tapOn(tester, key('profile.code'));
    expect(find.byType(QrCodeImage), findsOneWidget);
  });

  testWidgets('follows how people join', (tester) async {
    final communities = inside();
    await pumpPage(tester, signedIn(communities), page);
    expect(find.textContaining('可以申请加入'), findsOneWidget);

    communities.inside.current = MockCommunity.copyView(
      communities.inside.current,
      joinMode: JoinMode.invite,
    );
    await settle(tester);
    expect(find.textContaining('可以申请加入'), findsNothing);
    expect(find.textContaining('只能看到社群的资料'), findsOneWidget);
  });

  testWidgets('says that everybody can read an open community', (tester) async {
    await pumpPage(tester, signedIn(inside(joinMode: JoinMode.open)), page);
    expect(
      find.textContaining('任何人可加入，内容不加密', findRichText: true),
      findsOneWidget,
    );
    expect(find.textContaining('可以直接加入'), findsOneWidget);
  });

  testWidgets('is for members only', (tester) async {
    final communities = inside();
    await pumpPage(tester, signedIn(communities), page);
    communities.inside.out(const CommunityState.removed(byOperator: false));
    await settle(tester);
    expect(find.byType(QrCodeImage), findsNothing);
    expect(key('community.copyLink'), findsNothing);
    expect(find.text('你被移出了社群'), findsOneWidget);
  });
}
