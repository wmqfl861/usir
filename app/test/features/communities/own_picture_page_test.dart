// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'dart:async';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/settings.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/features/communities/member_page.dart';
import 'package:usir_app/features/communities/own_picture_page.dart';
import 'package:usir_app/features/communities/profile_page.dart';

import '../conversation/conversations.dart' as talk;
import 'communities.dart';
import 'pictures.dart';

void main() {
  setUpGoldens();

  late Map<String, Uint8List> files;
  setUpAll(() async => files = await pictures());

  const page = OwnPicturePage(communityId: hiking);

  /// [hiking], where the user has the picture [own].
  TestCommunities communities({String? own, String? nickname}) =>
      TestCommunities(
        views: [
          MockCommunity.copyView(
            communityIn(const CommunityState.member(), nickname: nickname),
            ownAvatar: () => own,
          ),
        ],
        members: [memberIn('me', nickname ?? '林小满')],
      );

  /// An account whose picture is [portrait], or that has none.
  MockUsirApp coreOf(
    TestCommunities communities, {
    bool hasPicture = true,
    SessionPhase phase = SessionPhase.signedIn,
  }) {
    final core = signedIn(communities, phase: phase)..pictures.addAll(files);
    core.phone.profile.value = OwnProfile(
      userId: me,
      name: '林小满',
      avatar: hasPicture ? portrait : null,
    );
    return core;
  }

  /// The picture that the user has in [hiking] now.
  String? own(TestCommunities communities) =>
      communities.inside.current.ownAvatar;

  pageGolden(
    'own_picture',
    page: () => page,
    core: () => coreOf(communities(own: seaside)),
    act: talk.loadImages,
  );
  pageGolden(
    'own_picture_none',
    page: () => page,
    core: () => coreOf(communities()),
    act: talk.loadImages,
  );

  testWidgets('is set, replaced and taken away', (tester) async {
    final now = communities();
    final core = coreOf(now);
    await pumpPage(
      tester,
      core,
      const CommunityProfilePage(communityId: hiking),
    );
    await tapOn(tester, key('community.picture'));
    // The others see that of the account.
    expect(picturesShown(tester), [portrait]);
    expect(find.textContaining('大家看到的是你的全局头像'), findsOneWidget);
    await choosePicture(tester, files[seaside]!);
    expect(cuttingFor(tester), AvatarKind.person);
    await usePicture(tester);
    final first = own(now);
    expect(first, isNotNull);
    expect(find.textContaining('头像换好了'), findsOneWidget);
    expect(picturesShown(tester), [first]);
    expect(find.textContaining('别处还是你的全局头像'), findsOneWidget);
    expect(core.phone.profile.value!.avatar, portrait);

    await choosePicture(tester, files[portrait]!, wish: '换一张');
    await usePicture(tester);
    final second = own(now);
    expect(second, isNot(anyOf(isNull, first)));
    // The copies for the core library are gone.
    expect(systemOf(tester).written, isEmpty);

    // Once the last toast is gone from the lower edge.
    await tester.pump(const Duration(seconds: 5));
    await settle(tester);
    await tapOn(tester, key('picture.change'));
    await tapOn(tester, find.text('去掉头像'));
    expect(own(now), isNull);
    expect(find.textContaining('头像去掉了'), findsOneWidget);
    expect(picturesShown(tester), [portrait]);
  });

  testWidgets('shows the letter of the nickname without any', (tester) async {
    await pumpPage(
      tester,
      coreOf(communities(nickname: '阿满'), hasPicture: false),
      page,
    );
    expect(picturesShown(tester), isEmpty);
    expect(find.text('阿'), findsOneWidget);
    expect(find.text('设置头像'), findsOneWidget);
  });

  testWidgets('says that the account stays the same, and who sees it', (
    tester,
  ) async {
    await pumpPage(tester, coreOf(communities()), page);
    expect(find.text('换了头像，账号还是同一个'), findsOneWidget);
    expect(find.textContaining('要彻底分开'), findsOneWidget);
    expect(find.textContaining('不加密'), findsOneWidget);
  });

  testWidgets('says why it was not set', (tester) async {
    final now = communities();
    await pumpPage(tester, coreOf(now), page);
    await choosePicture(tester, files[seaside]!);
    final problems = {
      '网络': offline,
      '现在不能这样做': MockCommunityErrors.forbidden,
      '这张图片用不了': MockCommunityErrors.pictureUnsupported,
      '社群的文件空间（1 GB）用完了': MockCommunityErrors.noFileSpace(
        scope: 'community',
        limitBytes: 1 << 30,
        usedBytes: 1 << 30,
      ),
    };
    for (final MapEntry(key: text, value: error) in problems.entries) {
      now.inside.changeError = error;
      await tester.tap(key('picture.use'));
      await letPicturesLoad(
        tester,
        until: () => find.textContaining(text).evaluate().isNotEmpty,
      );
      expect(systemOf(tester).written, isEmpty);
    }
    expect(own(now), isNull);

    now.inside.changeError = null;
    await usePicture(tester);
    expect(own(now), isNotNull);
  });

  testWidgets('says why it was not taken away', (tester) async {
    final now = communities(own: seaside);
    await pumpPage(tester, coreOf(now), page);
    now.inside.changeError = offline;
    await tapOn(tester, key('picture.change'));
    await tapOn(tester, find.text('去掉头像'));
    expect(find.byType(ErrorNotice), findsOneWidget);
    expect(own(now), seaside);

    // What the user does next has nothing to do with that any more.
    now.inside.changeError = null;
    await tapOn(tester, key('picture.change'));
    expect(find.byType(ErrorNotice), findsNothing);
    await tapOn(tester, find.text('去掉头像'));
    expect(own(now), isNull);
  });

  group('when the user does not wait for it', () {
    late TestCommunities now;
    late Completer<void> upload;

    Future<void> leave(WidgetTester tester) async {
      now = communities();
      upload = now.inside.upload = Completer();
      await pumpPage(tester, coreOf(now), page);
      await choosePicture(tester, files[seaside]!);
      await tester.tap(key('picture.use'));
      await letPicturesLoad(
        tester,
        until: () => systemOf(tester).written.isNotEmpty,
      );
      await tapOn(tester, find.byTooltip('关闭'));
      expect(isCutting(), isFalse);
      // Nothing else to start meanwhile.
      expect(tester.widget<UsirButton>(key('picture.change')).busy, isTrue);
      expect(find.textContaining('头像换好了'), findsNothing);
    }

    testWidgets('it is set all the same', (tester) async {
      await leave(tester);
      upload.complete();
      await settle(tester);
      expect(own(now), isNotNull);
      expect(find.textContaining('头像换好了'), findsOneWidget);
      expect(systemOf(tester).written, isEmpty);
    });

    testWidgets('they learn why it was not', (tester) async {
      await leave(tester);
      upload.completeError(offline);
      await settle(tester);
      expect(own(now), isNull);
      expect(find.byType(ErrorNotice), findsOneWidget);
      expect(find.textContaining('头像换好了'), findsNothing);
      expect(systemOf(tester).written, isEmpty);
    });
  });

  testWidgets('has a row on the page about the community and about oneself', (
    tester,
  ) async {
    for (final (page, own) in [
      (const CommunityProfilePage(communityId: hiking), null),
      (const CommunityProfilePage(communityId: hiking), seaside),
      (const MemberPage(communityId: hiking, memberId: 'me'), seaside),
    ]) {
      await pumpPage(tester, coreOf(communities(own: own)), page);
      await tester.ensureVisible(key('community.picture'));
      expect(
        find.bySemanticsLabel('我在本群的头像\n${own == null ? '没有设置' : '已经设置'}'),
        findsOneWidget,
      );
    }
  });

  testWidgets('is there only for members', (tester) async {
    const removed = CommunityState.removed(byOperator: false);
    await pumpPage(
      tester,
      signedIn(TestCommunities(views: [communityIn(removed)])),
      page,
    );
    expect(find.text('你被移出了社群'), findsOneWidget);
    expect(key('picture.change'), findsNothing);
  });

  testWidgets('has nothing to change while the account can only be read', (
    tester,
  ) async {
    await pumpPage(
      tester,
      coreOf(communities(own: seaside), phase: SessionPhase.readOnly),
      page,
    );
    expect(tester.widget<UsirButton>(key('picture.change')).onPressed, isNull);
    await pumpPage(
      tester,
      coreOf(communities(), phase: SessionPhase.readOnly),
      const CommunityProfilePage(communityId: hiking),
    );
    expect(tester.widget<SectionRow>(key('community.picture')).onTap, isNull);
  });
}
