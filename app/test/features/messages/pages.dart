// SPDX-License-Identifier: AGPL-3.0-only

// What the tests of the pages for private chats share.

import 'dart:async';

import 'package:clock/clock.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/shell/navigation.dart';
import 'package:usir_app/shell/usir_shell.dart';

import '../../support/page_goldens.dart';
import '../../support/taps.dart';

export '../../support/taps.dart';

/// The account in these tests.
const me = '@ume:usir.test';

/// Two accounts of other people.
const ada = '@uada:usir.test';
const ben = '@uben:other.test';

/// A mock core with the account [me] signed in.
MockUsirApp signedIn(
  MockChatsApi chats, {
  SessionPhase phase = SessionPhase.signedIn,
  Map<String, LinkTarget>? links,
  MockSecurityApi? security,
}) => MockUsirApp(
  session: SessionState(phase: phase, userId: me),
  chats: chats,
  links: links,
  security: security,
);

/// What the phone knows about who [user] is. What can be confirmed goes by
/// the name [shown].
ContactIdentity identityOf(
  ContactIdentityState state, {
  String? user = ada,
  AccountKind kind = AccountKind.regular,
  bool verified = false,
  String shown = 'now',
  String? detail,
}) => ContactIdentity(
  userId: user,
  kind: kind,
  state: state,
  verifiedInPerson: verified,
  linkMismatch: false,
  shown: switch (state) {
    ContactIdentityState_Changed() ||
    ContactIdentityState_Unconfirmed() => shown,
    _ => null,
  },
  detail: detail,
);

/// Another encryption identity than the phone knew.
const wasReset = ContactIdentityState.changed(
  change: IdentityChange.reset(),
  wasVerifiedInPerson: false,
);

/// A private chat with [ada].
ChatSummary chatWith({
  String id = 'chat',
  String? name = 'Ada',
  String? user = ada,
  ChatState state = ChatState.active,
  ChatRequest? request,
  ChatPreview? last,
  int unread = 0,
  bool muted = false,
  bool blocked = false,
  List<ChatAlert> alerts = const [],
}) => ChatSummary(
  chatId: id,
  peerName: name,
  peerUserId: user,
  state: state,
  request: request,
  lastMessage: last,
  unreadCount: unread,
  muted: muted,
  blocked: blocked,
  alerts: alerts,
);

/// A request for a private chat, sent an hour before the pictures.
ChatRequest requestOf({String? note, String? community}) => ChatRequest(
  note: note,
  sourceCommunityId: community,
  sentAtMs: pictureTime
      .subtract(const Duration(hours: 1))
      .millisecondsSinceEpoch,
);

/// Shows [page] of the app in Chinese, on top of another page, at
/// [pictureTime].
Future<void> pumpPage(WidgetTester tester, UsirApp core, Widget page) =>
    withClock(Clock.fixed(pictureTime), () async {
      await tester.pumpWidget(
        UsirShell(
          // A new state every time.
          key: UniqueKey(),
          core: core,
          locale: const Locale('zh'),
          home: Scaffold(
            body: Builder(
              builder: (context) => Center(
                child: TextButton(
                  onPressed: () => openPage<void>(context, page),
                  child: const Text('below'),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('below'));
      await settle(tester);
    });

/// The page below the one that [pumpPage] shows: it is there once that one
/// is closed.
final belowPage = find.text('below');

/// Finds widgets by how the text of their key starts, where the mock core
/// numbers the rest as it likes.
Finder keyStarting(String start) => find.byWidgetPredicate(
  (widget) => switch (widget.key) {
    ValueKey<String>(:final value) => value.startsWith(start),
    _ => false,
  },
);

/// The button of a question that agrees, and the one that does not.
final agree = key('dialog.confirm');
final refuse = find.text('取消');

/// The settings of the chat [chatId] as they are now.
Future<ChatSettings> settingsOf(
  WidgetTester tester,
  MockChatsApi chats, {
  String chatId = 'chat',
}) async {
  ChatSettings? found;
  final subscription = chats
      .chatSettings(chatId: chatId)
      .listen((settings) => found = settings);
  // Waiting for the stream itself, as with `first`, does not end in a
  // widget test: what ends it runs outside of the test's clock.
  await tester.pump();
  unawaited(subscription.cancel());
  return found!;
}

/// Private chats that never answer, as while the core library starts.
class SilentChats extends MockChatsApi {
  @override
  Stream<List<ChatListDiff>> chatList() => _nothing();

  @override
  Stream<List<BlockedAccount>> blockedAccounts() => _nothing();

  static Stream<T> _nothing<T>() => Stream<T>.multi((_) {});
}
