// SPDX-License-Identifier: AGPL-3.0-only

// The servers can take some time to answer. What the user opens meanwhile, by a
// notification or a link, stays in front of them, and the page that waited goes
// on below.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/conversation.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_conversation.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/features/messages/choose_peer_page.dart';
import 'package:usir_app/features/messages/compose_request_page.dart';
import 'package:usir_app/features/messages/contact_page.dart';
import 'package:usir_app/features/messages/private_chat_page.dart';
import 'package:usir_app/features/messages/request_page.dart';
import 'package:usir_app/features/messages/start_chat_page.dart';

import 'pages.dart';

void main() {
  const chat = PrivateChatPage(chatId: 'chat');

  /// Opens [page], and something else once the user has done [act] there.
  /// Then the answer comes, and the user goes back.
  Future<void> answered(
    WidgetTester tester,
    LateChats chats, {
    required Widget page,
    required Future<void> Function() act,
    MockSecurityApi? security,
  }) async {
    await pumpPage(tester, signedIn(chats, security: security), page);
    await act();
    await goOnMeanwhile(tester, chats.answer);
  }

  /// Chats with a request that waits for the user.
  LateChats requested() => LateChats(
    chats: [chatWith(state: ChatState.incoming, request: requestOf())],
  );

  testWidgets('accepting a request', (tester) async {
    await answered(
      tester,
      requested(),
      page: const RequestPage(chatId: 'chat'),
      act: () => tapOn(tester, key('request.accept')),
    );
    expect(find.byType(PrivateChatPage), findsOneWidget);
    await goBack(tester);
    expect(belowPage, findsOneWidget);
  });

  testWidgets('declining a request', (tester) async {
    await answered(
      tester,
      requested(),
      page: const RequestPage(chatId: 'chat'),
      act: () => tapOn(tester, key('request.decline')),
    );
    expect(belowPage, findsOneWidget);
  });

  testWidgets('blocking who sent one', (tester) async {
    await answered(
      tester,
      requested(),
      page: const RequestPage(chatId: 'chat'),
      act: () async {
        await tapOn(tester, key('request.block'));
        await tapOn(tester, agree);
      },
    );
    expect(belowPage, findsOneWidget);
  });

  testWidgets('sending a request', (tester) async {
    await answered(
      tester,
      LateChats(),
      page: const ComposeRequestPage(
        target: ChatTarget.user(userId: ada),
        userId: ada,
      ),
      act: () => tapOn(tester, key('compose.send')),
    );
    expect(find.byType(PrivateChatPage), findsOneWidget);
    await goBack(tester);
    expect(belowPage, findsOneWidget);
  });

  testWidgets('sending one from the page that asks whom', (tester) async {
    await answered(
      tester,
      LateChats(),
      page: const StartChatPage(),
      act: () async {
        await typeInto(tester, key('start.input'), ada);
        await tapOn(tester, key('start.next'));
        await tapOn(tester, key('compose.send'));
      },
    );
    expect(find.byType(PrivateChatPage), findsOneWidget);
    // That page is gone with the one for the request.
    await goBack(tester);
    expect(belowPage, findsOneWidget);
  });

  testWidgets('deleting a chat', (tester) async {
    await answered(
      tester,
      LateChats(chats: [chatWith()]),
      page: chat,
      act: () async {
        await tapOn(tester, key('chat.info'));
        await tapOn(tester, key('info.delete'));
        await tapOn(tester, agree);
      },
    );
    // The chat's own page is gone with it.
    expect(belowPage, findsOneWidget);
  });

  testWidgets('choosing the peer', (tester) async {
    final chats = LateChats(
      chats: [
        chatWith(name: null, user: null, alerts: [ChatAlert.peerChoiceNeeded]),
      ],
    );
    chats.conversations['chat'] = _LateConversation(chats.answer);
    await answered(
      tester,
      chats,
      page: const ChoosePeerPage(chatId: 'chat'),
      act: () async {
        await tapOn(tester, key('choose.$ada'));
        await tapOn(tester, agree);
      },
    );
    expect(belowPage, findsOneWidget);
  });

  testWidgets('confirming who the peer is', (tester) async {
    final chats = LateChats(
      chats: [
        chatWith(alerts: [ChatAlert.identityChanged]),
      ],
    );
    await answered(
      tester,
      chats,
      page: const ContactPage(chatId: 'chat'),
      act: () async {
        await tapOn(tester, key('contact.confirm'));
        await tapOn(tester, agree);
      },
      security: _LateSecurity(chats.answer),
    );
    expect(belowPage, findsOneWidget);
  });
}

/// A chat that came back without its peer, whom the user chooses.
class _LateConversation extends MockConversation {
  _LateConversation(this._answer)
    : super(
        'chat',
        state: const ConversationState(
          unread: 0,
          unreadMentions: 0,
          mute: MuteState(muted: false),
          mayMentionEveryone: false,
          otherAccounts: [RoomAccount(userId: ada, name: 'Ada')],
        ),
      );

  final Completer<void> _answer;

  @override
  Future<void> choosePeer({required String userId}) => _answer.future;
}

/// The peer has another encryption identity, and confirming that takes time.
class _LateSecurity extends MockSecurityApi {
  _LateSecurity(this._answer)
    : super(
        contacts: {const ContactRef.chat(chatId: 'chat'): identityOf(wasReset)},
      );

  final Completer<void> _answer;

  @override
  Future<ContactIdentity> confirmContact({
    required ContactRef contact,
    required String shown,
  }) async {
    await _answer.future;
    return super.confirmContact(contact: contact, shown: shown);
  }
}
