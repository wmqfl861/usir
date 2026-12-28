// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import '../../generated/usir_error_codes.g.dart';
import '../generated/api/chats.dart';
import '../generated/api/conversation.dart';
import '../generated/api/error.dart';
import 'mock_conversation.dart';
import 'mock_support.dart';

/// The errors of private chats that [MockChatsApi] throws besides those of
/// every module ([MockErrors]): the core library's codes
/// (`usir_dm::codes`) and the server's limit of chat requests.
abstract final class MockChatErrors {
  /// A request with a note while "never through the server" is on, without
  /// the user's confirmation that the note goes through the server.
  static const noteUnconfirmed = UsirError(
    kind: ErrorKind.invalidInput,
    code: 'USIR_CHAT_NOTE_UNCONFIRMED',
    message: 'the note needs the confirmation (mock core)',
  );

  /// "Hide IP" without a relay of the account's server.
  static const noRelay = UsirError(
    kind: ErrorKind.forbidden,
    code: 'USIR_CHAT_NO_RELAY',
    message: 'the server has no relay (mock core)',
  );

  /// The chat is not in the state the call needs.
  static const wrongState = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_CHAT_WRONG_STATE',
    message: 'the chat is not in that state (mock core)',
  );

  /// This account blocked the peer.
  static const peerBlocked = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_CHAT_PEER_BLOCKED',
    message: 'this account blocked the peer (mock core)',
  );

  /// No such account, or one that has not set up encryption yet.
  static const peerUnavailable = UsirError(
    kind: ErrorKind.notFound,
    code: 'USIR_CHAT_PEER_UNAVAILABLE',
    message: 'the peer cannot be reached (mock core)',
  );

  /// The peer's identity changed, and the user has not confirmed it.
  static const identityUnconfirmed = UsirError(
    kind: ErrorKind.conflict,
    code: 'USIR_CHAT_IDENTITY_UNCONFIRMED',
    message: "the peer's identity needs the confirmation (mock core)",
  );

  /// The peer is changing its identity key.
  static final identityUpdating = UsirError(
    kind: ErrorKind.unavailable,
    code: 'USIR_CHAT_IDENTITY_UPDATING',
    message: 'the peer is updating its identity (mock core)',
    retryAfterMs: BigInt.from(Duration.millisecondsPerMinute),
  );

  /// The peer's identity fails its check.
  static const identityRefused = UsirError(
    kind: ErrorKind.forbidden,
    code: 'USIR_CHAT_IDENTITY_REFUSED',
    message: "the peer's identity fails its check (mock core)",
  );

  /// The account sent as many chat requests today as its server allows;
  /// the server's `retry_in_ms` is the rest of the day.
  static final requestLimitExceeded = UsirError(
    kind: ErrorKind.rateLimited,
    code: UsirErrorCodes.dmRequestLimitExceeded,
    message: 'too many chat requests today (mock core)',
    retryAfterMs: BigInt.from(Duration.millisecondsPerDay),
  );

  /// The user asked the peer to come online as often as possible for now;
  /// the next time is in [retryAfterMs].
  static UsirError nudgeLimitExceeded({
    int retryAfterMs = Duration.millisecondsPerHour,
  }) => UsirError(
    kind: ErrorKind.rateLimited,
    code: UsirErrorCodes.dmNudgeLimitExceeded,
    message: 'too many nudges within an hour (mock core)',
    retryAfterMs: BigInt.from(retryAfterMs),
  );
}

/// The account behind an entry of a community's member list, for
/// [ChatTarget.member]: the list itself shows no account IDs.
class MockMember {
  const MockMember({required this.userId, this.name});

  /// The account.
  final String userId;

  /// The member's nickname in the community.
  final String? name;
}

/// The mock of [ChatsApi], on fake data in memory. WP5 adds a fake here
/// for every function it gives the Rust object.
///
/// Tests seed the list with [ChatSummary]s and play the other side with
/// [receiveRequest], [answerRequest], [peerLeaves] and [updateChat]; the
/// account's server and its defaults are [relayAvailable],
/// [neverServerByDefault], [hideIpByDefault], [requestsLeft] and
/// [nudgesPerHour], and [peerErrors] says which accounts a chat cannot be
/// opened with. A seeded chat that shows no account, a request through a
/// member list, takes its account from [peers]; a seeded chat with `blocked`
/// set blocks its peer. [nudges] has what [nudge] sent.
///
/// An open conversation goes with its chat in the list: it says why nothing
/// can be sent there, and the list takes the unread count, the notifications
/// and the peer that the user chose from it. The note of a request is its
/// first message once the request is accepted. A test that wants more messages
/// in one puts it into [conversations] before the app opens it.
class MockChatsApi with MockOpaque implements ChatsApi {
  MockChatsApi({
    this.userId = '@me:usir.test',
    List<ChatSummary> chats = const [],
    Map<String, String> peers = const {},
    Map<(String, String), MockMember>? members,
    Map<String, String>? names,
    Map<String, UsirError>? peerErrors,
    this._relayAvailable = true,
    this._neverServerByDefault = false,
    this._hideIpByDefault = false,
    this.requestsLeft,
    this.nudgesPerHour = 3,
    int Function()? clock,
  }) : members = members ?? {},
       names = names ?? {},
       peerErrors = peerErrors ?? {},
       _clock = clock ?? _wallClock {
    for (final chat in chats) {
      final peer = chat.peerUserId ?? peers[chat.chatId];
      _chats.add(_MockChat(chat, peer));
      if (chat.blocked && peer != null) {
        _block(peer, name: chat.peerName, shown: chat.peerUserId != null);
      }
    }
  }

  /// The longest note of a request, in characters.
  static const maxNoteLength = 500;

  /// This account: a request to it fails.
  final String userId;

  /// The accounts behind the entries of community member lists, by
  /// community and member ID.
  final Map<(String, String), MockMember> members;

  /// Display names of accounts, by account.
  final Map<String, String> names;

  /// What starting a chat with an account, or accepting its request, fails
  /// with, by account: [MockChatErrors.peerUnavailable],
  /// [MockChatErrors.identityUnconfirmed],
  /// [MockChatErrors.identityUpdating] or
  /// [MockChatErrors.identityRefused]. A test takes the entry out once the
  /// user confirmed or verified the peer.
  final Map<String, UsirError> peerErrors;

  /// How many more requests the server takes today; `null` for no limit.
  int? requestsLeft;

  /// How often the user can ask the same peer to come online within an
  /// hour. The server may allow fewer than the app.
  int nudgesPerHour;

  /// The peers that were asked to come online, and when.
  final List<(String peer, int atMs)> nudges = [];

  /// The conversations opened so far, by chat.
  final Map<String, MockConversation> conversations = {};

  final int Function() _clock;
  final List<_MockChat> _chats = [];
  final Map<String, BlockedAccount> _blocked = {};
  final _blocks = MockValue<List<BlockedAccount>>(const []);
  final _changes = StreamController<List<ChatListDiff>>.broadcast(sync: true);
  int _lastId = 0;
  bool _relayAvailable;
  bool _neverServerByDefault;
  bool _hideIpByDefault;

  static int _wallClock() => DateTime.now().millisecondsSinceEpoch;

  /// The list as the app sees it now, in order.
  List<ChatSummary> get chats =>
      List.unmodifiable(_chats.map((chat) => chat.summary));

  /// The accounts behind the entries of [blockedAccounts], also those
  /// that the entries do not show.
  Set<String> get blockedUserIds => Set.unmodifiable(_blocked.keys);

  /// Whether the account's server has a relay.
  bool get relayAvailable => _relayAvailable;
  set relayAvailable(bool value) {
    _relayAvailable = value;
    _settingsChanged();
  }

  /// The default of "never through the server" for all private chats,
  /// which `SettingsApi` holds in the real core.
  bool get neverServerByDefault => _neverServerByDefault;
  set neverServerByDefault(bool value) {
    _neverServerByDefault = value;
    _settingsChanged();
  }

  /// The default of "hide IP" for all private chats, which `SettingsApi`
  /// holds in the real core.
  bool get hideIpByDefault => _hideIpByDefault;
  set hideIpByDefault(bool value) {
    _hideIpByDefault = value;
    _settingsChanged();
  }

  @override
  Stream<List<ChatListDiff>> chatList() =>
      Stream<List<ChatListDiff>>.multi((listener) {
        listener.add([ChatListDiff.reset(items: chats)]);
        final changes = _changes.stream.listen(listener.add);
        listener.onCancel = changes.cancel;
      });

  @override
  Future<String> startChat({required NewChat chat}) async {
    final (peer, name, community) = _resolve(chat.target);
    final note = chat.note;
    if (peer == userId || (note != null && note.runes.length > maxNoteLength)) {
      throw MockErrors.invalidInput;
    }
    for (final existing in _chats) {
      if (existing.peer == peer && _waitingOrActive(existing.summary.state)) {
        return existing.summary.chatId;
      }
    }
    if (_blocked.containsKey(peer)) throw MockChatErrors.peerBlocked;
    if (note != null && _neverServerByDefault && !chat.noteViaServerConfirmed) {
      throw MockChatErrors.noteUnconfirmed;
    }
    final error = peerErrors[peer];
    if (error != null) throw error;
    final left = requestsLeft;
    if (left != null) {
      if (left <= 0) throw MockChatErrors.requestLimitExceeded;
      requestsLeft = left - 1;
    }
    final summary = ChatSummary(
      chatId: 'mock-chat-${++_lastId}',
      peerName: name,
      // A peer found in a member list stays without an account ID until
      // it accepts.
      peerUserId: community == null ? peer : null,
      state: ChatState.requested,
      request: ChatRequest(
        note: note,
        sourceCommunityId: community,
        sentAtMs: _clock(),
      ),
      unreadCount: 0,
      muted: false,
      blocked: false,
      alerts: const [],
    );
    _chats.insert(0, _MockChat(summary, peer));
    _changes.add([ChatListDiff.insert(index: 0, item: summary)]);
    return summary.chatId;
  }

  @override
  Future<void> acceptRequest({
    required String chatId,
    required bool hideIp,
  }) async {
    final chat = _chat(chatId);
    switch (chat.summary.state) {
      case ChatState.active:
        return;
      case ChatState.incoming:
        break;
      case ChatState.requested || ChatState.declined || ChatState.peerLeft:
        throw MockChatErrors.wrongState;
    }
    if (_blocked.containsKey(chat.peer)) throw MockChatErrors.peerBlocked;
    final error = peerErrors[chat.peer];
    if (error != null) throw error;
    if (hideIp) {
      if (!_relayAvailable) throw MockChatErrors.noRelay;
      chat.hideIp = true;
      _settingsChanged();
    }
    _start(chat);
  }

  @override
  Future<void> declineRequest({required String chatId}) async {
    final chat = _chat(chatId);
    if (chat.summary.state != ChatState.incoming) {
      throw MockChatErrors.wrongState;
    }
    _remove(chat);
  }

  @override
  Future<void> deleteChat({required String chatId}) async =>
      _remove(_chat(chatId));

  @override
  Future<void> blockPeer({required String chatId}) async {
    final chat = _chat(chatId);
    if (chat.summary.alerts.contains(ChatAlert.peerChoiceNeeded)) {
      throw MockChatErrors.identityUnconfirmed;
    }
    final peer = chat.peer;
    // A seeded request without its account in `peers`: only this chat.
    if (peer == null) return _markBlocked(chat, true);
    _block(
      peer,
      name: chat.summary.peerName,
      shown: chat.summary.peerUserId != null,
    );
  }

  @override
  Future<void> unblockPeer({required String chatId}) async {
    final chat = _chat(chatId);
    final peer = chat.peer;
    peer == null ? _markBlocked(chat, false) : _unblock(peer);
  }

  @override
  Future<void> blockAccount({required ChatTarget target}) async {
    final (peer, name, community) = _resolve(target);
    if (peer == userId) throw MockErrors.invalidInput;
    _block(peer, name: name, shown: community == null);
  }

  @override
  Future<void> unblockAccount({required String blockId}) async {
    for (final MapEntry(key: peer, value: block) in _blocked.entries) {
      if (block.blockId == blockId) return _unblock(peer);
    }
  }

  @override
  Stream<List<BlockedAccount>> blockedAccounts() => _blocks.stream();

  /// Ends without a value for a chat that is not in the list, and when
  /// the chat leaves it.
  @override
  Stream<ChatSettings> chatSettings({required String chatId}) {
    final chat = _find(chatId);
    if (chat == null) return const Stream.empty();
    return (chat.settings ??= _MockSettings(_settingsOf(chat))).stream();
  }

  @override
  Future<void> nudge({required String chatId}) async {
    final chat = _chat(chatId);
    final summary = chat.summary;
    if (summary.state != ChatState.active) throw MockChatErrors.wrongState;
    if (summary.blocked) throw MockChatErrors.peerBlocked;
    for (final alert in summary.alerts) {
      switch (alert) {
        case ChatAlert.identityChanged ||
            ChatAlert.peerChoiceNeeded ||
            ChatAlert.peerUnconfirmed:
          throw MockChatErrors.identityUnconfirmed;
        case ChatAlert.identityRefused:
          throw MockChatErrors.identityRefused;
        case ChatAlert.identityUpdating:
          throw MockChatErrors.identityUpdating;
        case ChatAlert.extraAccount:
          continue;
      }
    }
    // Every chat with the peer counts.
    final (peer, now) = (chat.peer ?? chatId, _clock());
    final recent = [
      for (final (nudged, at) in nudges)
        if (nudged == peer && at > now - Duration.millisecondsPerHour) at,
    ];
    if (recent.length >= nudgesPerHour) {
      // With a limit of none, the server says how long that holds.
      final first = nudgesPerHour == 0
          ? now
          : recent[recent.length - nudgesPerHour];
      throw MockChatErrors.nudgeLimitExceeded(
        retryAfterMs: first + Duration.millisecondsPerHour - now,
      );
    }
    nudges.add((peer, now));
  }

  @override
  Future<void> setNeverServer({required String chatId, bool? value}) async {
    _chat(chatId).neverServer = value;
    _settingsChanged();
  }

  @override
  Future<void> setHideIp({required String chatId, bool? value}) async {
    final chat = _chat(chatId);
    if (value == true && !_relayAvailable) throw MockChatErrors.noRelay;
    chat.hideIp = value;
    _settingsChanged();
  }

  @override
  Future<Conversation> openConversation({required String chatId}) async {
    final chat = _chat(chatId);
    final conversation = conversations.putIfAbsent(
      chatId,
      () => MockConversation(
        chatId,
        items: [
          if (chat.note case final note?) TimelineItem.message(message: note),
        ],
        state: ConversationState(
          unread: chat.summary.unreadCount,
          unreadMentions: 0,
          mute: MuteState(muted: chat.summary.muted),
          mayMentionEveryone: false,
          otherAccounts: const [],
        ),
      ),
    );
    if (!identical(chat.conversation, conversation)) {
      chat.conversation = conversation;
      _tellConversation(chat);
      conversation.state().listen((state) => _onConversation(chat, state));
    }
    return conversation;
  }

  /// The account [from] asks for a private chat with this one: a new
  /// incoming request at the top of the list. With [community], the
  /// requester found this account in that community's member list, and
  /// the list shows the requester's account only once the request is
  /// accepted. Gives the chat's ID, or `null` when this account blocked
  /// [from]: the request does not show.
  String? receiveRequest({
    required String from,
    String? name,
    String? note,
    String? community,
  }) {
    if (_blocked.containsKey(from)) return null;
    final summary = ChatSummary(
      chatId: 'mock-chat-${++_lastId}',
      peerName: name ?? names[from],
      peerUserId: community == null ? from : null,
      state: ChatState.incoming,
      request: ChatRequest(
        note: note,
        sourceCommunityId: community,
        sentAtMs: _clock(),
      ),
      unreadCount: 0,
      muted: false,
      blocked: false,
      alerts: const [],
    );
    _chats.insert(0, _MockChat(summary, from));
    _changes.add([ChatListDiff.insert(index: 0, item: summary)]);
    return summary.chatId;
  }

  /// The peer answers this account's request: the chat becomes active,
  /// or declined.
  void answerRequest(String chatId, {required bool accepted}) {
    final chat = _chat(chatId);
    if (chat.summary.state != ChatState.requested) {
      throw MockChatErrors.wrongState;
    }
    accepted
        ? _start(chat)
        : _update(chat, _copy(chat.summary, state: ChatState.declined));
  }

  /// The peer leaves an active chat.
  void peerLeaves(String chatId) {
    final chat = _chat(chatId);
    if (chat.summary.state != ChatState.active) {
      throw MockChatErrors.wrongState;
    }
    _update(chat, _copy(chat.summary, state: ChatState.peerLeft));
  }

  /// The operator of this account's server blocks the server of the peer,
  /// which ends the chat or the request.
  void serverBlocksPeer(String chatId) {
    final chat = _chat(chatId);
    final state = switch (chat.summary.state) {
      ChatState.requested => ChatState.declined,
      ChatState.active => ChatState.peerLeft,
      _ => throw MockChatErrors.wrongState,
    };
    _update(
      chat,
      _copy(chat.summary, state: state, ended: ChatEnd.serverBlocked),
    );
  }

  /// The user confirmed that the account [userId] is who they think, or
  /// verified it in person ([MockSecurityApi.onTrusted]): the alerts about
  /// its identity are over.
  void trustPeer(String userId) {
    for (final chat in _chats) {
      if (chat.peer == userId) _dropAlerts(chat, _aboutIdentity);
    }
  }

  /// The user scanned another identity in person than the servers show of the
  /// account [userId] ([MockSecurityApi.onDoubted]): its chats wait for the
  /// user, unless something about its identity stops them already.
  void doubtPeer(String userId) {
    for (final chat in _chats) {
      final alerts = chat.summary.alerts;
      if (chat.peer != userId || alerts.any(_aboutIdentity.contains)) continue;
      _update(
        chat,
        _copy(chat.summary, alerts: [...alerts, ChatAlert.identityChanged]),
      );
    }
  }

  static const _aboutIdentity = {
    ChatAlert.identityChanged,
    ChatAlert.identityUpdating,
    ChatAlert.identityRefused,
    ChatAlert.peerUnconfirmed,
  };

  void _dropAlerts(_MockChat chat, Set<ChatAlert> over) {
    final alerts = chat.summary.alerts;
    if (!alerts.any(over.contains)) return;
    _update(
      chat,
      _copy(
        chat.summary,
        alerts: [
          for (final alert in alerts)
            if (!over.contains(alert)) alert,
        ],
      ),
    );
  }

  /// Replaces what the list shows of the chat [summary] names, for example
  /// its latest message, unread count or alerts. A newer latest message
  /// moves the chat to the top, in one batch with both changes.
  void updateChat(ChatSummary summary) {
    final chat = _chat(summary.chatId);
    final index = _chats.indexOf(chat);
    final before = chat.summary.lastMessage?.sentAtMs;
    final after = summary.lastMessage?.sentAtMs;
    chat.summary = summary;
    _tellConversation(chat);
    if (index > 0 && after != null && (before == null || after > before)) {
      _chats
        ..removeAt(index)
        ..insert(0, chat);
      _changes.add([
        ChatListDiff.remove(index: index),
        ChatListDiff.insert(index: 0, item: summary),
      ]);
    } else {
      _changes.add([ChatListDiff.update(index: index, item: summary)]);
    }
  }

  static bool _waitingOrActive(ChatState state) => switch (state) {
    ChatState.requested || ChatState.incoming || ChatState.active => true,
    ChatState.declined || ChatState.peerLeft => false,
  };

  /// The peer's account, its name and the community of a member-list
  /// request.
  (String, String?, String?) _resolve(ChatTarget target) => switch (target) {
    ChatTarget_User(:final userId) => (userId, names[userId], null),
    ChatTarget_Member(:final communityId, :final memberId) => switch (members[(
      communityId,
      memberId,
    )]) {
      final member? => (member.userId, member.name, communityId),
      null => throw MockErrors.notFound,
    },
  };

  _MockChat? _find(String chatId) {
    for (final chat in _chats) {
      if (chat.summary.chatId == chatId) return chat;
    }
    return null;
  }

  _MockChat _chat(String chatId) =>
      _find(chatId) ?? (throw MockErrors.notFound);

  void _update(_MockChat chat, ChatSummary summary) {
    chat.summary = summary;
    _tellConversation(chat);
    _changes.add([
      ChatListDiff.update(index: _chats.indexOf(chat), item: summary),
    ]);
  }

  /// Both accounts are in [chat] from now on, and the note of the request is
  /// its first message on both phones.
  void _start(_MockChat chat) {
    final summary = chat.summary;
    final outgoing = summary.state == ChatState.requested;
    final request = summary.request;
    // A member of a community has the name of its account from now on.
    final name = request?.sourceCommunityId == null
        ? summary.peerName
        : names[chat.peer];
    ChatPreview? preview;
    if (request case ChatRequest(note: final text?, :final sentAtMs)) {
      preview = ChatPreview(
        kind: PreviewKind.text,
        text: text,
        outgoing: outgoing,
        sentAtMs: sentAtMs,
        path: MessagePath.server,
      );
      final note = MessageView(
        messageId: '${summary.chatId}-note',
        sender: outgoing
            ? const MessageSender(memberId: 'me')
            : MessageSender(memberId: 'peer', name: name),
        outgoing: outgoing,
        sentAtMs: sentAtMs,
        content: MessageContent.text(text: text, mentions: const []),
        mentionsMe: false,
        sending: outgoing ? const SendState.delivered() : null,
        path: MessagePath.server,
        actions: outgoing
            ? mockActions(const SendState.delivered())
            : const [MessageAction.quote, MessageAction.forward],
      );
      chat.note = note;
      conversations[summary.chatId]?.beginWith(note);
    }
    _update(
      chat,
      _copy(
        summary,
        state: ChatState.active,
        peerName: () => name,
        peerUserId: () => chat.peer,
        request: () => null,
        lastMessage: preview,
      ),
    );
  }

  /// Takes [chat] out of the list, with what the app got of it.
  void _remove(_MockChat chat) {
    final index = _chats.indexOf(chat);
    _chats.removeAt(index);
    chat.settings?.close();
    conversations.remove(chat.summary.chatId);
    _changes.add([ChatListDiff.remove(index: index)]);
  }

  /// Blocks the account [peer]: a block is per account, so every chat with
  /// it changes, and it outlives them. [shown] says whether the app shows
  /// the account.
  void _block(String peer, {String? name, required bool shown}) {
    if (_blocked.containsKey(peer)) return;
    _blocked[peer] = BlockedAccount(
      blockId: 'mock-block-${++_lastId}',
      name: name ?? names[peer],
      userId: shown ? peer : null,
    );
    _blocksChanged(peer, true);
  }

  void _unblock(String peer) {
    if (_blocked.remove(peer) == null) return;
    _blocksChanged(peer, false);
  }

  void _blocksChanged(String peer, bool blocked) {
    _markChats((chat) => chat.peer == peer, blocked);
    _blocks.value = List.unmodifiable(_blocked.values);
  }

  void _markBlocked(_MockChat chat, bool blocked) =>
      _markChats((other) => identical(other, chat), blocked);

  /// Marks every chat that [test] accepts, in one batch.
  void _markChats(bool Function(_MockChat chat) test, bool blocked) {
    final batch = <ChatListDiff>[];
    for (final (index, chat) in _chats.indexed) {
      if (!test(chat) || chat.summary.blocked == blocked) continue;
      chat.summary = _copy(chat.summary, blocked: blocked);
      _tellConversation(chat);
      batch.add(ChatListDiff.update(index: index, item: chat.summary));
    }
    if (batch.isNotEmpty) _changes.add(batch);
  }

  ChatSettings _settingsOf(_MockChat chat) => ChatSettings(
    neverServer: chat.neverServer,
    hideIp: chat.hideIp,
    neverServerOn: chat.neverServer ?? _neverServerByDefault,
    hideIpOn: chat.hideIp ?? _hideIpByDefault,
    relayAvailable: _relayAvailable,
  );

  /// Tells the listeners of every chat whose settings changed.
  void _settingsChanged() {
    for (final chat in _chats) {
      final settings = chat.settings;
      if (settings == null) continue;
      final now = _settingsOf(chat);
      if (now != settings.value) settings.value = now;
    }
  }

  /// The conversation of [chat] says why nothing can be sent there now. What
  /// has nothing to do with the chat, such as an account that can only be
  /// read, stays as a test set it.
  void _tellConversation(_MockChat chat) {
    final conversation = chat.conversation;
    if (conversation == null) return;
    final now = conversation.current;
    switch (now.noSend) {
      case null ||
          NoSendReason_ChatNotActive() ||
          NoSendReason_PeerBlocked() ||
          NoSendReason_ChatAlert():
        break;
      default:
        return;
    }
    final reason = _noSendIn(chat.summary);
    if (reason == now.noSend) return;
    conversation.current = ConversationState(
      noSend: reason,
      unread: now.unread,
      unreadMentions: now.unreadMentions,
      mute: now.mute,
      mayMentionEveryone: now.mayMentionEveryone,
      otherAccounts: now.otherAccounts,
    );
  }

  static NoSendReason? _noSendIn(ChatSummary chat) {
    if (chat.blocked) return const NoSendReason.peerBlocked();
    if (chat.state != ChatState.active) {
      return const NoSendReason.chatNotActive();
    }
    for (final alert in chat.alerts) {
      switch (alert) {
        case ChatAlert.extraAccount || ChatAlert.identityUpdating:
          continue;
        case ChatAlert.identityChanged ||
            ChatAlert.identityRefused ||
            ChatAlert.peerChoiceNeeded ||
            ChatAlert.peerUnconfirmed:
          return NoSendReason.chatAlert(alert: alert);
      }
    }
    return null;
  }

  /// The list shows what the user did in the conversation of [chat].
  void _onConversation(_MockChat chat, ConversationState state) {
    if (!_chats.contains(chat)) return;
    final chosen = chat.conversation?.chosenPeer;
    if (chosen != null &&
        chat.summary.alerts.contains(ChatAlert.peerChoiceNeeded)) {
      chat
        ..peer = chosen
        ..summary = _copy(
          chat.summary,
          peerName: () => names[chosen],
          peerUserId: () => chosen,
        );
      _dropAlerts(chat, const {ChatAlert.peerChoiceNeeded});
    }
    final summary = chat.summary;
    if (summary.unreadCount == state.unread &&
        summary.muted == state.mute.muted) {
      return;
    }
    _update(
      chat,
      _copy(summary, unreadCount: state.unread, muted: state.mute.muted),
    );
  }

  static ChatSummary _copy(
    ChatSummary summary, {
    ChatState? state,
    ChatEnd? ended,
    String? Function()? peerName,
    String? Function()? peerUserId,
    ChatRequest? Function()? request,
    ChatPreview? lastMessage,
    int? unreadCount,
    bool? muted,
    bool? blocked,
    List<ChatAlert>? alerts,
  }) => ChatSummary(
    chatId: summary.chatId,
    peerName: peerName == null ? summary.peerName : peerName(),
    peerUserId: peerUserId == null ? summary.peerUserId : peerUserId(),
    state: state ?? summary.state,
    ended: ended ?? summary.ended,
    request: request == null ? summary.request : request(),
    lastMessage: lastMessage ?? summary.lastMessage,
    unreadCount: unreadCount ?? summary.unreadCount,
    muted: muted ?? summary.muted,
    blocked: blocked ?? summary.blocked,
    alerts: alerts ?? summary.alerts,
  );
}

/// One chat of [MockChatsApi].
class _MockChat {
  _MockChat(this.summary, this.peer);

  /// What the list shows.
  ChatSummary summary;

  /// The peer's account, also while [summary] does not show it.
  String? peer;

  /// The chat's own choices; `null` follows the default.
  bool? neverServer;
  bool? hideIp;

  /// The settings stream, once someone listened.
  _MockSettings? settings;

  /// The note of its request, once that is accepted.
  MessageView? note;

  /// The conversation, once the app opened it.
  MockConversation? conversation;
}

/// The settings of one chat, streamed as [MockValue] does; the stream ends
/// when the chat leaves the list.
class _MockSettings {
  _MockSettings(this._value);

  ChatSettings _value;
  final _changes = StreamController<ChatSettings>.broadcast(sync: true);

  ChatSettings get value => _value;
  set value(ChatSettings value) {
    _value = value;
    _changes.add(value);
  }

  /// A new stream: the current value, then the changes.
  Stream<ChatSettings> stream() => Stream<ChatSettings>.multi((listener) {
    listener.add(_value);
    final changes = _changes.stream.listen(
      listener.add,
      onDone: listener.close,
    );
    listener.onCancel = changes.cancel;
  });

  /// Ends every stream.
  void close() => _changes.close();
}
