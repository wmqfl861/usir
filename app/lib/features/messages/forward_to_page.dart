// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/chats.dart';
import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/conversation.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import '../communities/community_parts.dart';
import '../communities/community_texts.dart';
import '../communities/community_value.dart';
import '../conversation/attachments.dart';
import '../conversation/chosen_file.dart';
import '../conversation/conversation_host.dart';
import '../conversation/file_names.dart';
import '../conversation/l10n/conversation_localizations.dart';
import '../conversation/message_files.dart';
import '../conversation/message_texts.dart';
import '../conversation/opened_conversation.dart';
import '../conversation/thumbnail.dart';
import 'alert_card.dart';
import 'chat_texts.dart';
import 'l10n/messages_localizations.dart';

/// A message that the user forwards: one of the messages that a page shows,
/// whose file is with that page.
typedef ForwardedMessage = ({
  MessageView message,
  ShownMessages messages,
  FileHost host,
});

/// Where a message goes that the user forwards.
@immutable
sealed class ForwardPlace {
  const ForwardPlace();

  /// What the core library calls it.
  ForwardTarget get target;

  /// Opens the conversation that is there.
  Future<Conversation> open(UsirApp core);
}

/// To a private chat.
final class ChatPlace extends ForwardPlace {
  const ChatPlace(this.chat);

  /// The chat.
  final ChatSummary chat;

  @override
  ForwardTarget get target => ForwardTarget.chat(chatId: chat.chatId);

  @override
  Future<Conversation> open(UsirApp core) =>
      core.chats().openConversation(chatId: chat.chatId);
}

/// To a channel of a community.
final class ChannelPlace extends ForwardPlace {
  const ChannelPlace(this.community, this.channel);

  /// The community.
  final CommunityView community;

  /// The channel.
  final ChannelView channel;

  @override
  ForwardTarget get target => ForwardTarget.channel(
    communityId: community.communityId,
    key: channel.key,
  );

  @override
  Future<Conversation> open(UsirApp core) => withCommunity(
    core,
    community.communityId,
    (community) => community.openChannel(key: channel.key),
  );
}

/// Shows where a message goes that the user forwards and what goes there, and
/// sends it when they say so. A file that is not on this phone comes here
/// first. The page closes with `true` once the message is there.
class ForwardToPage extends StatefulWidget {
  const ForwardToPage({super.key, required this.what, required this.place});

  /// The message.
  final ForwardedMessage what;

  /// Where it goes.
  final ForwardPlace place;

  @override
  State<ForwardToPage> createState() => _ForwardToPageState();
}

class _ForwardToPageState extends State<ForwardToPage> {
  late MessageView _message = widget.what.message;

  final _open = UserAction();
  Conversation? _there;
  StreamSubscription<ConversationState>? _states;
  ConversationState? _state;

  /// Which way a file goes there; `null` while nobody knows.
  FileRoute? _route;
  Future<void>? _asksRoute;

  final _fetch = UserAction();
  final _send = UserAction();

  /// Whether the user has said that it goes: then it does as soon as it is on
  /// this phone.
  bool _goes = false;

  /// Whether it was asked for since then.
  bool _asked = false;

  FileHost get _host => widget.what.host;

  AttachmentInfo? get _file => attachmentOf(_message.content);

  /// Where the file is. A text is always here.
  AttachmentState get _here => switch (_file) {
    null => const AttachmentState.local(),
    final file => stateHere(_message, file),
  };

  @override
  void initState() {
    super.initState();
    widget.what.messages.addListener(_onChange);
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_there == null && !_open.running) unawaited(_onOpen());
  }

  @override
  void dispose() {
    widget.what.messages.removeListener(_onChange);
    unawaited(_states?.cancel());
    _there?.letGo();
    _open.dispose();
    _fetch.dispose();
    _send.dispose();
    super.dispose();
  }

  void _onChange() {
    final now = widget.what.messages.message(_message.messageId);
    if (now == null || now == _message) return;
    setState(() {
      _message = now;
      if (_here is AttachmentState_Failed) _goes = false;
    });
    _goOn();
  }

  // Where it goes.

  Future<void> _onOpen() {
    final core = CoreScope.of(context);
    return _open.run(() async {
      final there = await widget.place.open(core);
      if (!mounted) return there.letGo();
      _there = there;
      _states = there.state().listen((state) => setState(() => _state = state));
      if (_file != null) unawaited(_askRoute());
    });
  }

  Future<void> _askRoute() => _asksRoute ??= () async {
    try {
      final route = await _there!.fileRoute();
      if (mounted) setState(() => _route = route);
    } on UsirError {
      // Then the message says so when it does not arrive.
    } finally {
      _asksRoute = null;
    }
  }();

  /// Fails when the file is larger than what goes there now.
  Future<void> _checkSize() async {
    final size = _file?.size;
    if (size == null) return;
    bool tooLarge() => switch (_route?.maxBytes) {
      null => false,
      final most => size > most,
    };
    // Another way may be open by now.
    if (_route == null || tooLarge()) await _askRoute();
    if (tooLarge()) throw tooLargeToSend(_route!.maxBytes!.toInt());
  }

  // On its way.

  Future<void> _onForward() async {
    _fetch.clear();
    if (!await _send.run(_checkSize) || !mounted) return;
    setState(() {
      _goes = true;
      _asked = false;
    });
    _goOn();
  }

  /// Takes the next step once the last one is done.
  void _goOn() {
    if (!_goes || _fetch.running || _send.running) return;
    switch (_here) {
      case AttachmentState_Remote() || AttachmentState_Failed():
        if (!_asked) unawaited(_bringHere());
      case AttachmentState_Local():
        unawaited(_forward());
      case AttachmentState_Transferring() ||
          AttachmentState_Paused() ||
          AttachmentState_Gone():
        break;
    }
  }

  Future<void> _bringHere() async {
    _asked = true;
    final comes = await _fetch.run(
      () => _host.conversation.download(messageId: _message.messageId),
    );
    if (!mounted) return;
    if (!comes) return setState(() => _goes = false);
    _goOn();
  }

  void _onStop() {
    setState(() => _goes = false);
    unawaited(
      _fetch.run(
        () => _host.conversation.cancelDownload(messageId: _message.messageId),
      ),
    );
  }

  Future<void> _forward() async {
    final sent = await _send.run(
      () => _host.conversation.forward(
        messageId: _message.messageId,
        to: widget.place.target,
      ),
    );
    if (!mounted) return;
    if (!sent) return setState(() => _goes = false);
    toast(context, MessagesLocalizations.of(context).messagesForwarded);
    closePageOf(context, true);
  }

  // What it looks like.

  String _describe(BuildContext context, UsirError error) =>
      switch (widget.place) {
        ChatPlace() => chatErrorText(context, error),
        ChannelPlace() => memberErrorText(context, error),
      };

  @override
  Widget build(BuildContext context) {
    final texts = MessagesLocalizations.of(context);
    return switch (_message.content) {
      MessageContent_Text() ||
      MessageContent_Image() ||
      MessageContent_Voice() ||
      MessageContent_File() => ListenableBuilder(
        listenable: Listenable.merge([_open, _fetch, _send]),
        builder: (context, _) => UsirPage(
          title: texts.messagesForwardTo,
          children: [
            _Place(place: widget.place),
            if (widget.place case ChannelPlace(:final community)
                when community.joinMode == JoinMode.open)
              const JoinModeNotice(mode: JoinMode.open),
            Section(
              footer: [
                texts.messagesForwardNote,
                if (_message.content
                    case MessageContent_File(:final file) ||
                        MessageContent_Image(:final file)
                    when mayTellWhere(file.name ?? ''))
                  ConversationLocalizations.of(context).conversationFileAsItIs,
                ?_way(context),
                if (_here is AttachmentState_Remote && !_goes)
                  texts.messagesForwardDownload,
              ].join('\n'),
              children: [_Content(message: _message, host: _host)],
            ),
            _next(context),
          ],
        ),
      ),
      _ => UsirPage.custom(
        title: texts.messagesForwardTo,
        body: PagePlaceholder(
          icon: Icons.block,
          title: texts.messagesForwardGone,
          text: texts.messagesForwardGoneText,
        ),
      ),
    };
  }

  /// Which way a file goes, and how large it may be. A voice message is
  /// always small enough, so it matters only whether it can go now.
  String? _way(BuildContext context) => switch ((_route, _message.content)) {
    (null, _) => null,
    (FileRoute(:final path), MessageContent_Voice()) =>
      path == null && widget.place is ChatPlace
          ? MessagesLocalizations.of(context).messagesForwardVoiceWaits
          : null,
    (final route?, _) => routeText(
      context,
      route,
      inChannel: widget.place is ChannelPlace,
    ),
  };

  /// The button that sends it, or what is in the way.
  Widget _next(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    if (_open.error case final error?) {
      return ErrorNotice(
        error: error,
        text: _describe(context, error),
        actions: [
          UsirButton(
            key: const Key('forward.open'),
            label: CommonLocalizations.of(context).commonRetry,
            rank: ButtonRank.plain,
            expand: false,
            onPressed: _onOpen,
          ),
        ],
      );
    }
    if (_state?.noSend case final reason?) {
      return switch ((reason, widget.place)) {
        (NoSendReason_ChatAlert(:final alert), ChatPlace(:final chat)) =>
          ChatAlertCard(chat: chat, alert: alert),
        _ => WhyNoSending(
          reason: reason,
          builder: (context, text) =>
              NoticeCard(key: const Key('forward.closed'), text: text),
        ),
      };
    }
    final here = _here;
    if (here is AttachmentState_Gone) {
      return NoticeCard(
        text: switch (_message.content) {
          MessageContent_Image() => texts.conversationImageGone,
          MessageContent_Voice() => texts.conversationVoiceGone,
          _ => texts.conversationFileGone,
        },
      );
    }
    final failed = here is AttachmentState_Failed && !_fetch.running;
    if (_goes && here is! AttachmentState_Local && !failed) {
      return _Download(
        message: _message,
        host: _host,
        paused: here is AttachmentState_Paused,
        onStop: _onStop,
      );
    }
    final (error, describe) = switch ((_send.error, _fetch.error, here)) {
      (final error?, _, _) => (error, _describe),
      (_, final error?, _) => (error, _host.describe),
      (_, _, AttachmentState_Failed(:final error)) when _asked => (
        error,
        _host.describe,
      ),
      _ => (null, _describe),
    };
    return Column(
      spacing: Gaps.m,
      children: [
        if (error != null)
          ErrorNotice(error: error, text: describe(context, error)),
        UsirButton(
          key: const Key('forward.send'),
          label: texts.conversationForward,
          icon: Icons.shortcut,
          busy: _state == null || _fetch.running || _send.running,
          onPressed: _onForward,
        ),
      ],
    );
  }
}

/// Where the message goes.
class _Place extends StatelessWidget {
  const _Place({required this.place});

  final ForwardPlace place;

  @override
  Widget build(BuildContext context) => switch (place) {
    ChatPlace(:final chat) => ProfileHeader(
      avatar: ChatAvatar(chat: chat, size: ProfileHeader.avatarSize),
      name: chatName(context, chat),
      line: accountBelowName(chat),
    ),
    ChannelPlace(:final community, :final channel) => ProfileHeader(
      avatar: CommunityAvatar.of(community, size: ProfileHeader.avatarSize),
      name: communityName(context, community.name),
      line: MessagesLocalizations.of(context)
          .messagesForwardChannel(channelName(context, channel.name)),
    ),
  };
}

/// What goes there: the beginning of a text, a small picture, or what kind of
/// file it is.
class _Content extends StatelessWidget {
  const _Content({required this.message, required this.host});

  final MessageView message;
  final FileHost host;

  /// How many lines of a text there are.
  static const _lines = 8;

  /// How high the place for a picture is.
  static const _picture = 200.0;

  @override
  Widget build(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    final colors = UsirColors.of(context);
    Widget file(IconData icon, Widget name, BigInt? size) => Row(
      spacing: Gaps.m,
      children: [
        Icon(icon, size: 32, color: colors.accent),
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              name,
              if (size != null)
                Text(
                  byteSize(context, size.toInt()),
                  style: Theme.of(context).textTheme.bodySmall!
                      .copyWith(color: colors.muted),
                ),
            ],
          ),
        ),
      ],
    );
    return Padding(
      padding: const EdgeInsets.all(Gaps.l),
      child: switch (message.content) {
        MessageContent_Text(:final text) => Text(
          text,
          maxLines: _lines,
          overflow: TextOverflow.ellipsis,
          style: Theme.of(context).textTheme.bodyLarge,
        ),
        MessageContent_Image() => SizedBox(
          height: _picture,
          child: Image(
            image: Thumbnail(
              conversation: host.conversation,
              conversationId: host.conversationId,
              messageId: message.messageId,
            ),
            fit: BoxFit.scaleDown,
            semanticLabel: texts.conversationImageLabel,
            frameBuilder: (context, child, frame, atOnce) => frame == null
                ? Icon(Icons.image_outlined, color: colors.outline)
                : child,
            errorBuilder: (context, error, stack) => file(
              Icons.image_outlined,
              Text(texts.conversationImageLabel),
              null,
            ),
          ),
        ),
        MessageContent_Voice(:final durationMs) => file(
          Icons.mic_none,
          Text(texts.conversationVoiceLabel(voiceLength(durationMs))),
          null,
        ),
        MessageContent_File(file: final info) => file(
          fileIcon(info.name),
          FileName(name: info.name, maxLines: 3),
          info.size,
        ),
        _ => const SizedBox.shrink(),
      },
    );
  }
}

/// How far the file is on its way to this phone, before it goes on.
class _Download extends StatelessWidget {
  const _Download({
    required this.message,
    required this.host,
    required this.paused,
    required this.onStop,
  });

  final MessageView message;
  final FileHost host;
  final bool paused;
  final VoidCallback onStop;

  @override
  Widget build(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    final style = Theme.of(context).textTheme.bodyMedium!
        .copyWith(color: UsirColors.of(context).muted);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      spacing: Gaps.m,
      children: [
        if (paused)
          Text(texts.conversationPaused, style: style)
        else
          TransferValue(
            conversation: host.conversation,
            messageId: message.messageId,
            builder: (context, progress) =>
                TransferLine(progress: progress, style: style),
          ),
        Text(
          MessagesLocalizations.of(context).messagesForwardWaiting,
          style: style,
        ),
        UsirButton(
          key: const Key('forward.stop'),
          label: texts.conversationStopDownload,
          rank: ButtonRank.secondary,
          onPressed: onStop,
        ),
      ],
    );
  }
}
