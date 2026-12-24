// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/chats.dart';
import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/conversation.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../common/common.dart';
import '../communities/channel_tabs.dart';
import '../communities/community_texts.dart';
import '../communities/community_value.dart';
import '../conversation/conversation_host.dart';
import '../conversation/conversation_view.dart';
import '../messages/chat_texts.dart';
import 'l10n/reports_localizations.dart';
import 'operator_subject.dart';

/// The page on which the user picks the messages that go with a report to
/// the operators: the conversation as they know it, with a sign before every
/// message that says whether it is picked. What they pick stays picked,
/// whichever way they leave the page.
class ChooseMessagesPage extends StatelessWidget {
  const ChooseMessagesPage({
    super.key,
    required this.subject,
    required this.choice,
    this.first,
  });

  /// What the user reports.
  final OperatorSubject subject;

  /// What they have picked.
  final EvidenceChoice choice;

  /// The one of them to show first; the one that they picked first unless it
  /// says something else.
  final Evidence? first;

  @override
  Widget build(BuildContext context) => UsirPage.custom(
    title: ReportsLocalizations.of(context).reportsChooseMessages,
    body: LayoutBuilder(
      builder: (context, constraints) => Column(
        children: [
          Expanded(
            child: MediaQuery.removePadding(
              context: context,
              removeBottom: true,
              child: switch (subject) {
                ReportedCommunity(:final communityId) => CommunityValue(
                  communityId: communityId,
                  builder: (context, community, {required loaded}) => loaded
                      ? _Channels(
                          channels: [
                            for (final channel
                                in community?.channels ?? const <ChannelView>[])
                              if (channel.roomId != null) channel,
                          ],
                          communityId: communityId,
                          choice: choice,
                          first: first,
                        )
                      : const PageLoading(),
                ),
                ReportedChat(:final chat) => _chat(context, chat),
              },
            ),
          ),
          ConstrainedBox(
            // The messages keep some room above very large text.
            constraints: BoxConstraints(maxHeight: constraints.maxHeight * 0.5),
            child: SingleChildScrollView(
              primary: false,
              child: _Chosen(choice: choice),
            ),
          ),
        ],
      ),
    ),
  );

  Widget _chat(BuildContext context, ChatSummary chat) => ConversationView(
    id: chat.chatId,
    open: (core) => core.chats().openConversation(chatId: chat.chatId),
    start: _startIn(null, choice, first),
    describe: chatErrorText,
    writes: false,
    choosing: _Picked(
      choice: choice,
      channel: null,
      onFull: () => _tellFull(context),
    ),
  );
}

/// The messages of a community, one channel at a time.
class _Channels extends StatefulWidget {
  const _Channels({
    required this.channels,
    required this.communityId,
    required this.choice,
    required this.first,
  });

  /// The channels that this phone may have messages of.
  final List<ChannelView> channels;
  final String communityId;
  final EvidenceChoice choice;

  /// The message to show first, if not the one picked first.
  final Evidence? first;

  @override
  State<_Channels> createState() => _ChannelsState();
}

class _ChannelsState extends State<_Channels> {
  /// The key of the channel that shows.
  late String? _key =
      (widget.first ?? widget.choice.messages.firstOrNull)?.channel;

  ChannelView? get _current {
    final channels = widget.channels;
    return channels.where((channel) => channel.key == _key).firstOrNull ??
        channels.where((c) => c.kind == ChannelKind.chat).firstOrNull ??
        channels.firstOrNull;
  }

  @override
  Widget build(BuildContext context) {
    final current = _current;
    if (current == null) {
      return PagePlaceholder(
        icon: Icons.chat_bubble_outline,
        title: ReportsLocalizations.of(context).reportsNothingToChoose,
      );
    }
    final id = widget.communityId;
    return Column(
      children: [
        ChannelTabs(
          channels: widget.channels,
          current: current.key,
          muted: true,
          onChoose: (key) => setState(() => _key = key),
        ),
        Expanded(
          child: ConversationView(
            // Every channel is a conversation of its own.
            key: ValueKey(current.key),
            id: current.roomId!,
            open: (core) => withCommunity(
              core,
              id,
              (community) => community.openChannel(key: current.key),
            ),
            start: _startIn(current.key, widget.choice, widget.first),
            describe: memberErrorText,
            showsSenders: true,
            writes: false,
            choosing: _Picked(
              choice: widget.choice,
              channel: current.key,
              onFull: () => _tellFull(context),
            ),
          ),
        ),
      ],
    );
  }
}

/// Where the user starts to look in a [channel], or in a private chat: at the
/// [first] message or else at what they have picked, if any of that is there,
/// and otherwise at the end.
WindowStart _startIn(String? channel, EvidenceChoice choice, Evidence? first) {
  final there = [
    ?first,
    ...choice.messages,
  ].where((message) => message.channel == channel).firstOrNull;
  return there == null
      ? const WindowStart.latest()
      : WindowStart.message(messageId: there.messageId);
}

void _tellFull(BuildContext context) =>
    toast(context, ReportsLocalizations.of(context).reportsChosenMost);

/// What the user picks in one conversation.
class _Picked implements MessageChoosing {
  _Picked({required this.choice, required this.channel, required this.onFull});

  final EvidenceChoice choice;

  /// The key of the channel, `null` in a private chat.
  final String? channel;

  /// Called when the user wants one more than there can be.
  final VoidCallback onFull;

  Evidence _of(MessageView message) =>
      (channel: channel, messageId: message.messageId);

  @override
  bool offers(MessageView message) =>
      !message.outgoing && message.actions.contains(MessageAction.report);

  @override
  bool has(MessageView message) => choice.has(_of(message));

  @override
  void toggle(MessageView message) {
    if (!choice.toggle(_of(message))) onFull();
  }

  @override
  void addListener(VoidCallback listener) => choice.addListener(listener);

  @override
  void removeListener(VoidCallback listener) => choice.removeListener(listener);
}

/// How many messages the user has picked, and the way back.
class _Chosen extends StatelessWidget {
  const _Chosen({required this.choice});

  final EvidenceChoice choice;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: choice,
    builder: (context, _) {
      final texts = ReportsLocalizations.of(context);
      return ClosedPanel(
        text: choice.count == 0
            ? texts.reportsChooseHint
            : texts.reportsChosenOf(choice.count),
        children: [
          UsirButton(
            key: const Key('choose.done'),
            label: CommonLocalizations.of(context).commonDone,
            onPressed: () => closePage(context),
          ),
        ],
      );
    },
  );
}
