// SPDX-License-Identifier: AGPL-3.0-only

// The golden images are drawn on Linux, as in CI.
@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/community.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/reports.dart';
import 'package:usir_app/core_api/mock/mock_community.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/design/design.dart';
import 'package:usir_app/features/communities/channel_tabs.dart';
import 'package:usir_app/features/communities/channels_page.dart';
import 'package:usir_app/features/communities/community_page.dart';
import 'package:usir_app/features/communities/deletion_page.dart';
import 'package:usir_app/features/communities/member_page.dart';
import 'package:usir_app/features/communities/outside_page.dart';
import 'package:usir_app/features/communities/profile_page.dart';
import 'package:usir_app/features/reports/operator_report_page.dart';
import 'package:usir_app/features/reports/report_page.dart';

import '../conversation/conversations.dart' as talk;
import 'group_files.dart';

void main() {
  setUpGoldens();

  const page = CommunityPage(communityId: hiking);

  /// The channels that every community has, and one that the owner added.
  List<ChannelView> channels({
    ChannelAccess access = const ChannelAccess.joined(
      history: HistoryAccess.full(),
    ),
    int unread = 0,
  }) => [
    channelIn(
      'announcements',
      '群公告',
      kind: ChannelKind.announcement,
      access: access,
    ),
    channelIn('general', '综合聊天', access: access),
    channelIn('trips', '活动', access: access, unread: unread),
    channelIn('files', '群文件', kind: ChannelKind.files, access: access),
  ];

  /// [hiking] with a message in every channel that names the channel.
  TestCommunities communities({
    CommunityRole role = CommunityRole.member,
    JoinMode joinMode = JoinMode.approval,
    List<ChannelView>? inside,
    List<CommunityHint> hints = const [],
  }) {
    final now = TestCommunities(
      views: [
        communityIn(
          const CommunityState.member(),
          role: role,
          joinMode: joinMode,
          hints: hints,
          channels: inside ?? channels(),
        ),
      ],
      members: [
        memberIn('ada', 'Ada', role: CommunityRole.owner),
        memberIn('me', '小满', role: role),
      ],
    );
    for (final channel in now.inside.current.channels) {
      final room = channel.roomId;
      if (room == null) continue;
      final id = '${channel.key}-1';
      final text = '在 ${channel.key} 里';
      now.inside.channels[channel.key] = MockConversation(
        room,
        items: [
          talk.item(
            channel.kind == ChannelKind.files
                ? fileOf(id, text)
                : talk.incoming(id, text),
          ),
        ],
      );
    }
    return now;
  }

  /// Changes the channel [channel] of [now].
  void change(
    TestCommunities now,
    String channel,
    ChannelView Function(ChannelView channel) to,
  ) {
    final view = now.inside.current;
    now.inside.current = MockCommunity.copyView(
      view,
      channels: [
        for (final each in view.channels) each.key == channel ? to(each) : each,
      ],
    );
  }

  /// The operator of its server closes [community] for [dissolvesAtMs], or
  /// takes that back. Nobody can write in its channels meanwhile.
  void close(MockCommunity community, {required int? dissolvesAtMs}) {
    community.close(dissolvesAtMs: dissolvesAtMs);
    for (final conversation in community.channels.values) {
      conversation.current = dissolvesAtMs == null
          ? talk.unread(0)
          : talk.closed(
              NoSendReason.communityClosing(dissolvesAtMs: dissolvesAtMs),
            );
    }
  }

  /// That a message did not go, or that nobody knows, because of [code].
  SendState failed(String code) => SendState.failed(
    error: UsirError(
      kind: ErrorKind.conflict,
      code: code,
      message: 'mock error for tests',
    ),
  );

  /// Finds the message of the channel [channel].
  Finder messageIn(String channel) => find.text('在 $channel 里');

  /// The channel [channel] of one of the demo communities.
  void demoPicture(String name, DemoCommunity community, {String? channel}) =>
      pageGolden(
        name,
        core: demoCore,
        page: () => CommunityPage(communityId: community.id, channel: channel),
        // Files and announcements open the community first, then the channel.
        act: channel == null ? null : settle,
      );

  demoPicture('channels', DemoCommunity.hiking);
  demoPicture('channels_news', DemoCommunity.hiking, channel: 'announcements');
  demoPicture('channels_files', DemoCommunity.hiking, channel: 'files');
  demoPicture('channels_open', DemoCommunity.translation);
  demoPicture('channels_closed', DemoCommunity.games);
  demoPicture('channels_since_joined', DemoCommunity.film, channel: 'sale');
  demoPicture('channels_waiting', DemoCommunity.reading);
  demoPicture(
    'channels_waiting_news',
    DemoCommunity.reading,
    channel: 'announcements',
  );

  pageGolden(
    'channels_closing',
    core: () {
      final core = demoCore();
      close(
        core.communitiesApi.community(DemoCommunity.hiking.id)!,
        dissolvesAtMs: dissolution,
      );
      return core;
    },
    page: () => CommunityPage(communityId: DemoCommunity.hiking.id),
  );

  pageGolden(
    'channels_none',
    core: () => signedIn(
      TestCommunities(
        views: [communityIn(const CommunityState.member(), channels: const [])],
      ),
    ),
    page: () => const CommunityPage(communityId: hiking),
  );

  // An answer of the server got lost, and the user was muted meanwhile.
  pageGolden(
    'channels_not_sent',
    core: () {
      final now = communities();
      final messages = [
        talk.incoming('meet', '周六早上八点，老地方见。', sender: talk.ada),
        talk.outgoing(
          'unsure',
          '我晚到十分钟，你们先走。',
          sending: const SendState.failed(error: talk.unsure),
        ),
        talk.outgoing(
          'refused',
          '',
          content: const MessageContent.file(
            file: AttachmentInfo(
              name: '保险单.pdf',
              state: AttachmentState.local(),
            ),
          ),
          sending: failed('USIR_MEDIA_NOT_ALLOWED'),
        ),
      ];
      messages.forEach(now.inside.channels['general']!.receive);
      return signedIn(now);
    },
    page: () => const CommunityPage(communityId: hiking),
    act: settle,
  );

  pageGolden(
    'channels_kept',
    core: demoCore,
    page: () => CommunityPage(communityId: DemoCommunity.removed.id),
    act: (tester) => tapOn(tester, key('outside.kept')),
  );

  testWidgets('opens the first channel to chat in, and the others from above', (
    tester,
  ) async {
    await pumpPage(tester, signedIn(communities()), page);
    expect(messageIn('general'), findsOneWidget);
    for (final channel in ['announcements', 'files', 'trips', 'general']) {
      await tapOn(tester, key('channel.$channel'));
      // Some open the community first.
      await settle(tester);
      expect(messageIn(channel), findsOneWidget);
      expect(find.textContaining(' 里'), findsOneWidget);
    }
  });

  testWidgets('opens the channel that it is asked for', (tester) async {
    await pumpPage(
      tester,
      signedIn(communities()),
      const CommunityPage(communityId: hiking, channel: 'trips'),
    );
    expect(messageIn('trips'), findsOneWidget);
    // One that is gone by now does no harm.
    await pumpPage(
      tester,
      signedIn(communities()),
      const CommunityPage(communityId: hiking, channel: 'gone'),
    );
    expect(messageIn('general'), findsOneWidget);
  });

  testWidgets('opens at the message that it is asked for, once', (
    tester,
  ) async {
    final now = communities();
    now.inside.channels['trips'] = MockConversation(
      'room-trips',
      items: talk.chatter(200),
      state: talk.unread(3),
    );
    await pumpPage(
      tester,
      signedIn(now),
      const ChannelsPage(communityId: hiking, channel: 'trips', message: '90'),
    );
    await settle(tester);
    expect(talk.bubble('90').hitTestable(), findsOneWidget);
    // Whoever comes back to the channel goes on with what is new.
    await tapOn(tester, key('channel.general'));
    expect(messageIn('general'), findsOneWidget);
    expect(find.text('找不到这条消息了'), findsNothing);
    await tapOn(tester, key('channel.trips'));
    expect(talk.bubble('90'), findsNothing);
    expect(talk.bubble('198').hitTestable(), findsOneWidget);
  });

  testWidgets('looks for no message where its channel is gone', (tester) async {
    await pumpPage(
      tester,
      signedIn(communities()),
      const ChannelsPage(communityId: hiking, channel: 'gone', message: '90'),
    );
    expect(messageIn('general'), findsOneWidget);
    expect(find.text('找不到这条消息了'), findsNothing);
  });

  testWidgets('keeps what the user was writing in a channel', (tester) async {
    await pumpPage(tester, signedIn(communities()), page);
    await typeInto(tester, find.byType(TextField), '周六早上');
    await tapOn(tester, key('channel.trips'));
    expect(find.text('周六早上'), findsNothing);
    await tapOn(tester, key('channel.general'));
    expect(find.text('周六早上'), findsOneWidget);
  });

  testWidgets('shows names that the owner chose on one line', (tester) async {
    await pumpPage(
      tester,
      signedIn(
        communities(
          inside: [
            channelIn('general', '综合\n聊天\u202e'),
            // A letter that shows nothing.
            channelIn('blank', '\u3164'),
          ],
        ),
      ),
      page,
    );
    expect(find.text('综合 聊天'), findsOneWidget);
    expect(find.text('没有名字的频道'), findsOneWidget);
  });

  testWidgets('says how much is unread in each channel', (tester) async {
    final now = communities(inside: channels(unread: 3));
    await pumpPage(tester, signedIn(now), page);
    CountBadge badge() => tester.widget(
      find.descendant(
        of: key('channel.trips'),
        matching: find.byType(CountBadge),
      ),
    );
    expect(find.byType(CountBadge), findsOneWidget);
    expect(badge().count, 3);
    expect(badge().quiet, isFalse);
    expect(find.bySemanticsLabel(RegExp('活动.*3 条未读', dotAll: true)), findsOne);

    await now.inside.setMuted(muted: true);
    await settle(tester);
    expect(badge().quiet, isTrue);
  });

  testWidgets('goes to another channel when this one is deleted', (
    tester,
  ) async {
    final now = communities(role: CommunityRole.owner);
    await pumpPage(tester, signedIn(now), page);
    await tapOn(tester, key('channel.trips'));
    // Another one that goes takes nothing away from the user.
    await now.inside.change(
      change: const CommunityChange.removeChannel(key: 'general'),
    );
    await settle(tester);
    expect(messageIn('trips'), findsOneWidget);
    expect(find.byType(SnackBar), findsNothing);

    await now.inside.change(
      change: const CommunityChange.addChannel(name: '新人'),
    );
    await now.inside.change(
      change: const CommunityChange.removeChannel(key: 'trips'),
    );
    await settle(tester);
    expect(messageIn('trips'), findsNothing);
    expect(find.text('频道“活动”已经没有了'), findsOneWidget);
    expect(
      tester.widget<ChannelTabs>(find.byType(ChannelTabs)).current,
      startsWith('mock-channel'),
    );
  });

  testWidgets('takes a new channel in, and new names and another order', (
    tester,
  ) async {
    final now = communities(role: CommunityRole.owner);
    await pumpPage(tester, signedIn(now), page);
    await now.inside.change(
      change: const CommunityChange.addChannel(name: '新人'),
    );
    await now.inside.change(
      change: const CommunityChange.renameChannel(key: 'general', name: '闲聊'),
    );
    await now.inside.change(
      change: const CommunityChange.moveChannel(key: 'general', position: 3),
    );
    await settle(tester);
    // Still where the user was.
    expect(messageIn('general'), findsOneWidget);
    expect(find.text('闲聊'), findsOneWidget);
    expect(find.text('综合聊天'), findsNothing);
    await tapOn(tester, find.text('新人'));
    expect(messageIn('general'), findsNothing);
  });

  testWidgets('says what the user waits for, and lets them in by itself', (
    tester,
  ) async {
    const waiting = ChannelAccess.waiting(wait: ChannelWait.forAdmin());
    final now = communities(inside: channels(access: waiting));
    for (final channel in ['announcements', 'files']) {
      now.inside.channels[channel] = MockConversation(
        'room-$channel',
        state: talk.closed(const NoSendReason.notInChannel()),
      );
    }
    change(
      now,
      'general',
      (channel) => MockCommunity.copyChannel(
        channel,
        access: ChannelAccess.waiting(
          wait: ChannelWait.chat(
            fallbackAtMs: before(-const Duration(days: 1)),
          ),
        ),
      ),
    );
    now.inside.channels['general'] = MockConversation(
      'room-general',
      state: talk.closed(const NoSendReason.notInChannel()),
    );
    await pumpPage(tester, signedIn(now), page);
    expect(find.text('还没有进入这个频道'), findsOneWidget);
    expect(find.textContaining('等到 2026年7月2日 14:30'), findsOneWidget);
    expect(find.byType(TextField), findsNothing);

    await tapOn(tester, key('channel.announcements'));
    expect(find.text('还看不到群公告'), findsOneWidget);
    expect(find.textContaining('以前的群公告交给你'), findsOneWidget);
    await tapOn(tester, key('channel.files'));
    expect(find.text('还看不到群文件'), findsOneWidget);
    expect(find.textContaining('以前的群文件交给你'), findsOneWidget);

    await tapOn(tester, key('channel.general'));
    change(
      now,
      'general',
      (channel) => MockCommunity.copyChannel(
        channel,
        access: const ChannelAccess.joined(history: HistoryAccess.full()),
      ),
    );
    now.inside.channels['general']!
      ..current = const ConversationState(
        unread: 0,
        unreadMentions: 0,
        mute: MuteState(muted: false),
        mayMentionEveryone: false,
        otherAccounts: [],
      )
      ..receive(talk.incoming('first', '欢迎'));
    await settle(tester);
    expect(find.text('欢迎'), findsOneWidget);
    expect(find.text('还没有进入这个频道'), findsNothing);
    expect(find.byType(TextField), findsOneWidget);
  });

  testWidgets('opens a channel as soon as the server has made it', (
    tester,
  ) async {
    final now = communities(
      inside: [channelIn('general', '综合聊天', created: false)],
    );
    await pumpPage(tester, signedIn(now), page);
    expect(find.text('这个频道还没有准备好'), findsOneWidget);
    change(now, 'general', (channel) => channelIn(channel.key, channel.name));
    now.inside.channels['general'] = MockConversation(
      'room-general',
      items: [talk.item(talk.incoming('first', '欢迎'))],
    );
    await settle(tester);
    expect(find.text('欢迎'), findsOneWidget);
  });

  testWidgets('explains what is wrong with the server', (tester) async {
    await pumpPage(
      tester,
      signedIn(
        communities(
          hints: const [
            CommunityHint.serverUnreachable(),
            CommunityHint.serviceDevice(),
          ],
        ),
      ),
      page,
    );
    await tapOn(tester, key('channels.serverDown'));
    expect(find.textContaining('要等它恢复'), findsOneWidget);
    await tapOn(tester, key('dialog.ok'));
    await tapOn(tester, key('channels.serviceDevice'));
    expect(find.textContaining('App 不给它密钥'), findsOneWidget);
    await tapOn(tester, key('dialog.ok'));
    // The members go on talking to each other.
    expect(messageIn('general'), findsOneWidget);
    expect(find.byType(TextField), findsOneWidget);
  });

  testWidgets('has room for all that is wrong on the smallest phone', (
    tester,
  ) async {
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = smallPhone
      ..padding = const FakeViewPadding(top: 47, bottom: 34);
    tester.platformDispatcher.textScaleFactorTestValue = largeText;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    final now = communities(
      hints: const [
        CommunityHint.serverUnreachable(),
        CommunityHint.serviceDevice(),
      ],
    );
    close(now.inside, dissolvesAtMs: dissolution);
    await pumpPage(tester, signedIn(now), page);

    // The next one shows that there is more, and the others come by scrolling.
    final below = tester.getTopLeft(find.byType(ChannelTabs)).dy;
    double top(String name) => tester.getTopLeft(key('channels.$name')).dy;
    expect(top('serverDown'), lessThan(below - Gaps.l));
    await tester.drag(key('channels.closing'), const Offset(0, -400));
    await settle(tester);
    expect(top('serviceDevice'), lessThan(below - Gaps.l));
    await tester.tap(key('channels.serviceDevice'));
    await settle(tester);
    expect(find.textContaining('App 不给它密钥'), findsOneWidget);
  });

  testWidgets('keeps the open channel in sight when the phone turns', (
    tester,
  ) async {
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = const Size(780, 360);
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    await pumpPage(tester, signedIn(communities()), page);
    await tapOn(tester, key('channel.files'));
    void inSight() => expect(
      tester
          .getRect(find.byType(ChannelTabs))
          .intersect(tester.getRect(key('channel.files'))),
      tester.getRect(key('channel.files')),
    );
    inSight();
    tester.view.physicalSize = smallPhone;
    await settle(tester);
    inSight();
    tester.platformDispatcher.textScaleFactorTestValue = 2;
    await settle(tester);
    inSight();
    expect(messageIn('files'), findsOneWidget);
  });

  testWidgets('has more room for the name of a channel in larger text', (
    tester,
  ) async {
    tester.view
      ..devicePixelRatio = 1
      ..physicalSize = smallPhone;
    tester.platformDispatcher.textScaleFactorTestValue = largeText;
    addTearDown(tester.view.reset);
    addTearDown(tester.platformDispatcher.clearAllTestValues);
    await pumpPage(tester, signedIn(communities()), page);
    expect(showsWhole(tester, '综合聊天'), isTrue);
  });

  testWidgets('warns of accounts that are only in a channel', (tester) async {
    final accounts = [for (var i = 1; i <= 12; i++) '@stranger$i:hs.test'];
    final now = communities(
      hints: [CommunityHint.outsiders(userIds: accounts)],
      role: CommunityRole.admin,
    );
    await pumpPage(tester, signedIn(now), page);
    await tapOn(tester, key('channels.outsiders'));
    expect(find.textContaining('请问问服务器的运营者。'), findsOneWidget);
    // One of the communities can have thousands of them.
    expect(find.textContaining('@stranger10:hs.test'), findsOneWidget);
    expect(find.textContaining('@stranger11:hs.test'), findsNothing);
    expect(find.textContaining('还有 2 个账号'), findsOneWidget);
    await tapOn(tester, key('dialog.ok'));
  });

  testWidgets('says in every channel that the community is being closed', (
    tester,
  ) async {
    final now = communities(role: CommunityRole.admin);
    await pumpPage(tester, signedIn(now), page);
    expect(key('channels.closing'), findsNothing);
    expect(find.byType(TextField), findsOneWidget);

    close(now.inside, dissolvesAtMs: dissolution);
    await settle(tester);
    for (final channel in ['general', 'trips', 'announcements', 'files']) {
      await tapOn(tester, key('channel.$channel'));
      await settle(tester);
      expect(
        find.descendant(
          of: key('channels.closing'),
          matching: find.text('服务器的运营者正在关闭这个社群，2026年7月8日 14:30 解散，在那之前可能撤销'),
        ),
        findsOneWidget,
      );
      // What was written before is there, and nobody adds to it.
      expect(messageIn(channel), findsOneWidget);
      expect(find.byType(TextField), findsNothing);
      expect(
        find.text(channel == 'files' ? '社群正在关闭，不能再上传群文件' : '社群正在关闭，不能再发言'),
        findsOneWidget,
      );
    }

    // The operator takes it back.
    close(now.inside, dissolvesAtMs: null);
    await settle(tester);
    expect(key('channels.closing'), findsNothing);
    for (final channel in ['announcements', 'general']) {
      await tapOn(tester, key('channel.$channel'));
      expect(find.byType(TextField), findsOneWidget);
    }
  });

  testWidgets('has a field for announcements only for those who may', (
    tester,
  ) async {
    final now = communities();
    now.inside.channels['announcements']!.current = talk.closed(
      const NoSendReason.adminsOnly(),
    );
    await pumpPage(tester, signedIn(now), page);
    await tapOn(tester, key('channel.announcements'));
    expect(find.byType(TextField), findsNothing);
    expect(find.textContaining('只有群主和管理员'), findsOneWidget);

    await pumpPage(
      tester,
      signedIn(communities(role: CommunityRole.admin)),
      page,
    );
    await tapOn(tester, key('channel.announcements'));
    expect(find.text('发群公告'), findsOneWidget);
    // Nobody writes into the files.
    await tapOn(tester, key('channel.files'));
    expect(find.byType(TextField), findsNothing);
  });

  testWidgets('leads from a message to its sender', (tester) async {
    final now = communities();
    now.inside.channels['general']!.receive(
      talk.incoming('other', '你好', sender: talk.ben),
    );
    await pumpPage(tester, signedIn(now), page);
    await tapOn(tester, key('sender.ada'));
    expect(find.byType(MemberPage), findsOneWidget);
    expect(find.text('群主'), findsOneWidget);
    await goBack(tester);
    // Somebody who left meanwhile.
    await tapOn(tester, key('sender.ben'));
    expect(find.text('已经不在这个社群里'), findsOneWidget);
  });

  testWidgets('says why a message of the user did not go', (tester) async {
    for (final (code, state, why, button) in [
      (talk.unsure.code, '可能已发出', '别人可能会看到两条', '再发一次'),
      for (final refused in [
        'M_FORBIDDEN',
        'USIR_MATRIX_OUTSIDE_COMMUNITY',
        'USIR_MEDIA_NOT_ALLOWED',
      ])
        (refused, '发送失败', '可能已经不在这个社群里', '重试'),
    ]) {
      final now = communities();
      now.inside.channels['general']!.receive(
        talk.outgoing('own', '在路上了', sending: failed(code)),
      );
      await pumpPage(tester, signedIn(now), page);
      expect(find.text(state), findsOneWidget, reason: code);
      expect(find.textContaining(why), findsOneWidget, reason: code);
      expect(find.text(button), findsOneWidget, reason: code);
    }
  });

  testWidgets('says that a message of the user is still there', (tester) async {
    final now = communities();
    const error = UsirError(
      kind: ErrorKind.forbidden,
      code: 'M_FORBIDDEN',
      message: 'mock error for tests',
    );
    now.inside.channels['general']!.receive(
      talk.outgoing(
        'stays',
        'stays',
        sending: const SendState.notRecalled(error: error),
      ),
    );
    await pumpPage(tester, signedIn(now), page);
    expect(find.textContaining('没有撤回，大家还看得到。现在不能这样做'), findsOneWidget);
    // The user can try it once more, and was sure before.
    await tapOn(tester, key('message.recallAgain'));
    expect(talk.bubble('stays'), findsNothing);
    expect(find.text('你撤回了一条消息'), findsOneWidget);

    // Whoever cannot write there any more cannot take anything back there.
    now.inside.channels['general']!.receive(
      talk
          .outgoing(
            'muted',
            'muted',
            sending: const SendState.notRecalled(error: error),
          )
          .copy(actions: const []),
    );
    await settle(tester);
    expect(talk.bubble('muted'), findsOneWidget);
    expect(key('message.recallAgain'), findsNothing);
  });

  testWidgets('leads from a message to a report about it', (tester) async {
    final now = communities();
    await pumpPage(tester, signedIn(now), page);
    await tester.longPress(talk.bubble('general-1'));
    await settle(tester);
    await tapOn(tester, find.byIcon(Icons.flag_outlined));
    final report = tester.widget<ReportPage>(find.byType(ReportPage));
    expect(
      report.subject.target,
      const ReportTarget.message(
        message: ChannelMessage(channel: 'general', messageId: 'general-1'),
      ),
    );
    expect(find.text('在 general 里'), findsOneWidget);
  });

  testWidgets('leads from what the operator deleted to why', (tester) async {
    final now = communities();
    final general = now.inside.channels['general']!;
    for (final id in ['gone', 'kept']) {
      general.receive(talk.outgoing(id, id));
    }
    general
      ..deleteByOperator('gone', reason: ReportReason.scam)
      ..deleteByOperator('kept', encrypted: true, message: '收了押金就不见了。');
    await pumpPage(tester, signedIn(now), page);
    await tapOn(tester, key('why.gone'));
    expect(find.byType(DeletionPage), findsOneWidget);
    expect(find.text('诈骗'), findsOneWidget);
    await goBack(tester);
    await tapOn(tester, key('message.why'));
    expect(find.text('收了押金就不见了。'), findsOneWidget);
  });

  testWidgets('leads to the operators from what is left of a community', (
    tester,
  ) async {
    final now = communities();
    now.inside.out(const CommunityState.removed(byOperator: false));
    await pumpPage(tester, signedIn(now), page);
    await tapOn(tester, key('outside.kept'));
    await tester.longPress(talk.bubble('general-1'));
    await settle(tester);
    await tapOn(tester, find.byIcon(Icons.flag_outlined));
    final report = tester.widget<OperatorReportPage>(
      find.byType(OperatorReportPage),
    );
    expect(
      report.subject.target(messages: report.messages),
      const OperatorReportTarget.community(
        communityId: hiking,
        messages: [ChannelMessage(channel: 'general', messageId: 'general-1')],
      ),
    );
  });

  testWidgets('says why a channel does not open, and tries again', (
    tester,
  ) async {
    final now = communities()..openError = offline;
    await pumpPage(tester, signedIn(now), page);
    expect(messageIn('general'), findsNothing);
    // The others are still in reach.
    expect(key('channel.trips'), findsOneWidget);
    now.openError = null;
    await tapOn(tester, key('page.retry'));
    expect(messageIn('general'), findsOneWidget);
  });

  testWidgets('leaves the channels with the user who is removed', (
    tester,
  ) async {
    final now = communities();
    await pumpPage(tester, signedIn(now), page);
    now.inside.out(const CommunityState.removed(byOperator: false));
    for (final conversation in now.inside.channels.values) {
      conversation.current = talk.closed(const NoSendReason.notInChannel());
    }
    await settle(tester);
    expect(find.byType(OutsidePage), findsOneWidget);

    // What was in them is still there to read, and that is all.
    await tapOn(tester, key('outside.kept'));
    expect(find.byType(ChannelsPage), findsOneWidget);
    expect(messageIn('general'), findsOneWidget);
    expect(find.textContaining('只有留在手机上的内容'), findsOneWidget);
    expect(key('channels.profile'), findsNothing);
    expect(key('sender.ada'), findsNothing);
    await tapOn(tester, key('channel.files'));
    await settle(tester);
    expect(messageIn('files'), findsOneWidget);
    expect(find.textContaining('只有留在手机上的内容'), findsOneWidget);
  });

  testWidgets('says below the title who can read what is written', (
    tester,
  ) async {
    await pumpPage(tester, signedIn(communities()), page);
    expect(find.textContaining('端到端加密'), findsOneWidget);
    await pumpPage(
      tester,
      signedIn(communities(joinMode: JoinMode.open)),
      page,
    );
    expect(find.textContaining('任何人可加入，内容不加密'), findsOneWidget);
    await tapOn(tester, key('channels.profile'));
    expect(find.byType(CommunityProfilePage), findsOneWidget);
  });
}
