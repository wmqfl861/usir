// SPDX-License-Identifier: AGPL-3.0-only

// What the tests of the pages for private chats share.

import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/chats.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/security.dart';
import 'package:usir_app/core_api/generated/api/settings.dart';
import 'package:usir_app/core_api/mock/mock_chats.dart';
import 'package:usir_app/core_api/mock/mock_reports.dart';
import 'package:usir_app/core_api/mock/mock_security.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';

import '../../support/page_goldens.dart';

export '../../support/opened_page.dart';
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
  MockReportsApi? reports,
  String? ownName = '小雨',
}) => MockUsirApp(
  phone: MockPhone(
    session: SessionState(phase: phase, userId: me),
    profile: OwnProfile(userId: me, name: ownName),
  ),
  chats: chats,
  links: links,
  security: security,
  reports: reports,
);

/// What the phone knows about who [user] is. What can be confirmed goes by
/// the name [shown], and [scanned] says that the user scanned another one.
ContactIdentity identityOf(
  ContactIdentityState state, {
  String? user = ada,
  AccountKind kind = AccountKind.regular,
  bool verified = false,
  bool scanned = false,
  String shown = 'now',
  String? detail,
}) => ContactIdentity(
  userId: user,
  kind: kind,
  state: state,
  verifiedInPerson: verified,
  linkMismatch: false,
  notAsScanned: scanned,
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

/// Nothing is wrong with it but that the user scanned another one.
const notScanned = ContactIdentityState.changed(
  change: IdentityChange.notAsScanned(),
  wasVerifiedInPerson: false,
);

/// A private chat with [ada].
ChatSummary chatWith({
  String id = 'chat',
  String? name = 'Ada',
  String? user = ada,
  ChatState state = ChatState.active,
  ChatEnd? ended,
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
  ended: ended,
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

/// Has the servers tell [app] about the account of [peer], which is on another
/// server and handed on its [link].
void knowPeer(
  MockUsirApp app, {
  required String link,
  required MockUsirApp peer,
}) {
  final user = peer.phone.session.value.userId!;
  app.links[link] = LinkTarget.user(
    userId: user,
    serverName: user.split(':').last,
    askFirst: true,
  );
  app.securityApi.contacts[ContactRef.user(userId: user)] = identityOf(
    const ContactIdentityState.fine(),
    user: user,
  );
}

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

/// Private chats that answer only after the list has changed, as the real core
/// library may do.
class LateChats extends MockChatsApi {
  LateChats({super.chats});

  /// What the answers wait for.
  final answer = Completer<void>();

  /// The answer to everything, if anything. Then nothing changes.
  UsirError? error;

  Future<void> _late(Future<void> Function() act) async {
    final error = this.error;
    if (error == null) await act();
    await answer.future;
    if (error != null) throw error;
  }

  @override
  Future<String> startChat({required NewChat chat}) async {
    late String id;
    await _late(() async => id = await super.startChat(chat: chat));
    return id;
  }

  @override
  Future<void> acceptRequest({required String chatId, required bool hideIp}) =>
      _late(() => super.acceptRequest(chatId: chatId, hideIp: hideIp));

  @override
  Future<void> declineRequest({required String chatId}) =>
      _late(() => super.declineRequest(chatId: chatId));

  @override
  Future<void> deleteChat({required String chatId}) =>
      _late(() => super.deleteChat(chatId: chatId));

  /// A request that waits for the user's answer goes with it.
  @override
  Future<void> blockPeer({required String chatId}) => _late(() async {
    await super.blockPeer(chatId: chatId);
    final chat = chats.firstWhere((chat) => chat.chatId == chatId);
    if (chat.state == ChatState.incoming) {
      await super.declineRequest(chatId: chatId);
    }
  });

  @override
  Future<void> unblockPeer({required String chatId}) =>
      _late(() => super.unblockPeer(chatId: chatId));
}

/// Private chats that never answer, as while the core library starts.
class SilentChats extends MockChatsApi {
  @override
  Stream<List<ChatListDiff>> chatList() => _nothing();

  @override
  Stream<List<BlockedAccount>> blockedAccounts() => _nothing();

  static Stream<T> _nothing<T>() => Stream<T>.multi((_) {});
}
