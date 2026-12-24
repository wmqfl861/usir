// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/features/communities/channels_page.dart';
import 'package:usir_app/features/communities/communities_page.dart';
import 'package:usir_app/features/communities/community_page.dart';
import 'package:usir_app/features/communities/member_page.dart';
import 'package:usir_app/features/communities/members_page.dart';
import 'package:usir_app/features/communities/profile_page.dart';

import '../conversation/conversations.dart' as talk;
import 'communities.dart';
import 'pictures.dart';

void main() {
  setUpGoldens();

  late Map<String, Uint8List> files;
  setUpAll(() async => files = await pictures());

  /// [hiking] with a picture, with the user in [state].
  CommunityView withPicture(CommunityState state) =>
      MockCommunity.copyView(communityIn(state), avatar: () => seaside);

  /// Two members, one of them with a picture.
  final members = [
    memberIn('ada', 'Ada', role: CommunityRole.owner, picture: portrait),
    memberIn('ben', '小本'),
    memberIn('me', '林小满'),
  ];

  pageGolden(
    'channel_pictures',
    page: () => const ChannelsPage(communityId: hiking),
    core: () {
      final communities = TestCommunities(
        views: [communityIn(const CommunityState.member())],
        members: members,
      );
      communities.inside.channels['general'] = MockConversation(
        'room-general',
        items: [
          talk.item(
            talk.incoming(
              '1',
              '周六早上八点，老地方见。',
              sender: const MessageSender(
                memberId: 'ada',
                name: 'Ada',
                avatar: portrait,
                role: CommunityRole.owner,
              ),
            ),
          ),
          talk.item(talk.incoming('2', '我带热水。', sender: talk.ben)),
        ],
      );
      return signedIn(communities)..pictures.addAll(files);
    },
    act: talk.loadImages,
  );
  pageGolden(
    'members_pictures',
    page: () => const MembersPage(communityId: hiking),
    core: () => signedIn(
      TestCommunities(
        views: [communityIn(const CommunityState.member())],
        members: members,
      ),
    )..pictures.addAll(files),
    act: talk.loadImages,
  );

  testWidgets('a community shows with its picture', (tester) async {
    for (final page in const [
      CommunitiesPage(),
      CommunityProfilePage(communityId: hiking),
    ]) {
      await pumpPage(
        tester,
        signedIn(
          TestCommunities(views: [withPicture(const CommunityState.member())]),
        ),
        page,
      );
      expect(picturesShown(tester), [seaside], reason: '$page');
    }
  });

  testWidgets('one that the user is only invited to does not', (tester) async {
    for (final page in const [
      CommunitiesPage(),
      CommunityPage(communityId: hiking),
    ]) {
      await pumpPage(
        tester,
        signedIn(
          TestCommunities(views: [withPicture(const CommunityState.invited())]),
        ),
        page,
      );
      expect(find.textContaining('周末爬山'), findsWidgets, reason: '$page');
      // Whoever has the picture would learn that somebody looks at it.
      expect(picturesShown(tester), isEmpty, reason: '$page');
    }
  });

  testWidgets('a member shows with the picture on the page about them', (
    tester,
  ) async {
    await pumpPage(
      tester,
      signedIn(
        TestCommunities(
          views: [communityIn(const CommunityState.member())],
          members: members,
        ),
      ),
      const MemberPage(communityId: hiking, memberId: 'ada'),
    );
    expect(picturesShown(tester), [portrait]);
  });
}
