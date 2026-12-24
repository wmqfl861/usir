// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/auth.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/features/community_admin/edit_profile_page.dart';
import 'package:usir_app/features/community_admin/join_mode_page.dart';
import 'package:usir_app/features/community_admin/join_question_page.dart';
import 'package:usir_app/features/community_admin/retention_page.dart';

import '../communities/pictures.dart';
import '../conversation/conversations.dart' as talk;
import 'people.dart';

const _about = '每个周末走一条线，新手友好。';

/// [hiking], which belongs to the user.
TestCommunities _owned({
  JoinMode joinMode = JoinMode.approval,
  String? question,
  int retentionDays = 90,
  bool listed = false,
  int applications = 0,
  String? picture,
}) {
  final view = managed(
    role: CommunityRole.owner,
    joinMode: joinMode,
    applications: applications,
    question: question,
  );
  return TestCommunities(
    views: [
      MockCommunity.copyView(
        view,
        avatar: () => picture,
        description: () => _about,
        settings: MockCommunity.copySettings(
          view.settings!,
          retentionDays: retentionDays,
          listing: () => DirectoryListing(
            listed: listed,
            category: listed ? 'outdoors' : null,
            tags: listed ? const ['爬山'] : const [],
          ),
        ),
      ),
    ],
  );
}

/// The pages, with something that the user can want on each.
final _pages =
    <
      String,
      (
        Widget Function(CommunityView community),
        Future<void> Function(WidgetTester tester),
        CommunityChange,
      )
    >{
      'the name': (
        (community) => EditProfilePage(community: community),
        (tester) => typeInto(tester, key('profile.name'), '周末徒步'),
        const CommunityChange.name(name: '周末徒步'),
      ),
      'the question': (
        (community) => JoinQuestionPage(community: community),
        (tester) => typeInto(tester, key('question.field'), '走过哪条线？'),
        const CommunityChange.joinQuestion(question: '走过哪条线？'),
      ),
      'how people join': (
        (_) => const JoinModePage(communityId: hiking),
        (tester) => tapOn(tester, key('mode.invite')),
        const CommunityChange.joinMode(joinMode: JoinMode.invite),
      ),
      'how long messages are kept': (
        (_) => const RetentionPage(communityId: hiking),
        (tester) => tapOn(tester, key('retention.180')),
        const CommunityChange.retention(days: 180),
      ),
    };

final _save = key('setting.save');

void main() {
  setUpGoldens();

  late Map<String, Uint8List> files;
  setUpAll(() async => files = await pictures());

  pageGolden(
    'edit_profile',
    page: () => EditProfilePage(community: _owned().inside.current),
    core: () => signedIn(_owned()),
  );
  pageGolden(
    'edit_picture',
    page: () => EditProfilePage(community: _owned().inside.current),
    core: () => signedIn(_owned(picture: seaside))..pictures.addAll(files),
    act: (tester) async {
      await talk.loadImages(tester);
      await tapOn(tester, key('picture.change'));
    },
  );
  pageGolden(
    'join_question',
    page: () => JoinQuestionPage(community: _owned().inside.current),
    core: () => signedIn(_owned()),
    act: (tester) => typeInto(tester, key('question.field'), '走过哪条线？'),
  );
  pageGolden(
    'join_mode',
    page: () => const JoinModePage(communityId: hiking),
    core: () => signedIn(_owned(joinMode: JoinMode.open)),
  );
  pageGolden(
    'join_mode_ask',
    page: () => const JoinModePage(communityId: hiking),
    core: () => signedIn(_owned(joinMode: JoinMode.open, listed: true)),
    act: (tester) async {
      await tapOn(tester, key('mode.invite'));
      await tapOn(tester, _save);
    },
  );
  pageGolden(
    'retention',
    page: () => const RetentionPage(communityId: hiking),
    core: () => signedIn(_owned()),
  );
  pageGolden(
    'retention_ask',
    page: () => const RetentionPage(communityId: hiking),
    core: () => signedIn(_owned()),
    act: (tester) async {
      await tapOn(tester, key('retention.30'));
      await tapOn(tester, _save);
    },
  );
  pageGolden(
    'setting_unconfirmed',
    page: () => const RetentionPage(communityId: hiking),
    core: () {
      final communities = _owned();
      communities.inside.confirmsChanges = false;
      return signedIn(communities);
    },
    act: (tester) async {
      await tapOn(tester, key('retention.180'));
      await tapOn(tester, _save);
    },
  );

  for (final MapEntry(key: name, value: (page, want, change))
      in _pages.entries) {
    group(name, () {
      testWidgets('is saved, and the page closes', (tester) async {
        final communities = _owned();
        await pumpPage(
          tester,
          signedIn(communities),
          page(communities.inside.current),
        );
        expect(canTap(tester, _save), isFalse);
        await want(tester);
        expect(canTap(tester, _save), isTrue);
        await tapOn(tester, _save);
        expect(communities.inside.changes, [change]);
        expect(belowPage, findsOneWidget);
        expect(find.text('已保存'), findsOneWidget);
      });

      testWidgets('stays as the user wants it when it does not go through', (
        tester,
      ) async {
        final communities = _owned();
        communities.inside.changeError = offline;
        await pumpPage(
          tester,
          signedIn(communities),
          page(communities.inside.current),
        );
        await want(tester);
        await tapOn(tester, _save);
        expect(belowPage, findsNothing);
        expect(find.textContaining('连不上服务器'), findsOneWidget);
        communities.inside.changeError = null;
        await tapOn(tester, _save);
        expect(communities.inside.changes, [change, change]);
        expect(belowPage, findsOneWidget);
      });

      testWidgets('has not changed until the server says so', (tester) async {
        final communities = _owned();
        communities.inside.confirmsChanges = false;
        await pumpPage(
          tester,
          signedIn(communities),
          page(communities.inside.current),
        );
        await want(tester);
        await tapOn(tester, _save);
        expect(belowPage, findsNothing);
        expect(find.textContaining('它还没有确认'), findsOneWidget);
        communities.inside.applyUnconfirmed();
        await settle(tester);
        expect(find.textContaining('它还没有确认'), findsNothing);
        expect(canTap(tester, _save), isFalse);
      });

      testWidgets('cannot be changed while the account is read only', (
        tester,
      ) async {
        final communities = _owned();
        await pumpPage(
          tester,
          signedIn(communities, phase: SessionPhase.readOnly),
          page(communities.inside.current),
        );
        for (final field in tester.widgetList<TextField>(
          find.byType(TextField),
        )) {
          expect(field.enabled, isFalse);
        }
        if (find.byType(TextField).evaluate().isEmpty) await want(tester);
        expect(canTap(tester, _save), isFalse);
      });

      testWidgets('is nothing for somebody who is no longer the owner', (
        tester,
      ) async {
        final communities = _owned();
        await pumpPage(
          tester,
          signedIn(communities),
          page(communities.inside.current),
        );
        communities.inside.demoted();
        await settle(tester);
        expect(_save, findsNothing);
        expect(find.text('你现在不能管理这个社群'), findsOneWidget);
      });
    });
  }

  testWidgets('says why the server rejected it after all', (tester) async {
    final communities = _owned();
    communities.inside.confirmsChanges = false;
    await pumpPage(
      tester,
      signedIn(communities),
      const RetentionPage(communityId: hiking),
    );
    await tapOn(tester, key('retention.180'));
    await tapOn(tester, _save);
    communities.inside.rejectUnconfirmed(RejectReason.unsupportedChange);
    await settle(tester);
    expect(find.text('社群的设置没有改成'), findsOneWidget);
    expect(find.text('服务器不允许这样改。'), findsOneWidget);
    // That is about what the user tried, not about something else.
    await tapOn(tester, key('retention.365'));
    expect(find.text('社群的设置没有改成'), findsNothing);
    expect(canTap(tester, _save), isTrue);
  });

  group('the picture', () {
    /// Opens the page of [communities] on which the owner changes it.
    Future<void> open(
      WidgetTester tester,
      TestCommunities communities, {
      SessionPhase phase = SessionPhase.signedIn,
    }) => pumpPage(
      tester,
      signedIn(communities, phase: phase)..pictures.addAll(files),
      EditProfilePage(community: communities.inside.current),
    );

    testWidgets('is set, replaced and taken away at once', (tester) async {
      final now = _owned();
      String? picture() => now.inside.current.avatar;
      await open(tester, now);
      // What the user has written stays, and waits until they save it.
      await typeInto(tester, key('profile.name'), '周末徒步');
      await choosePicture(tester, files[seaside]!);
      expect(cuttingFor(tester), AvatarKind.community);
      await usePicture(tester);
      final first = picture();
      expect(first, isNotNull);
      expect(picturesShown(tester), [first]);
      expect(find.text('头像换好了'), findsOneWidget);
      expect(now.inside.current.name, '周末爬山');
      expect(find.text('周末徒步'), findsOneWidget);

      await choosePicture(tester, files[portrait]!, wish: '换一张');
      await usePicture(tester);
      expect(picture(), isNot(anyOf(isNull, first)));
      // The copies for the core library are gone.
      expect(systemOf(tester).written, isEmpty);

      await tapOn(tester, key('picture.change'));
      await tapOn(tester, find.text('去掉头像'));
      expect(picture(), isNull);
      expect(picturesShown(tester), isEmpty);
      expect(now.inside.changes, hasLength(3));

      await tapOn(tester, _save);
      expect(now.inside.current.name, '周末徒步');
    });

    testWidgets('says why it did not change', (tester) async {
      final now = _owned();
      await open(tester, now);
      await choosePicture(tester, files[seaside]!);
      for (final MapEntry(key: text, value: error) in {
        '网络': offline,
        '这张图片用不了': MockCommunityErrors.pictureUnsupported,
        '社群的文件空间（1 GB）用完了': MockCommunityErrors.noFileSpace(
          scope: 'community',
          limitBytes: 1 << 30,
          usedBytes: 1 << 30,
        ),
      }.entries) {
        now.inside.changeError = error;
        await tester.tap(key('picture.use'));
        await letPicturesLoad(
          tester,
          until: () => find.textContaining(text).evaluate().isNotEmpty,
        );
      }
      now.inside
        ..changeError = null
        ..confirmsChanges = false;
      await tester.tap(key('picture.use'));
      await letPicturesLoad(
        tester,
        until: () => find.textContaining('它还没有确认').evaluate().isNotEmpty,
      );
      expect(now.inside.current.avatar, isNull);
      expect(systemOf(tester).written, isEmpty);
    });

    testWidgets('says why it was not taken away', (tester) async {
      final now = _owned(picture: seaside);
      now.inside.changeError = offline;
      await open(tester, now);
      await tapOn(tester, key('picture.change'));
      await tapOn(tester, find.text('去掉头像'));
      expect(find.byType(ErrorNotice), findsOneWidget);
      expect(now.inside.current.avatar, seaside);
    });

    testWidgets('stays while the account can only be read', (tester) async {
      await open(
        tester,
        _owned(picture: seaside),
        phase: SessionPhase.readOnly,
      );
      final change = tester.widget<UsirButton>(key('picture.change'));
      expect(change.onPressed, isNull);
    });
  });

  group('the name and the description', () {
    testWidgets('are saved one after the other', (tester) async {
      final communities = _owned();
      await pumpPage(
        tester,
        signedIn(communities),
        EditProfilePage(community: communities.inside.current),
      );
      await typeInto(tester, key('profile.name'), ' 周末徒步 ');
      await typeInto(tester, key('profile.description'), '  ');
      await tapOn(tester, _save);
      expect(communities.inside.changes, const [
        CommunityChange.name(name: '周末徒步'),
        CommunityChange.description(),
      ]);
      expect(communities.inside.current.name, '周末徒步');
      expect(communities.inside.current.description, isNull);
    });

    testWidgets('must fit', (tester) async {
      // The button has to be there to be looked at.
      tester.view
        ..devicePixelRatio = 1
        ..physicalSize = const Size(400, 1200);
      addTearDown(tester.view.reset);
      final communities = _owned();
      await pumpPage(
        tester,
        signedIn(communities),
        EditProfilePage(community: communities.inside.current),
      );
      await typeInto(tester, key('profile.name'), '  ');
      expect(canTap(tester, _save), isFalse);
      // As the servers count: this one is two units in a Dart string.
      await typeInto(tester, key('profile.name'), '🏔' * 64);
      expect(canTap(tester, _save), isTrue);
      await typeInto(tester, key('profile.name'), '山' * 65);
      expect(find.text('最多 64 个字'), findsOneWidget);
      expect(canTap(tester, _save), isFalse);
      await typeInto(tester, key('profile.name'), '山' * 64);
      await typeInto(tester, key('profile.description'), '水' * 1001);
      expect(find.text('最多 1,000 个字'), findsOneWidget);
      expect(canTap(tester, _save), isFalse);
    });

    testWidgets('send again only what did not go through', (tester) async {
      final communities = _owned();
      await pumpPage(
        tester,
        signedIn(communities),
        EditProfilePage(community: communities.inside.current),
      );
      await typeInto(tester, key('profile.name'), '周末徒步');
      await typeInto(tester, key('profile.description'), '走走停停。');
      // Another phone of the owner has changed the name by then.
      await communities.inside.change(
        change: const CommunityChange.name(name: '周末徒步'),
      );
      await settle(tester);
      communities.inside.changes.clear();
      await tapOn(tester, _save);
      expect(communities.inside.changes, const [
        CommunityChange.description(description: '走走停停。'),
      ]);
    });
  });

  group('the question', () {
    testWidgets('is taken away again', (tester) async {
      final communities = _owned(question: '走过哪条线？');
      await pumpPage(
        tester,
        signedIn(communities),
        JoinQuestionPage(community: communities.inside.current),
      );
      expect(find.text('走过哪条线？'), findsOneWidget);
      await typeInto(tester, key('question.field'), '');
      await tapOn(tester, _save);
      expect(communities.inside.changes, const [
        CommunityChange.joinQuestion(),
      ]);
      expect(communities.inside.current.settings!.joinQuestion, isNull);
    });

    testWidgets('must fit', (tester) async {
      final communities = _owned();
      await pumpPage(
        tester,
        signedIn(communities),
        JoinQuestionPage(community: communities.inside.current),
      );
      await typeInto(tester, key('question.field'), '问' * 501);
      expect(find.text('最多 500 个字'), findsOneWidget);
      expect(canTap(tester, _save), isFalse);
    });
  });

  group('how people join', () {
    const page = JoinModePage(communityId: hiking);

    testWidgets('changes with encryption only after a question', (
      tester,
    ) async {
      final communities = _owned(joinMode: JoinMode.open);
      await pumpPage(tester, signedIn(communities), page);
      await tapOn(tester, key('mode.approval'));
      await tapOn(tester, _save);
      expect(find.text('加入方式改成“申请后审核”？'), findsOneWidget);
      expect(find.textContaining('以后关不掉'), findsOneWidget);
      expect(find.textContaining('下架'), findsNothing);
      await tapOn(tester, refuse);
      expect(communities.inside.changes, isEmpty);
      expect(belowPage, findsNothing);
      await tapOn(tester, _save);
      await tapOn(tester, agree);
      expect(communities.inside.current.joinMode, JoinMode.approval);
      expect(belowPage, findsOneWidget);
    });

    testWidgets('never goes back to a community that anyone can join', (
      tester,
    ) async {
      for (final joinMode in [JoinMode.approval, JoinMode.invite]) {
        await pumpPage(tester, signedIn(_owned(joinMode: joinMode)), page);
        expect(key('mode.open'), findsNothing, reason: '$joinMode');
        expect(find.textContaining('不能再改成自由加入'), findsOneWidget);
      }
    });

    testWidgets('says what ends when only invited people can join', (
      tester,
    ) async {
      final communities = _owned(listed: true, applications: 2);
      await pumpPage(tester, signedIn(communities), page);
      await tapOn(tester, key('mode.invite'));
      await tapOn(tester, _save);
      expect(find.textContaining('从社群目录里下架'), findsOneWidget);
      expect(find.textContaining('还有 2 份申请没有审核'), findsOneWidget);
      expect(find.textContaining('以后关不掉'), findsNothing);
      await tapOn(tester, agree);
      expect(communities.inside.current.joinMode, JoinMode.invite);
    });

    testWidgets('asks nothing when nothing else comes of it', (tester) async {
      final communities = _owned(joinMode: JoinMode.invite);
      await pumpPage(tester, signedIn(communities), page);
      await tapOn(tester, key('mode.approval'));
      await tapOn(tester, _save);
      expect(agree, findsNothing);
      expect(communities.inside.current.joinMode, JoinMode.approval);
    });

    testWidgets('has nothing to save once the user is back at what it is', (
      tester,
    ) async {
      await pumpPage(tester, signedIn(_owned()), page);
      await tapOn(tester, key('mode.invite'));
      expect(canTap(tester, _save), isTrue);
      await tapOn(tester, key('mode.approval'));
      expect(canTap(tester, _save), isFalse);
    });
  });

  group('how long messages are kept', () {
    const page = RetentionPage(communityId: hiking);

    testWidgets('gets shorter only after a question', (tester) async {
      final communities = _owned();
      await pumpPage(tester, signedIn(communities), page);
      await tapOn(tester, key('retention.7'));
      await tapOn(tester, _save);
      expect(find.text('聊天消息只保留 7 天？'), findsOneWidget);
      await tapOn(tester, refuse);
      expect(communities.inside.changes, isEmpty);
      await tapOn(tester, _save);
      await tapOn(tester, agree);
      expect(communities.inside.current.settings!.retentionDays, 7);
    });

    testWidgets('keeps to what the server allows', (tester) async {
      final core = signedIn(
        _owned(),
        server: MockServer(
          name: 'usir.test',
          retention: const ServerRetention(
            privateDays: 3,
            communityDaysDefault: 90,
            communityDaysMin: 30,
            communityDaysMax: 120,
          ),
        ),
      );
      await pumpPage(tester, core, page);
      expect(
        [
          for (final row in keyStarting('retention.').evaluate())
            (row.widget.key! as ValueKey<String>).value,
        ],
        ['retention.30', 'retention.90', 'retention.120'],
      );
    });

    testWidgets('says so while what the server allows is not known', (
      tester,
    ) async {
      final core = signedIn(
        _owned(),
        server: MockServer(
          name: 'usir.test',
          retention: const ServerRetention(),
        ),
      );
      await pumpPage(tester, core, page);
      expect(find.textContaining('还不知道你的服务器允许保留多久'), findsOneWidget);
      expect(canTap(tester, _save), isFalse);
    });
  });
}
