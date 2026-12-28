// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';
import 'dart:math';
import 'dart:typed_data';

import '../generated/api/chats.dart';
import '../generated/api/conversation.dart';
import '../generated/api/error.dart';
import '../generated/api/reports.dart';
import '../generated/api/task.dart';
import 'mock_chats.dart';
import 'mock_community.dart';
import 'mock_support.dart';
import 'mock_task.dart';

/// The mock of [Conversation], on fake data in memory. WP3 keeps it in step
/// with the Rust object; WP5 the parts of private chats.
///
/// A test gives the whole conversation, the oldest item first, as if the
/// phone and the server had it together, and plays the rest of the world:
/// others with [receive], [recallByOther], [deleteByOperator] and
/// [insertNote], the way of its own messages with [setSending], [setTime] and
/// [onSend], attachments with
/// [reportTransfer] and [finishTransfer], and the network with [fetch].
class MockConversation with MockOpaque implements Conversation {
  MockConversation(
    this.id, {
    List<TimelineItem> items = const [],
    Map<String, List<TimelineItem>> gaps = const {},
    ConversationState state = openState,
    this.start = const HistoryStart.beginning(),
    this.route = const FileRoute(),
    this.fetch,
    this.onSend,
    int Function()? clock,
  }) : _items = [...items],
       _gaps = {
         for (final MapEntry(:key, :value) in gaps.entries) key: [...value],
       },
       _state = MockValue(state),
       _clock = clock ?? _wallClock;

  /// The user may send, and nothing is unread.
  static const openState = ConversationState(
    unread: 0,
    unreadMentions: 0,
    mute: MuteState(muted: false),
    mayMentionEveryone: false,
    otherAccounts: [],
  );

  /// How many items a window has at most.
  static const windowLimit = 300;

  /// How many items a window opens with, and how many more come at a time.
  static const batchSize = 100;

  /// The longest text, in characters.
  static const maxTextLength = 10000;

  /// How many members a text mentions at most.
  static const maxMentions = 50;

  /// The private chat or channel this conversation is.
  final String id;

  /// Why the conversation begins at its first item.
  HistoryStart start;

  /// What [fileRoute] gives.
  FileRoute route;

  /// What everything that asks the server or the peer's phone waits for;
  /// `null` for an answer at once. It throws to let that fail.
  Future<void> Function()? fetch;

  /// Called with the ID of every message that goes out: a new one, one that
  /// the user sends once more, and one that may go through the server.
  void Function(String messageId)? onSend;

  /// Called after every change of [items], for what a community lists of its
  /// channels.
  void Function()? onChanged;

  /// What [send] fails with, for example because the phone has no space
  /// left; `null` to take messages in.
  UsirError? refusal;

  /// What [media] fails with, for example because the file is no image that
  /// anybody can show; `null` to give what is in [mediaBytes].
  UsirError? mediaError;

  /// What [deletion] fails with; `null` answers.
  UsirError? deletionError;

  /// The bytes of images and voice messages, by message.
  final Map<String, Uint8List> mediaBytes = {};

  /// The bytes of the small versions of images, by message.
  final Map<String, Uint8List> thumbnailBytes = {};

  /// What the user sent on, in order.
  final List<({String messageId, ForwardTarget to})> forwarded = [];

  /// Where the user had attachments written, by message.
  final Map<String, String> exported = {};

  /// The account that the user chose as the peer.
  String? chosenPeer;

  final int Function() _clock;
  final List<TimelineItem> _items;
  final Map<String, List<TimelineItem>> _gaps;
  final MockValue<ConversationState> _state;
  final Map<String, MockTaskHandle> _transfers = {};
  final Map<String, MessageDeletion> _deletions = {};
  final List<MockMessageWindow> _windows = [];
  Draft? _draft;
  int _lastId = 0;
  bool _closed = false;

  static int _wallClock() => DateTime.now().millisecondsSinceEpoch;

  /// The whole conversation as it is now, the oldest item first.
  List<TimelineItem> get items => List.unmodifiable(_items);

  /// The windows that the app has open.
  List<MockMessageWindow> get windows => List.unmodifiable(_windows);

  /// The state as it is now.
  ConversationState get current => _state.value;
  set current(ConversationState state) => _state.value = state;

  /// The message [messageId] as it is now; `null` if it is not there.
  MessageView? message(String messageId) => switch (_find(messageId)) {
    null => null,
    final index => _messageAt(index),
  };

  // What tests do.

  /// Another message comes in, where its time puts it.
  void receive(MessageView message) {
    _edit(() => _insert(_placeFor(message.sentAtMs), _item(message)));
    if (message.outgoing) return;
    _count(
      unread: current.unread + 1,
      mentions: current.unreadMentions + (message.mentionsMe ? 1 : 0),
    );
  }

  /// The private chat has started with [note], which the user has read in its
  /// request ([MockChatsApi]).
  void beginWith(MessageView note) =>
      _edit(() => _insert(_placeFor(note.sentAtMs), _item(note)));

  /// Something happened in the conversation, just now.
  void insertNote(String id, TimelineNote note) => _edit(
    () => _insert(
      _items.length,
      TimelineItem.note(id: id, atMs: _clock(), note: note),
    ),
  );

  /// The message [messageId] becomes what [change] makes of it.
  void changeMessage(
    String messageId,
    MessageView Function(MessageView message) change,
  ) => _edit(() {
    final index = _indexOf(messageId);
    _replace(index, _item(change(_messageAt(index)!)));
  });

  /// A message of this account gets as far as [sending], by [path].
  void setSending(String messageId, SendState sending, {MessagePath? path}) =>
      changeMessage(
        messageId,
        (message) => message.copy(
          sending: sending,
          path: path,
          actions: mockActions(sending),
        ),
      );

  /// The server says when it got a message: the message moves there.
  void setTime(String messageId, int sentAtMs) => _edit(() {
    final index = _indexOf(messageId);
    final message = _messageAt(index)!.copy(sentAtMs: sentAtMs);
    _remove(index);
    _insert(_placeFor(sentAtMs), _item(message));
  });

  /// Someone else takes a message back, or deletes it. When the user has not
  /// read it, there is nothing left to read.
  void recallByOther(String messageId, {RecalledBy by = RecalledBy.sender}) {
    final index = _indexOf(messageId);
    final message = _messageAt(index)!;
    final first = _firstUnread();
    final isUnread =
        first != null &&
        index >= first &&
        _unreadAtFirst(_items[index]) != null;
    _edit(() => _blank(index, by));
    if (!isUnread) return;
    _count(
      unread: current.unread - 1,
      mentions: current.unreadMentions - (message.mentionsMe ? 1 : 0),
    );
  }

  /// The operator of the community's server deletes a message there, just
  /// now, and tells whoever wrote it the [reason] and a [message], see
  /// [deletion]. One that is [encrypted] stays on this phone, and its file
  /// does when that is here. The server of the account does not know that when
  /// it is not [told], such as when the community is on another one.
  void deleteByOperator(
    String messageId, {
    bool encrypted = false,
    bool told = true,
    ReportReason? reason,
    String? message,
  }) {
    if (encrypted) {
      changeMessage(
        messageId,
        (message) => message.copy(deletedByOperator: true),
      );
      final content = _messageAt(_indexOf(messageId))!.content;
      if (_attachmentOf(content)?.state
          case AttachmentState_Remote() ||
              AttachmentState_Paused() ||
              AttachmentState_Failed()) {
        _setAttachment(messageId, const AttachmentState.gone());
      }
    } else {
      recallByOther(messageId, by: RecalledBy.operator_);
    }
    if (!told) return;
    _deletions[messageId] = MessageDeletion(
      atMs: _clock(),
      reason: reason,
      message: message,
    );
  }

  /// An attachment on its way to or from this phone gets as far as
  /// [progress].
  void reportTransfer(String messageId, TaskProgress progress) =>
      _transfers[messageId]?.report(progress);

  /// An attachment arrives, or fails with [error].
  void finishTransfer(String messageId, [UsirError? error]) {
    _transfers.remove(messageId)?.finish(error);
    _setAttachment(
      messageId,
      error == null
          ? const AttachmentState.local()
          : AttachmentState.failed(error: error),
    );
  }

  // The interface.

  @override
  void close() => _closed = true;

  @override
  void dispose() {
    // The real one stays on the screen for as long as anything runs on it.
    assert(_closed, 'a page closes a conversation before it disposes of it');
    super.dispose();
  }

  @override
  Stream<ConversationState> state() => _state.stream();

  @override
  Future<MessageWindow> openWindow({required WindowStart start}) async {
    final unread = _unreadFrom();
    final target = switch (start) {
      WindowStart_Latest() => null,
      WindowStart_FirstUnread() => unread,
      WindowStart_FirstMention() => _firstMention(unread) ?? unread,
      WindowStart_Message(:final messageId) =>
        _find(messageId) ?? (throw MockErrors.notFound),
    };
    final length = _items.length;
    final last = target == null
        ? length
        : min(length, max(target + batchSize ~/ 2, batchSize));
    final window = MockMessageWindow._(
      this,
      max(0, last - batchSize),
      last,
      WindowPlace(
        messageId: target == null ? null : _idAt(target),
        firstUnread: unread == null ? null : _idAt(unread),
      ),
    );
    _windows.add(window);
    return window;
  }

  @override
  Future<void> markRead({required String messageId}) async {
    final index = _indexOf(messageId);
    final later = [..._items.skip(index + 1).map(_unreadAtFirst).nonNulls];
    if (later.length >= current.unread) return;
    _count(
      unread: later.length,
      mentions: later.where((message) => message.mentionsMe).length,
    );
  }

  @override
  Future<String> send({required NewMessage message}) async {
    _checkSending();
    final content = _contentOf(message.content);
    if (refusal case final error?) throw error;
    final waits = current.noSend is NoSendReason_ChatAlert;
    final sending = waits
        ? const SendState.waiting(reason: WaitReason.peerIdentity)
        : const SendState.sending();
    final messageId = '$id-sent-${++_lastId}';
    final view = MessageView(
      messageId: messageId,
      sender: const MessageSender(memberId: 'me'),
      outgoing: true,
      sentAtMs: _clock(),
      content: content,
      quote: switch (message.replyTo) {
        null => null,
        final quoted => _quoteOf(quoted),
      },
      mentionsMe: false,
      sending: sending,
      actions: mockActions(sending),
    );
    if (_attachmentOf(content) != null) {
      _transfers[messageId] = MockTaskHandle();
    }
    _edit(() => _insert(_items.length, _item(view)));
    if (!waits) onSend?.call(messageId);
    return messageId;
  }

  @override
  Future<void> sendNow({required String messageId}) async {
    _checkWriting();
    final message = _messageAt(_indexOf(messageId))!;
    switch (message.sending) {
      case SendState_Failed() || SendState_Waiting(reason: .fromBackup):
        setSending(messageId, const SendState.sending());
        onSend?.call(messageId);
      default:
    }
  }

  @override
  Future<void> recall({required String messageId}) async {
    _checkWriting();
    final index = _indexOf(messageId);
    final message = _messageAt(index)!;
    if (!message.outgoing) throw MockCommunityErrors.forbidden;
    _transfers.remove(messageId)?.finish(MockErrors.cancelled);
    _edit(() {
      switch (message.sending) {
        case SendState_Sending() ||
            SendState_Waiting() ||
            SendState_AsksForServer() ||
            SendState_Failed():
          _remove(index);
        case SendState_Sent() ||
            SendState_Delivered() ||
            SendState_NotReceived() ||
            SendState_NotRecalled() ||
            null:
          _blank(index, RecalledBy.sender);
      }
    });
  }

  @override
  Future<void> delete({required String messageId}) async {
    _checkWriting();
    final message = _messageAt(_indexOf(messageId))!;
    if (!message.actions.contains(MessageAction.delete)) {
      throw MockCommunityErrors.forbidden;
    }
    await _fetch();
    recallByOther(messageId, by: RecalledBy.admin);
  }

  @override
  Future<MessageDeletion?> deletion({required String messageId}) async {
    final message = _messageAt(_indexOf(messageId))!;
    await _fetch();
    if (deletionError case final error?) throw error;
    return message.outgoing ? _deletions[messageId] : null;
  }

  @override
  Future<void> forward({
    required String messageId,
    required ForwardTarget to,
  }) async {
    final message = _messageAt(_indexOf(messageId))!;
    if (!message.actions.contains(MessageAction.forward)) {
      throw MockErrors.invalidInput;
    }
    await _fetch();
    forwarded.add((messageId: messageId, to: to));
  }

  @override
  Future<Draft?> draft() async => _draft;

  @override
  Future<void> saveDraft({Draft? draft}) async {
    _checkWriting();
    _draft = draft;
  }

  @override
  Future<void> setMuted({required bool muted}) async {
    _checkWriting();
    showMute(MuteState(muted: muted, mentions: current.mute.mentions));
  }

  @override
  Future<void> setMentionAlerts({required bool enabled}) async {
    _checkWriting();
    if (current.mute.mentions == null) throw MockErrors.unsupported;
    showMute(MuteState(muted: current.mute.muted, mentions: enabled));
  }

  @override
  Future<Uint8List> thumbnail({required String messageId}) async {
    _indexOf(messageId);
    await _fetch();
    return thumbnailBytes[messageId] ??
        mediaBytes[messageId] ??
        (throw MockErrors.notFound);
  }

  @override
  Future<Uint8List> media({required String messageId}) async {
    final isHere =
        _attachment(messageId).state is AttachmentState_Local ||
        // The user sends it, and it has not left yet.
        switch (message(messageId)!.sending) {
          null ||
          SendState_Sent() ||
          SendState_Delivered() ||
          SendState_NotRecalled() => false,
          _ => true,
        };
    if (!isHere) throw MockErrors.notFound;
    if (mediaError case final error?) throw error;
    return mediaBytes[messageId] ?? (throw MockErrors.notFound);
  }

  @override
  Future<void> download({required String messageId}) async {
    switch (_attachment(messageId).state) {
      case AttachmentState_Remote() ||
          AttachmentState_Paused() ||
          AttachmentState_Failed():
        _transfers[messageId] = MockTaskHandle();
        _setAttachment(messageId, const AttachmentState.transferring());
      case AttachmentState_Transferring() || AttachmentState_Local():
        return;
      case AttachmentState_Gone():
        throw MockErrors.notFound;
    }
  }

  @override
  Stream<TaskProgress> transferProgress({required String messageId}) =>
      _transfers[messageId]?.progress() ?? const Stream.empty();

  @override
  Future<void> cancelDownload({required String messageId}) async {
    if (_attachment(messageId).state is! AttachmentState_Transferring) return;
    _transfers.remove(messageId)?.finish(MockErrors.cancelled);
    _setAttachment(messageId, const AttachmentState.remote());
  }

  @override
  Future<void> exportAttachment({
    required String messageId,
    required String path,
  }) async {
    if (_attachment(messageId).state is! AttachmentState_Local) {
      throw MockErrors.notFound;
    }
    exported[messageId] = path;
  }

  @override
  Future<FileRoute> fileRoute() async {
    await _fetch();
    return route;
  }

  @override
  Future<void> answerServerQuestion({
    required String messageId,
    required bool allow,
  }) async {
    _checkWriting();
    final message = _messageAt(_indexOf(messageId))!;
    switch (message.sending) {
      case SendState_AsksForServer() || SendState_Waiting(reason: .myChoice):
        if (allow) {
          setSending(messageId, const SendState.sending());
          onSend?.call(messageId);
        } else {
          setSending(
            messageId,
            const SendState.waiting(reason: WaitReason.myChoice),
          );
        }
      case SendState_Waiting(reason: .peerChoice || .bothChoices) when allow:
        throw MockChatErrors.wrongState;
      default:
    }
  }

  @override
  Future<void> choosePeer({required String userId}) async {
    if (current.noSend !=
        const NoSendReason.chatAlert(alert: ChatAlert.peerChoiceNeeded)) {
      throw MockChatErrors.wrongState;
    }
    final others = [
      for (final account in current.otherAccounts)
        if (account.userId != userId) account,
    ];
    if (others.length == current.otherAccounts.length) {
      throw MockErrors.notFound;
    }
    chosenPeer = userId;
    current = ConversationState(
      unread: current.unread,
      unreadMentions: current.unreadMentions,
      mute: current.mute,
      mayMentionEveryone: current.mayMentionEveryone,
      otherAccounts: others,
    );
  }

  // The list.

  Future<void> _fetch() async => fetch?.call();

  static TimelineItem _item(MessageView message) =>
      TimelineItem.message(message: message);

  MessageView? _messageAt(int index) => switch (_items[index]) {
    TimelineItem_Message(:final message) => message,
    TimelineItem_Note() || TimelineItem_Gap() => null,
  };

  String _idAt(int index) => mockItemId(_items[index]);

  int? _find(String messageId) {
    // From the end: what tests and pages ask for is mostly there.
    for (var index = _items.length - 1; index >= 0; index--) {
      if (_messageAt(index)?.messageId == messageId) return index;
    }
    return null;
  }

  int _indexOf(String messageId) =>
      _find(messageId) ?? (throw MockErrors.notFound);

  /// Where a message of [sentAtMs] goes: after everything that is not later.
  int _placeFor(int sentAtMs) {
    var index = _items.length;
    while (index > 0 && _timeOf(_items[index - 1]) > sentAtMs) {
      index--;
    }
    return index;
  }

  /// A gap has no time: nothing goes in before it.
  static int _timeOf(TimelineItem item) => switch (item) {
    TimelineItem_Message(:final message) => message.sentAtMs,
    TimelineItem_Note(:final atMs) => atMs,
    TimelineItem_Gap() => 0,
  };

  /// The message that [item] is, if that counts as unread until the user has
  /// seen it.
  static MessageView? _unreadAtFirst(TimelineItem item) => switch (item) {
    TimelineItem_Message(:final message)
        when !message.outgoing && message.content is! MessageContent_Recalled =>
      message,
    _ => null,
  };

  int? _firstUnread() {
    var left = current.unread;
    int? first;
    for (var index = _items.length - 1; index >= 0 && left > 0; index--) {
      if (_unreadAtFirst(_items[index]) == null) continue;
      first = index;
      left--;
    }
    return first;
  }

  /// Where what the user has not read begins: at the first message of it, or
  /// at the gap right before that.
  int? _unreadFrom() => switch (_firstUnread()) {
    final first? when first > 0 && _items[first - 1] is TimelineItem_Gap =>
      first - 1,
    final first => first,
  };

  int? _firstMention(int? from) {
    if (from == null) return null;
    final index = _items.indexWhere(
      (item) => item is TimelineItem_Message && item.message.mentionsMe,
      from,
    );
    return index < 0 ? null : index;
  }

  Quote _quoteOf(String messageId) => Quote(
    messageId: messageId,
    quoted: switch (message(messageId)) {
      null => null,
      final message => mockQuoted(message),
    },
  );

  /// Takes the content of the message at [index] away, with its quote and its
  /// mentions, there and wherever it is quoted.
  void _blank(int index, RecalledBy by) {
    final message = _messageAt(index)!;
    _replace(
      index,
      _item(
        MessageView(
          messageId: message.messageId,
          sender: message.sender,
          outgoing: message.outgoing,
          sentAtMs: message.sentAtMs,
          content: MessageContent.recalled(by: by),
          mentionsMe: false,
          unproven: message.unproven,
          sending: message.sending,
          path: message.path,
          actions: const [],
        ),
      ),
    );
    for (final (other, item) in _items.indexed.toList()) {
      if (item case TimelineItem_Message(message: final answer)) {
        if (answer.quote?.messageId != message.messageId) continue;
        _replace(other, _item(answer.copy(quote: _quoteOf(message.messageId))));
      }
    }
  }

  /// Changes the list and tells each window about all of it in one batch.
  void _edit(void Function() change) {
    change();
    for (final window in [..._windows]) {
      window._flush();
    }
    onChanged?.call();
  }

  void _insert(int index, TimelineItem item) {
    _items.insert(index, item);
    for (final window in _windows) {
      window._inserted(index, item);
    }
  }

  void _replace(int index, TimelineItem item) {
    _items[index] = item;
    for (final window in _windows) {
      window._replaced(index, item);
    }
  }

  void _remove(int index) {
    _items.removeAt(index);
    for (final window in _windows) {
      window._removed(index);
    }
  }

  Future<void> _fillGap(String gapId) async {
    int find() => _items.indexWhere(
      (item) => item is TimelineItem_Gap && item.id == gapId,
    );
    void show(GapState state) => _edit(
      () => _replace(find(), TimelineItem.gap(id: gapId, state: state)),
    );

    final index = find();
    if (index < 0) return;
    if ((_items[index] as TimelineItem_Gap).state is GapState_Loading) return;
    show(const GapState.loading());
    try {
      await _fetch();
    } on UsirError catch (error) {
      show(GapState.failed(error: error));
      return;
    }
    final missing = _gaps[gapId] ?? [];
    final from = max(0, missing.length - batchSize);
    final batch = missing.sublist(from);
    missing.removeRange(from, missing.length);
    final unreadFrom = _unreadFrom();
    final isUnread = unreadFrom != null && unreadFrom <= find();
    _edit(() {
      final gap = find();
      for (final (offset, item) in batch.indexed) {
        _insert(gap + 1 + offset, item);
      }
      if (missing.isEmpty) {
        _remove(gap);
        final next = _items.skip(gap).map(_unreadAtFirst).nonNulls.firstOrNull;
        for (final window in _windows) {
          window._filled(gapId, next?.messageId);
        }
      } else {
        _replace(
          gap,
          TimelineItem.gap(id: gapId, state: const GapState.open()),
        );
      }
    });
    if (!isUnread) return;
    final unread = [...batch.map(_unreadAtFirst).nonNulls];
    _count(
      unread: current.unread + unread.length,
      mentions:
          current.unreadMentions +
          unread.where((message) => message.mentionsMe).length,
    );
  }

  // The state.

  void _count({required int unread, required int mentions}) =>
      current = ConversationState(
        noSend: current.noSend,
        unread: unread,
        unreadMentions: mentions,
        mute: current.mute,
        mayMentionEveryone: current.mayMentionEveryone,
        otherAccounts: current.otherAccounts,
      );

  /// The notifications are as [mute] says from now on: a channel has those
  /// of its community, which the user can set on the community's page too.
  void showMute(MuteState mute) => current = ConversationState(
    noSend: current.noSend,
    unread: current.unread,
    unreadMentions: current.unreadMentions,
    mute: mute,
    mayMentionEveryone: current.mayMentionEveryone,
    otherAccounts: current.otherAccounts,
  );

  /// Whether the user may change anything here at all.
  void _checkWriting() {
    switch (current.noSend) {
      case NoSendReason_Archive():
        throw MockErrors.unsupported;
      case NoSendReason_AccountReadOnly():
        throw MockErrors.noSession;
      default:
    }
  }

  void _checkSending() {
    _checkWriting();
    switch (current.noSend) {
      case null ||
          NoSendReason_ChatAlert() ||
          NoSendReason_Archive() ||
          NoSendReason_AccountReadOnly():
        return;
      case NoSendReason_PeerBlocked():
        throw MockChatErrors.peerBlocked;
      case NoSendReason_ChatNotActive():
        throw MockChatErrors.wrongState;
      case NoSendReason_AdminsOnly() ||
          NoSendReason_MutedAll() ||
          NoSendReason_Muted() ||
          NoSendReason_CommunityClosing() ||
          NoSendReason_NotInChannel():
        throw MockCommunityErrors.forbidden;
    }
  }

  // Attachments.

  MessageContent _contentOf(NewContent content) {
    const leaving = AttachmentState.transferring();
    return switch (content) {
      NewContent_Text(:final text, :final mentions) => _textOf(text, mentions),
      NewContent_Image(:final name) => MessageContent.image(
        file: AttachmentInfo(name: name, state: leaving),
      ),
      NewContent_Voice(:final path, :final durationMs, :final waveform) =>
        MessageContent.voice(
          file: AttachmentInfo(name: _nameIn(path), state: leaving),
          durationMs: durationMs,
          waveform: waveform,
        ),
      NewContent_File(:final name) => MessageContent.file(
        file: AttachmentInfo(name: name, state: leaving),
      ),
    };
  }

  /// The text without the white space around it, and with the mentions where
  /// they are in it then.
  static MessageContent _textOf(String text, List<Mention> mentions) {
    final trimmed = text.trim();
    final members = {
      for (final mention in mentions)
        if (mention.target case MentionTarget_Member(:final memberId)) memberId,
    };
    if (trimmed.isEmpty ||
        trimmed.runes.length > maxTextLength ||
        members.length > maxMentions) {
      throw MockErrors.invalidInput;
    }
    final before = text.length - text.trimLeft().length;
    return MessageContent.text(
      text: trimmed,
      mentions: [
        for (final mention in mentions)
          Mention(
            start: mention.start - before,
            end: mention.end - before,
            target: mention.target,
          ),
      ],
    );
  }

  static String _nameIn(String path) =>
      path.substring(path.lastIndexOf('/') + 1);

  static AttachmentInfo? _attachmentOf(MessageContent content) =>
      switch (content) {
        MessageContent_Image(:final file) => file,
        MessageContent_Voice(:final file) => file,
        MessageContent_File(:final file) => file,
        _ => null,
      };

  AttachmentInfo _attachment(String messageId) {
    final content = _messageAt(_indexOf(messageId))!.content;
    if (content is MessageContent_Recalled) throw MockErrors.notFound;
    return _attachmentOf(content) ?? (throw MockErrors.invalidInput);
  }

  void _setAttachment(String messageId, AttachmentState state) =>
      changeMessage(messageId, (message) {
        final content = message.content;
        final old = _attachmentOf(content);
        if (old == null) return message;
        final file = AttachmentInfo(
          name: old.name,
          size: old.size,
          mediaType: old.mediaType,
          state: state,
        );
        return message.copy(
          content: switch (content) {
            MessageContent_Image(:final width, :final height) =>
              MessageContent.image(file: file, width: width, height: height),
            MessageContent_Voice(:final durationMs, :final waveform) =>
              MessageContent.voice(
                file: file,
                durationMs: durationMs,
                waveform: waveform,
              ),
            _ => MessageContent.file(file: file),
          },
        );
      });
}

/// The mock of [MessageWindow]: a stretch of its [MockConversation], from
/// the item at `_first` to the one before `_last`.
class MockMessageWindow with MockOpaque implements MessageWindow {
  MockMessageWindow._(this._conversation, this._first, this._last, this._place);

  final MockConversation _conversation;
  WindowPlace _place;
  final _changes = StreamController<List<TimelineDiff>>.broadcast(sync: true);
  late final MockValue<WindowEdges> _edges = MockValue(_edgesNow);
  final List<TimelineDiff> _batch = [];
  int _first;
  int _last;

  /// Set while the app waits for more at that end, or after it failed.
  WindowEdge? _older;
  WindowEdge? _newer;

  /// How many items the window has.
  int get length => _last - _first;

  @override
  void dispose() {
    _conversation._windows.remove(this);
    super.dispose();
  }

  @override
  WindowPlace place() => _place;

  @override
  Stream<List<TimelineDiff>> items() => Stream<List<TimelineDiff>>.multi((
    listener,
  ) {
    listener.add([
      TimelineDiff.reset(items: _conversation._items.sublist(_first, _last)),
    ]);
    final changes = _changes.stream.listen(listener.add);
    listener.onCancel = changes.cancel;
  });

  @override
  Stream<WindowEdges> edges() => _edges.stream();

  @override
  Future<void> loadOlder() async {
    if (_edgesNow.older is WindowEdge_End || _older is WindowEdge_Loading) {
      return;
    }
    _older = const WindowEdge.loading();
    _flush();
    _older = await _failure();
    if (_older == null) {
      final first = max(0, _first - MockConversation.batchSize);
      for (var index = first; index < _first; index++) {
        _batch.add(
          TimelineDiff.insert(
            index: index - first,
            item: _conversation._items[index],
          ),
        );
      }
      _first = first;
      while (length > MockConversation.windowLimit) {
        _last--;
        _batch.add(TimelineDiff.remove(index: length));
      }
    }
    _flush();
  }

  @override
  Future<void> loadNewer() async {
    if (_edgesNow.newer is WindowEdge_End || _newer is WindowEdge_Loading) {
      return;
    }
    _newer = const WindowEdge.loading();
    _flush();
    _newer = await _failure();
    if (_newer == null) {
      final last = min(
        _conversation._items.length,
        _last + MockConversation.batchSize,
      );
      while (_last < last) {
        _batch.add(
          TimelineDiff.insert(index: length, item: _conversation._items[_last]),
        );
        _last++;
      }
      while (length > MockConversation.windowLimit) {
        _first++;
        _batch.add(const TimelineDiff.remove(index: 0));
      }
    }
    _flush();
  }

  @override
  Future<void> fillGap({required String gapId}) =>
      _conversation._fillGap(gapId);

  Future<WindowEdge?> _failure() async {
    try {
      await _conversation._fetch();
      return null;
    } on UsirError catch (error) {
      return WindowEdge.failed(error: error);
    }
  }

  WindowEdges get _edgesNow => WindowEdges(
    older: _first == 0
        ? WindowEdge.end(start: _conversation.start)
        : _older ?? const WindowEdge.more(),
    newer: _last == _conversation._items.length
        ? const WindowEdge.end()
        : _newer ?? const WindowEdge.more(),
  );

  void _inserted(int index, TimelineItem item) {
    // The list has the new item already.
    final reachedTheEnd = _last == _conversation._items.length - 1;
    if (index < _first || (index == _first && _first > 0)) {
      _first++;
      _last++;
      return;
    }
    if (index > _last || (index == _last && !reachedTheEnd)) return;
    final full = length == MockConversation.windowLimit;
    // Full, and at the end: the item stays outside, and the newer end has
    // more.
    if (full && index == _last) return;
    _batch.add(TimelineDiff.insert(index: index - _first, item: item));
    _last++;
    if (!full) return;
    if (index - _first < length ~/ 2) {
      _last--;
      _batch.add(TimelineDiff.remove(index: length));
    } else {
      _first++;
      _batch.add(const TimelineDiff.remove(index: 0));
    }
  }

  void _replaced(int index, TimelineItem item) {
    if (index < _first || index >= _last) return;
    _batch.add(TimelineDiff.update(index: index - _first, item: item));
  }

  void _removed(int index) {
    if (index < _first) {
      _first--;
      _last--;
    } else if (index < _last) {
      _last--;
      _batch.add(TimelineDiff.remove(index: index - _first));
    }
  }

  /// Nothing is missing any more at the gap [gapId]. If what was unread began
  /// there, it begins with [next] now.
  void _filled(String gapId, String? next) {
    if (_place.firstUnread != gapId) return;
    _place = WindowPlace(
      messageId: _place.messageId == gapId ? next : _place.messageId,
      firstUnread: next,
    );
  }

  void _flush() {
    if (_batch.isNotEmpty) {
      final batch = [..._batch];
      _batch.clear();
      _changes.add(batch);
    }
    final edges = _edgesNow;
    if (edges != _edges.value) _edges.value = edges;
  }
}

/// The ID of [item].
String mockItemId(TimelineItem item) => switch (item) {
  TimelineItem_Message(:final message) => message.messageId,
  TimelineItem_Note(:final id) => id,
  TimelineItem_Gap(:final id) => id,
};

/// What the user may do with a message of their own that is [sending].
List<MessageAction> mockActions(SendState sending) => switch (sending) {
  SendState_Sending() => const [MessageAction.recall],
  SendState_AsksForServer() || SendState_Waiting(reason: .myChoice) => const [
    MessageAction.allowServer,
    MessageAction.recall,
  ],
  SendState_Failed() || SendState_Waiting(reason: .fromBackup) => const [
    MessageAction.sendNow,
    MessageAction.recall,
  ],
  SendState_Waiting() => const [MessageAction.recall],
  SendState_Sent() ||
  SendState_Delivered() ||
  SendState_NotReceived() ||
  SendState_NotRecalled() => const [
    MessageAction.quote,
    MessageAction.forward,
    MessageAction.recall,
  ],
};

/// What an answer to [message] shows of it; `null` for one that nobody
/// vouches for.
QuotedMessage? mockQuoted(MessageView message) {
  final (kind, text) = switch (message.content) {
    MessageContent_Text(:final text) => (
      PreviewKind.text,
      String.fromCharCodes(text.runes.take(100)),
    ),
    MessageContent_Image() => (PreviewKind.image, null),
    MessageContent_Voice() => (PreviewKind.voice, null),
    MessageContent_File(:final file) => (
      (file.mediaType ?? '').startsWith('video/')
          ? PreviewKind.video
          : PreviewKind.file,
      file.name,
    ),
    MessageContent_Recalled() => (PreviewKind.recalled, null),
    MessageContent_Unreadable() ||
    MessageContent_Unknown() => (PreviewKind.unknown, null),
    MessageContent_Unvouched() => (null, null),
  };
  if (kind == null) return null;
  return QuotedMessage(
    senderName: message.sender?.name,
    outgoing: message.outgoing,
    kind: kind,
    text: text,
  );
}

/// Copies of a message with something else in them.
extension MockMessageCopy on MessageView {
  /// This message with what is given; `null` leaves a field as it is.
  MessageView copy({
    int? sentAtMs,
    MessageContent? content,
    Quote? quote,
    SendState? sending,
    MessagePath? path,
    List<MessageAction>? actions,
    bool? deletedByOperator,
  }) => MessageView(
    messageId: messageId,
    sender: sender,
    outgoing: outgoing,
    sentAtMs: sentAtMs ?? this.sentAtMs,
    content: content ?? this.content,
    quote: quote ?? this.quote,
    mentionsMe: mentionsMe,
    unproven: unproven,
    deletedByOperator: deletedByOperator ?? this.deletedByOperator,
    sending: sending ?? this.sending,
    path: path ?? this.path,
    actions: actions ?? this.actions,
  );
}
