// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/chats.dart';
import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/reports.dart';
import '../communities/community_texts.dart';
import '../messages/chat_texts.dart';
import 'l10n/reports_localizations.dart';

/// A message that goes with a report to the operators of servers: the key of
/// its channel, `null` in a private chat, and its ID in the conversation.
typedef Evidence = ({String? channel, String messageId});

/// The messages that the user picks for a report to the operators. They stay
/// picked while the user goes from one channel to another, and when they
/// leave the page for picking and come back to it.
class EvidenceChoice extends ChangeNotifier {
  EvidenceChoice([Iterable<Evidence> messages = const []])
    : _messages = {...messages};

  /// How many can go with a report.
  static const max = 20;

  final Set<Evidence> _messages;

  /// The messages, in the order in which the user picked them.
  List<Evidence> get messages => List.unmodifiable(_messages);

  /// How many there are.
  int get count => _messages.length;

  /// Whether [message] is one of them.
  bool has(Evidence message) => _messages.contains(message);

  /// The one with this ID in its conversation.
  Evidence? byId(String? messageId) =>
      _messages.where((message) => message.messageId == messageId).firstOrNull;

  /// Picks [message], or takes it out again. False when there are as many as
  /// can be: then nothing changes.
  bool toggle(Evidence message) {
    if (!_messages.remove(message)) {
      if (_messages.length >= max) return false;
      _messages.add(message);
    }
    notifyListeners();
    return true;
  }
}

/// What the user reports to the operators of servers.
@immutable
sealed class OperatorSubject {
  const OperatorSubject();

  /// What the core library calls it, together with the [messages] that go
  /// with the report, and [withNote] the [note].
  OperatorReportTarget target({
    List<Evidence> messages = const [],
    bool withNote = false,
  });

  /// What the page is called on which the user reports it.
  String heading(BuildContext context);

  /// Whether this phone may have messages of it.
  bool get hasMessages;

  /// What came with a request for a private chat, if it is one and anything
  /// did.
  String? get note => null;
}

/// A community as a whole: one that the user is or was in, that somebody
/// invited them to, or that they only see from outside.
final class ReportedCommunity extends OperatorSubject {
  const ReportedCommunity({required this.communityId, this.name}) : view = null;

  /// One that is in the user's list.
  ReportedCommunity.of(CommunityView this.view)
    : communityId = view.communityId,
      name = view.name;

  /// Its ID.
  final String communityId;

  /// Its name, if the app knows it.
  final String? name;

  /// What this phone knows of it, if it is in the user's list.
  final CommunityView? view;

  /// Whether the user is in it.
  bool get isMember => view?.state is CommunityState_Member;

  /// Whether the operators of its servers can read everything in it.
  bool get isOpen => view?.joinMode == JoinMode.open;

  @override
  bool get hasMessages =>
      view?.channels.any((channel) => channel.roomId != null) ?? false;

  @override
  OperatorReportTarget target({
    List<Evidence> messages = const [],
    bool withNote = false,
  }) => OperatorReportTarget.community(
    communityId: communityId,
    messages: [
      for (final (:channel, :messageId) in messages)
        ChannelMessage(channel: channel!, messageId: messageId),
    ],
  );

  @override
  String heading(BuildContext context) =>
      ReportsLocalizations.of(context)
          .reportsCommunity(cutTo(16, communityName(context, name)));
}

/// A private chat, or a request for one.
final class ReportedChat extends OperatorSubject {
  const ReportedChat(this.chat);

  /// The chat.
  final ChatSummary chat;

  /// Whether the peer has done something in [chat] that can be reported: a
  /// request of the user's that has no answer or was declined has nothing
  /// of theirs. And whether the phone knows who the peer is.
  static bool offers(ChatSummary chat) => switch (chat.state) {
    ChatState.incoming ||
    ChatState.active ||
    ChatState.peerLeft => !chat.isUnchosen,
    ChatState.requested || ChatState.declined => false,
  };

  /// Whether it is a request that the user has not answered.
  bool get isRequest => chat.state == ChatState.incoming;

  @override
  bool get hasMessages => !isRequest;

  @override
  String? get note => switch (chat.request?.note?.trim()) {
    final note? when isRequest && note.isNotEmpty => note,
    _ => null,
  };

  @override
  OperatorReportTarget target({
    List<Evidence> messages = const [],
    bool withNote = false,
  }) => OperatorReportTarget.chat(
    chatId: chat.chatId,
    messageIds: [for (final message in messages) message.messageId],
    note: withNote,
  );

  @override
  String heading(BuildContext context) =>
      ReportsLocalizations.of(context)
          .reportsMember(cutTo(16, chatName(context, chat)));
}
