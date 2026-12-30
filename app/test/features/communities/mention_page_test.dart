// SPDX-License-Identifier: AGPL-3.0-only

// Whom a message in a channel mentions: the page where the user chooses, and
// the way there and back.
@TestOn('linux')
library;

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/communities/community_page.dart';
import 'package:usir_app/features/communities/member_parts.dart';
import 'package:usir_app/features/communities/mention_page.dart';
import 'package:usir_app/features/conversation/mentioning.dart';
import 'package:usir_app/shell/navigation.dart';

import '../conversation/conversations.dart' as talk;
import 'communities.dart';

void main() {
  setUpGoldens();

  final everyone = key('mention.everyone');
  final field = find.byType(TextField);

  List<MemberEntry> people({CommunityRole viewer = CommunityRole.member}) => [
    memberIn('ada', 'Ada', role: CommunityRole.owner, viewer: viewer),
    memberIn('ben', '小本', role: CommunityRole.admin, viewer: viewer),
    memberIn('cleo', 'Cleo\n\u202eOak', viewer: viewer),
    memberIn('me', '小满', role: viewer, viewer: viewer),
    memberIn('nobody', null, viewer: viewer),
    memberIn('dora', '朵拉', viewer: viewer, invited: true),
  ];

  /// [hiking] with one channel, in which others have written.
  TestCommunities communities({
    CommunityRole role = CommunityRole.member,
    ChannelKind kind = ChannelKind.chat,
    List<MemberEntry>? members,
  }) {
    final now = TestCommunities(
      views: [
        communityIn(
          const CommunityState.member(),
          role: role,
          channels: [channelIn('one', '综合聊天', kind: kind)],
        ),
      ],
      members: members ?? people(viewer: role),
    );
    now.inside.channels['one'] = MockConversation(
      'room-one',
      items: [
        talk.item(talk.incoming('1', 'hello')),
        talk.item(talk.incoming('2', '在吗', sender: talk.ben)),
      ],
      state: ConversationState(
        unread: 0,
        unreadMentions: 0,
        mute: const MuteState(muted: false),
        mayMentionEveryone: role != CommunityRole.member,
        otherAccounts: const [],
      ),
    );
    return now;
  }

  /// Opens the page on top of another one, and gives what it closes with.
  Future<Future<Mentioned?>> open(
    WidgetTester tester,
    TestCommunities now, {
    bool everyone = false,
  }) async {
    final chosen = Completer<Mentioned?>();
    await pumpPage(
      tester,
      signedIn(now),
      Builder(
        builder: (context) => TextButton(
          onPressed: () => chosen.complete(
            openPage<Mentioned>(
              context,
              MentionPage(communityId: hiking, everyone: everyone),
            ),
          ),
          child: const Text('open'),
        ),
      ),
    );
    await tapOn(tester, find.text('open'));
    return chosen.future;
  }

  /// Who is in the list, from above.
  List<String> names(WidgetTester tester) => [
    for (final row in tester.widgetList<MemberRow>(find.byType(MemberRow)))
      row.member.handle,
  ];

  MentionTarget member(String handle) => MentionTarget.member(memberId: handle);

  pageGolden(
    'mention_owner',
    core: demoCore,
    page: () =>
        MentionPage(communityId: DemoCommunity.hiking.id, everyone: true),
  );

  pageGolden(
    'mention_alone',
    core: () => signedIn(
      TestCommunities(
        views: [
          communityIn(const CommunityState.member(), role: CommunityRole.owner),
        ],
        members: [memberIn('me', '小满', role: CommunityRole.owner)],
      ),
    ),
    page: () => const MentionPage(communityId: hiking, everyone: true),
  );

  testWidgets('Lists the others who are in the community', (tester) async {
    await open(tester, communities());
    expect(names(tester), ['ada', 'ben', 'cleo', 'nobody']);
    expect(find.text('群主和管理员（2）'), findsOne);
    expect(find.text('成员（2）'), findsOne);
    expect(everyone, findsNothing);
    // Who is only a member does not see accounts here either.
    expect(find.textContaining('usir.test'), findsNothing);
  });

  testWidgets('Closes with the member whom the user chooses', (tester) async {
    final chosen = await open(tester, communities());
    await typeInto(tester, key('members.find'), 'CLEO');
    expect(names(tester), ['cleo']);
    await tapOn(tester, key('member.cleo'));
    expect(find.byType(MentionPage), findsNothing);
    // The text calls them what the list does, on one line.
    expect(await chosen, (target: member('cleo'), name: 'Cleo Oak'));
  });

  testWidgets('Closes with everyone, for those who may', (tester) async {
    final chosen = await open(
      tester,
      communities(role: CommunityRole.admin),
      everyone: true,
    );
    // It stays while the user looks for one of them.
    await typeInto(tester, key('members.find'), '@uben');
    expect(names(tester), ['ben']);
    await tapOn(tester, everyone);
    expect(await chosen, (target: const MentionTarget.everyone(), name: '所有人'));
  });

  testWidgets('Has room beside the keyboard of a phone on its side', (
    tester,
  ) async {
    final now = communities(role: CommunityRole.admin);
    final chosen = await open(tester, now, everyone: true);
    await layOnItsSide(tester);
    await typeInto(tester, key('members.find'), 'cleo');
    await tester.drag(find.byType(CustomScrollView), const Offset(0, -200));
    await settle(tester);
    await tapOn(tester, key('member.cleo'));
    expect(await chosen, (target: member('cleo'), name: 'Cleo Oak'));
  });

  testWidgets('Closes with nobody', (tester) async {
    final chosen = await open(tester, communities());
    await typeInto(tester, key('members.find'), 'zzz');
    expect(find.text('没有找到'), findsOne);
    await goBack(tester);
    expect(await chosen, isNull);
  });

  testWidgets('Says when the user is the only member', (tester) async {
    await open(
      tester,
      communities(
        role: CommunityRole.owner,
        members: [
          memberIn('me', '小满', role: CommunityRole.owner),
          memberIn('dora', '朵拉', invited: true),
        ],
      ),
      everyone: true,
    );
    expect(find.text('社群里还没有别的成员'), findsOne);
    expect(everyone, findsNothing);
  });

  testWidgets('Closes to those who are out', (tester) async {
    final now = communities();
    await open(tester, now);
    now.inside.out(const CommunityState.removed(byOperator: false));
    await settle(tester);
    expect(names(tester), isEmpty);
    expect(find.text('你被移出了社群'), findsOne);
  });

  group('In a channel', () {
    const page = CommunityPage(communityId: hiking, channel: 'one');

    MockConversation channel(TestCommunities now) =>
        now.inside.channels['one']!;

    MessageContent_Text last(TestCommunities now) =>
        (channel(now).items.last as TimelineItem_Message).message.content
            as MessageContent_Text;

    String written(WidgetTester tester) =>
        tester.widget<TextField>(field).controller!.text;

    testWidgets('an @ asks for a member', (tester) async {
      final now = communities();
      await pumpPage(tester, signedIn(now), page);
      await typeInto(tester, field, '谢谢 @');
      expect(find.byType(MentionPage), findsOne);
      expect(everyone, findsNothing);
      await tapOn(tester, key('member.nobody'));
      expect(written(tester), '谢谢 @没有名字的成员 ');

      await tapOn(tester, key('input.send'));
      expect(last(now).text, '谢谢 @没有名字的成员');
      expect(last(now).mentions, [
        Mention(start: 3, end: 11, target: member('nobody')),
      ]);
    });

    testWidgets('an @ asks for everyone, too, of those who may', (
      tester,
    ) async {
      final now = communities(role: CommunityRole.admin);
      await pumpPage(tester, signedIn(now), page);
      // The tick is for announcements.
      expect(key('input.everyone'), findsNothing);
      await typeInto(tester, field, '@');
      await tapOn(tester, everyone);
      await tapOn(tester, key('input.send'));
      expect(last(now).text, '@所有人');
      expect(last(now).mentions, [
        const Mention(start: 0, end: 4, target: MentionTarget.everyone()),
      ]);
    });

    testWidgets('a long press on a picture mentions its owner', (tester) async {
      await pumpPage(tester, signedIn(communities()), page);
      await tester.longPress(key('sender.ben'));
      await settle(tester);
      expect(written(tester), '@小本 ');
    });

    testWidgets('announcements have a tick for everyone', (tester) async {
      final now = communities(
        role: CommunityRole.owner,
        kind: ChannelKind.announcement,
      );
      await pumpPage(tester, signedIn(now), page);
      // The community opens first, for what is pinned.
      await settle(tester);
      await typeInto(tester, field, '周六改到周日');
      await tapOn(tester, key('input.everyone'));
      await tapOn(tester, key('input.send'));
      expect(last(now).text, '@所有人 周六改到周日');
      expect(last(now).mentions.single.target, const MentionTarget.everyone());
    });

    testWidgets('that was kept there is nobody to mention', (tester) async {
      await pumpPage(
        tester,
        demoCore(),
        CommunityPage(communityId: DemoCommunity.removed.id),
      );
      await tapOn(tester, key('outside.kept'));
      expect(find.byType(Avatar), findsWidgets);
      expect(keyStarting('sender.'), findsNothing);
    });
  });
}
