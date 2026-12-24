// SPDX-License-Identifier: AGPL-3.0-only

// The golden images are drawn on Linux, as in CI.
@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/features/communities/nickname_page.dart';
import 'package:usir_app/features/communities/profile_page.dart';

import 'communities.dart';

void main() {
  setUpGoldens();

  const profile = CommunityProfilePage(communityId: hiking);

  TestCommunities communities({String? nickname}) => TestCommunities(
    views: [communityIn(const CommunityState.member(), nickname: nickname)],
    members: [memberIn('me', nickname ?? '林小满')],
  );

  /// The nickname that the user has now.
  String? nickname(TestCommunities communities) =>
      communities.inside.current.nickname;

  Future<void> open(WidgetTester tester, TestCommunities communities) async {
    await pumpPage(tester, signedIn(communities), profile);
    await tapOn(tester, key('community.nickname'));
  }

  pageGolden(
    'nickname',
    page: () => NicknamePage(
      community: communityIn(const CommunityState.member(), nickname: '满满'),
    ),
  );
  pageGolden(
    'nickname_long',
    page: () =>
        NicknamePage(community: communityIn(const CommunityState.member())),
    act: (tester) => typeInto(tester, key('nickname.field'), '满' * 65),
  );

  testWidgets('sets a nickname, changes it and takes it away', (tester) async {
    final now = communities();
    await open(tester, now);
    // Nothing to save yet.
    expect(canTap(tester, key('nickname.save')), isFalse);
    await typeInto(tester, key('nickname.field'), '  满满 ');
    await tapOn(tester, key('nickname.save'));
    expect(nickname(now), '满满');
    expect(find.byType(NicknamePage), findsNothing);
    expect(find.text('满满'), findsOneWidget);
    expect(find.textContaining('昵称改好了'), findsOneWidget);

    // Once that line is gone from the lower edge.
    await tester.pump(const Duration(seconds: 5));
    await settle(tester);
    await tapOn(tester, key('community.nickname'));
    expect(canTap(tester, key('nickname.save')), isFalse);
    await typeInto(tester, key('nickname.field'), '');
    await tapOn(tester, key('nickname.save'));
    expect(nickname(now), isNull);
    expect(
      find.descendant(
        of: key('community.nickname'),
        matching: find.text('没有设置'),
      ),
      findsOneWidget,
    );
  });

  testWidgets('takes 64 characters at most, however they are written', (
    tester,
  ) async {
    final now = communities();
    await open(tester, now);
    await typeInto(tester, key('nickname.field'), '𠮷' * 65);
    expect(find.text('最多 64 个字'), findsOneWidget);
    expect(canTap(tester, key('nickname.save')), isFalse);
    await typeInto(tester, key('nickname.field'), '𠮷' * 64);
    expect(find.text('最多 64 个字'), findsNothing);
    await tapOn(tester, key('nickname.save'));
    expect(nickname(now), '𠮷' * 64);
  });

  testWidgets('keeps what was typed when saving fails', (tester) async {
    final now = communities(nickname: '小满');
    await open(tester, now);
    now.openError = offline;
    await typeInto(tester, key('nickname.field'), '满满');
    await tapOn(tester, key('nickname.save'));
    expect(find.textContaining('网络'), findsOneWidget);
    expect(find.text('满满'), findsOneWidget);
    expect(nickname(now), '小满');

    now.openError = null;
    await tapOn(tester, key('nickname.save'));
    expect(nickname(now), '满满');
  });

  testWidgets('says that the account stays the same', (tester) async {
    await open(tester, communities());
    expect(find.text('换了昵称，账号还是同一个'), findsOneWidget);
    expect(find.textContaining('要彻底分开'), findsOneWidget);
  });
}
