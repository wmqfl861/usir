// SPDX-License-Identifier: AGPL-3.0-only

@TestOn('linux')
library;

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/core_api/mock/mock_support.dart';
import 'package:usir_app/features/common/common.dart';
import 'package:usir_app/features/messages/choose_peer_page.dart';

import '../../support/page_goldens.dart';
import 'pages.dart';

const _page = ChoosePeerPage(chatId: 'chat');

/// Another account with the same name.
const _alias = '@uada2:other.test';

/// Private chats with one that came back without its peer.
MockChatsApi _chats({
  List<RoomAccount> accounts = const [
    RoomAccount(userId: ada, name: 'Ada'),
    RoomAccount(userId: _alias, name: 'Ada'),
    RoomAccount(userId: ben),
  ],
}) =>
    MockChatsApi(
        chats: [
          chatWith(
            name: null,
            user: null,
            alerts: [ChatAlert.peerChoiceNeeded],
          ),
        ],
        names: {ada: 'Ada', _alias: 'Ada'},
      )
      ..conversations['chat'] = MockConversation(
        'chat',
        state: ConversationState(
          unread: 0,
          unreadMentions: 0,
          mute: const MuteState(muted: false),
          mayMentionEveryone: false,
          otherAccounts: accounts,
        ),
      );

/// Private chats of which none can be opened at first.
class _Failing extends MockChatsApi {
  _Failing() : super(chats: [chatWith()]);

  UsirError? error = MockErrors.offline;

  @override
  Future<Conversation> openConversation({required String chatId}) async {
    if (error case final error?) throw error;
    return super.openConversation(chatId: chatId);
  }
}

void main() {
  setUpGoldens();

  pageGolden('choose_peer', page: () => _page, core: () => signedIn(_chats()));

  pageGolden(
    'choose_peer_confirm',
    page: () => _page,
    core: () => signedIn(_chats()),
    act: (tester) => tapOn(tester, key('choose.$_alias')),
  );

  testWidgets('the user chooses the peer', (tester) async {
    final chats = _chats();
    await pumpPage(tester, signedIn(chats), _page);
    // The account is part of the question: the names are the same.
    await tapOn(tester, key('choose.$_alias'));
    expect(find.textContaining('Ada\n$_alias\n'), findsOneWidget);
    await tapOn(tester, refuse);
    expect(chats.chats.single.peerUserId, isNull);
    expect(key('choose.$_alias'), findsOneWidget);

    await tapOn(tester, key('choose.$ada'));
    await tapOn(tester, agree);
    expect(chats.chats.single.peerUserId, ada);
    expect(chats.chats.single.alerts, isEmpty);
    // Back to the chat, which goes on.
    expect(belowPage, findsOneWidget);
    expect(find.text('已选定，可以继续聊了'), findsOneWidget);
  });

  testWidgets('an account that left cannot be chosen', (tester) async {
    final chats = _chats();
    await pumpPage(tester, signedIn(chats), _page);
    await tapOn(tester, key('choose.$ada'));
    // It leaves while the user reads the question.
    final conversation = chats.conversations['chat']!;
    final state = conversation.current;
    conversation.current = ConversationState(
      noSend: state.noSend,
      unread: 0,
      unreadMentions: 0,
      mute: state.mute,
      mayMentionEveryone: false,
      otherAccounts: state.otherAccounts.skip(1).toList(),
    );
    await tapOn(tester, agree);
    expect(find.text('这个账号已经不在这段私聊里了。'), findsOneWidget);
    expect(key('choose.$ada'), findsNothing);
    expect(key('choose.$_alias'), findsOneWidget);
    expect(chats.chats.single.peerUserId, isNull);
  });

  testWidgets('says so when there is nothing to choose', (tester) async {
    await pumpPage(tester, signedIn(MockChatsApi(chats: [chatWith()])), _page);
    expect(find.text('对方已经选定了'), findsOneWidget);
  });

  testWidgets('tries again when the chat does not open', (tester) async {
    final chats = _Failing();
    await pumpPage(tester, signedIn(chats), _page);
    expect(find.byType(PageError), findsOneWidget);
    chats.error = null;
    await tapOn(tester, find.text('重试'));
    expect(find.text('对方已经选定了'), findsOneWidget);
  });
}
