// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/demo/demo_core.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/push.dart';
import 'package:usir_app/core_api/mock/mock_push.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/core_api/mock/throwing_core.dart';
import 'package:usir_app/features/account/welcome_page.dart';
import 'package:usir_app/features/communities/community_page.dart';
import 'package:usir_app/features/me/language_page.dart';
import 'package:usir_app/features/messages/private_chat_page.dart';
import 'package:usir_app/shell/home_tabs.dart';

import '../features/account/pages.dart';
import '../support/fake_push.dart';
import '../support/page_goldens.dart';
import '../support/taps.dart';

/// The rooms of the notices, and where they lead.
const _hemiao = '!hemiao';
const _tomas = '!tomas';
const _chat = '!translation-chat';
const _announcements = '!translation-news';
final _translation = DemoCommunity.translation.id;
final _places = {
  _hemiao: const NoticePlace.chat(chatId: 'demo-chat-hemiao'),
  _tomas: const NoticePlace.chat(chatId: 'demo-chat-tomas'),
  _chat: NoticePlace.channel(communityId: _translation, channelId: 'chat'),
  _announcements: NoticePlace.channel(
    communityId: _translation,
    channelId: 'announcements',
  ),
};

/// Says where a notice leads only when the test lets it.
class _SlowPush extends MockPushApi {
  final Map<String, Completer<void>> answers = {};

  @override
  Future<NoticePlace?> placeOf({required String roomId}) async {
    await (answers[roomId] = Completer()).future;
    return super.placeOf(roomId: roomId);
  }
}

/// Fails, as when the account is just being logged out.
class _BrokenPush extends MockPushApi {
  @override
  Future<NoticePlace?> placeOf({required String roomId}) async =>
      throw MockErrors.offline;
}

void main() {
  setUpAll(installThrowingCore);

  /// Starts the app on [core], by default the demo, on a phone that shows
  /// notices.
  Future<FakePush> start(WidgetTester tester, [MockUsirApp? core]) async {
    core ??= demoCore(hasNews: false);
    core.pushApi.places.addAll(_places);
    final push = FakePush();
    await startApp(tester, core, push: push);
    return push;
  }

  /// The user taps the notice about [room].
  Future<void> tapNotice(
    WidgetTester tester,
    FakePush push,
    String room,
  ) async {
    push.tapNotice(room);
    await settle(tester);
  }

  /// The chats that are open, one on top of the other.
  List<String> chats(WidgetTester tester) => [
    for (final page in tester.widgetList<PrivateChatPage>(
      find.byType(PrivateChatPage, skipOffstage: false),
    ))
      page.chatId,
  ];

  /// The channels that communities were opened at, likewise.
  List<String?> channels(WidgetTester tester) => [
    for (final page in tester.widgetList<CommunityPage>(
      find.byType(CommunityPage, skipOffstage: false),
    ))
      page.channel,
  ];

  testWidgets('a notice leads to its chat, on top of the current page', (
    tester,
  ) async {
    final push = await start(tester);
    await tapOn(tester, key('tab.me'));
    await tapOn(tester, key('me.language'));
    await tapNotice(tester, push, _hemiao);
    expect(chats(tester), ['demo-chat-hemiao']);
    await goBack(tester);
    expect(find.byType(LanguagePage), findsOneWidget);

    // Once each.
    await goBack(tester);
    expect(chats(tester), isEmpty);
    await tapNotice(tester, push, _hemiao);
    expect(chats(tester), ['demo-chat-hemiao']);
  });

  testWidgets('a chat that is open does not open again', (tester) async {
    final push = await start(tester);
    await tapNotice(tester, push, _hemiao);
    // The user answers, leaves the app, and gets the next message.
    leaveApp(tester);
    await comeBack(tester);
    await tapNotice(tester, push, _hemiao);
    expect(chats(tester), ['demo-chat-hemiao']);

    await tapNotice(tester, push, _tomas);
    expect(chats(tester), ['demo-chat-hemiao', 'demo-chat-tomas']);
  });

  testWidgets('a notice leads to its channel', (tester) async {
    final push = await start(tester);
    await tapNotice(tester, push, _chat);
    expect(channels(tester), ['chat']);

    // The community is open, but at another channel.
    await tapNotice(tester, push, _announcements);
    expect(channels(tester), ['announcements']);
    await goBack(tester);
    expect(channels(tester), isEmpty);
    expect(find.byType(HomeTabs), findsOneWidget);
  });

  testWidgets('waits for the account', (tester) async {
    final core = MockUsirApp();
    final push = await start(tester, core);
    await tapNotice(tester, push, _hemiao);
    expect(find.byType(WelcomePage), findsOneWidget);
    core.session.value = SessionState(
      phase: SessionPhase.signedIn,
      userId: DemoPerson.me.id,
    );
    await settle(tester);
    expect(chats(tester), ['demo-chat-hemiao']);
  });

  testWidgets('just opens the app where a notice leads nowhere any more', (
    tester,
  ) async {
    final push = await start(tester);
    await tapNotice(tester, push, '!gone');
    expect(find.byType(HomeTabs), findsOneWidget);

    final broken = await start(
      tester,
      MockUsirApp(
        session: const SessionState(
          phase: SessionPhase.signedIn,
          userId: '@a:b',
        ),
        push: _BrokenPush(),
      ),
    );
    await tapNotice(tester, broken, _hemiao);
    expect(chats(tester), isEmpty);
    expect(find.byType(HomeTabs), findsOneWidget);
  });

  testWidgets('goes to the notice that was tapped last', (tester) async {
    final slow = _SlowPush();
    final push = await start(
      tester,
      MockUsirApp(
        session: const SessionState(
          phase: SessionPhase.signedIn,
          userId: '@a:b',
        ),
        chats: demoChatsApi(),
        push: slow,
      ),
    );
    await tapNotice(tester, push, _hemiao);
    await tapNotice(tester, push, _tomas);
    slow.answers[_tomas]!.complete();
    await settle(tester);
    slow.answers[_hemiao]!.complete();
    await settle(tester);
    expect(chats(tester), ['demo-chat-tomas']);
  });
}
