// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/conversation.dart';
import '../../design/design.dart';
import '../../shell/core_picture.dart';
import '../common/common.dart';
import 'attachments.dart';
import 'bubble_layout.dart';
import 'conversation_host.dart';
import 'l10n/conversation_localizations.dart';
import 'message_files.dart';
import 'message_meta.dart';
import 'message_text.dart';
import 'message_texts.dart';
import 'timeline.dart';
import 'timeline_lines.dart';
import 'quote_block.dart';

/// An item of a conversation, with the lines that part it from the others.
class TimelineRowView extends StatelessWidget {
  const TimelineRowView({
    super.key,
    required this.row,
    required this.host,
    this.highlighted = false,
  });

  /// The item.
  final TimelineRow row;

  /// The page around it.
  final ConversationHost host;

  /// Whether the user just came here, to this message.
  final bool highlighted;

  @override
  Widget build(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (row.day case final day?)
          TimelineDivider(text: dayText(context, day)),
        if (row.beginsNew)
          TimelineDivider(
            key: const Key('timeline.new'),
            text: texts.conversationNewMessages,
            strong: true,
          ),
        if (row.beginsHandedOver)
          TimelineLine(text: texts.conversationHandedOverFrom),
        switch (row.item) {
          TimelineItem_Message(:final message) => AnimatedContainer(
            duration: const Duration(milliseconds: 300),
            color: highlighted
                ? UsirColors.of(context).infoPanel
                : UsirColors.of(context).infoPanel.withValues(alpha: 0),
            child: ContentWidth(
              child: switch (host.choosing) {
                null => _Message(row: row, message: message, host: host),
                final choosing => _Choosable(
                  row: row,
                  message: message,
                  host: host,
                  choosing: choosing,
                ),
              },
            ),
          ),
          TimelineItem_Note(:final note) => TimelineLine(
            text: noteText(context, note),
            icon: note is TimelineNote_Encrypted ? Icons.lock_outline : null,
          ),
          TimelineItem_Gap(:final id, :final state) => switch (state) {
            GapState_Failed(:final error) when host.source.explains(error) =>
              TimelineLine(
                text: host.source == ContentSource.archive
                    ? texts.conversationArchiveGap
                    : texts.conversationPhoneGap,
              ),
            GapState_Failed() => TimelineLine(
              key: Key('gap.$id'),
              text: texts.conversationGapFailed,
              icon: Icons.refresh,
              onTap: () => host.fillGap(id),
            ),
            GapState_Open() || GapState_Loading() => TimelineLine(
              text: texts.conversationGap,
              busy: true,
            ),
          },
        },
        if (row.endsHandedOver case final end?)
          TimelineLine(
            text: switch (end) {
              HandOverEnd.all => texts.conversationHandedOver,
              HandOverEnd.part => texts.conversationHandedOverTo,
            },
          ),
      ],
    );
  }
}

/// A message where the user picks some, with a sign before it that says
/// whether they have picked it. One that they cannot pick has none.
class _Choosable extends StatelessWidget {
  const _Choosable({
    required this.row,
    required this.message,
    required this.host,
    required this.choosing,
  });

  final TimelineRow row;
  final MessageView message;
  final ConversationHost host;
  final MessageChoosing choosing;

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: choosing,
    // A tap does nothing else here, wherever it lands.
    child: IgnorePointer(
      child: _Message(row: row, message: message, host: host),
    ),
    builder: (context, child) {
      final colors = UsirColors.of(context);
      final offered = choosing.offers(message);
      final chosen = offered && choosing.has(message);
      final line = Row(
        children: [
          SizedBox.square(
            dimension: minTapHeight,
            child: offered
                ? Icon(
                    chosen ? Icons.check_circle : Icons.radio_button_unchecked,
                    color: chosen ? colors.accent : colors.muted,
                  )
                : null,
          ),
          Expanded(child: child!),
        ],
      );
      if (!offered) return line;
      void toggle() => choosing.toggle(message);
      return Semantics(
        container: true,
        checked: chosen,
        label: _inWords(context),
        onTap: toggle,
        excludeSemantics: true,
        child: GestureDetector(
          key: Key('choose.${message.messageId}'),
          behavior: HitTestBehavior.opaque,
          onTap: toggle,
          child: line,
        ),
      );
    },
  );

  /// Who sent it, what it says and when that was.
  String _inWords(BuildContext context) => [
    if (message.outgoing)
      ConversationLocalizations.of(context).conversationMe
    else if (message.sender case final sender?)
      nameOfSender(context, sender.name, inChannel: host.showsSenders),
    switch (message.content) {
      MessageContent_Unvouched(:final reason) => unvouchedText(context, reason),
      final content => contentOnOneLine(context, content),
    },
    sentAtText(context, message, dated: row.dated),
  ].join('\n');
}

/// A message: a line in place of one that is gone or that nobody vouches
/// for, a bubble for any other.
class _Message extends StatelessWidget {
  const _Message({
    required this.row,
    required this.message,
    required this.host,
  });

  final TimelineRow row;
  final MessageView message;
  final ConversationHost host;

  @override
  Widget build(BuildContext context) => switch (message.content) {
    MessageContent_Recalled(:final by) => switch (host.onWhyDeleted) {
      final onWhy? when message.outgoing && by == RecalledBy.operator_ =>
        TimelineLine(
          key: Key('why.${message.messageId}'),
          text: ConversationLocalizations.of(context)
              .conversationDeletedOwnByOperator,
          onTap: () => onWhy(message),
        ),
      _ => TimelineLine(
        text: recalledText(
          context,
          by,
          outgoing: message.outgoing,
          name: host.showsSenders
              ? nameOfSender(context, message.sender?.name, inChannel: true)
              : null,
        ),
      ),
    },
    MessageContent_Unvouched(:final reason, :final text) => _Unvouched(
      reason: reason,
      text: text,
    ),
    _ when message.outgoing || !host.showsSenders => _Side(
      row: row,
      message: message,
      host: host,
    ),
    _ => Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        if (row.leads)
          _Picture(sender: message.sender, host: host)
        else
          const SizedBox(width: minTapHeight),
        Expanded(
          child: _Side(row: row, message: message, host: host),
        ),
      ],
    ),
  };
}

/// The picture of who sent a message of a channel, with the space around it.
class _Picture extends StatelessWidget {
  const _Picture({required this.sender, required this.host});

  final MessageSender? sender;
  final ConversationHost host;

  static const _space = Gaps.m;
  static const _size = minTapHeight - _space;

  @override
  Widget build(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    final sender = this.sender;
    final onTap = host.onSender;
    final picture = Padding(
      padding: const EdgeInsetsDirectional.only(start: _space, top: _space),
      child: Avatar(
        id: sender?.memberId ?? '',
        name: sender?.name,
        image: CorePicture.maybe(context, sender?.avatar, width: _size),
        size: _size,
      ),
    );
    if (sender == null || onTap == null) return picture;
    final name = nameOfSender(context, sender.name, inChannel: true);
    // Who is not in the community any more cannot be told.
    final onMention = sender.role == null ? null : host.onMention;
    final onLongPress = onMention == null ? null : () => onMention(sender);
    return Semantics(
      button: true,
      label: texts.conversationOpenMember(oneLine(name)),
      excludeSemantics: true,
      onTap: () => onTap(sender),
      onLongPress: onLongPress,
      onLongPressHint: onLongPress == null ? null : texts.conversationMention,
      child: GestureDetector(
        key: Key('sender.${sender.memberId}'),
        behavior: HitTestBehavior.opaque,
        onTap: () => onTap(sender),
        onLongPress: onLongPress == null
            ? null
            : () {
                Feedback.forLongPress(context);
                onLongPress();
              },
        child: picture,
      ),
    );
  }
}

/// A bubble on the side of who sent it, with the name above it and what the
/// user has to know about it below.
class _Side extends StatelessWidget {
  const _Side({required this.row, required this.message, required this.host});

  final TimelineRow row;
  final MessageView message;
  final ConversationHost host;

  /// The widest that a bubble gets, for lines that are easy to read.
  static const _widest = 460.0;

  @override
  Widget build(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    final own = message.outgoing;
    final sender = message.sender;
    final named = host.showsSenders && !own;
    final who = own
        ? texts.conversationMe
        : nameOfSender(context, sender?.name, inChannel: named);
    return Padding(
      padding: EdgeInsetsDirectional.only(
        top: row.leads ? Gaps.s : 0,
        start: own ? Gaps.xxl : Gaps.s,
        end: own ? Gaps.m : Gaps.xxl,
      ),
      child: Align(
        alignment: own
            ? AlignmentDirectional.centerEnd
            : AlignmentDirectional.centerStart,
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: _widest),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: own
                ? CrossAxisAlignment.end
                : CrossAxisAlignment.start,
            children: [
              if (named && row.leads) _Name(name: who, role: sender?.role),
              Semantics(
                container: true,
                // The name above is read already.
                label: named && row.leads ? null : who,
                onLongPressHint: ConversationLocalizations.of(context)
                    .conversationMenu,
                child: GestureDetector(
                  key: Key('bubble.${message.messageId}'),
                  behavior: HitTestBehavior.opaque,
                  onLongPress: () {
                    Feedback.forLongPress(context);
                    host.openMenu(message);
                  },
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(
                      minHeight: minTapHeight,
                      minWidth: minTapHeight,
                    ),
                    child: Padding(
                      padding: const EdgeInsets.symmetric(vertical: Gaps.xs),
                      child: _Bubble(row: row, message: message, host: host),
                    ),
                  ),
                ),
              ),
              if (message.unproven == UnprovenReason.oldBackup)
                _Below(
                  text: texts.conversationOldBackup,
                  icon: Icons.help_outline,
                ),
              if (message.deletedByOperator) ...[
                _Below(
                  text: texts.conversationDeletedStillHere,
                  icon: Icons.delete_outline,
                ),
                if (host.onWhyDeleted case final onWhy? when own)
                  UsirButton(
                    key: const Key('message.why'),
                    label: texts.conversationWhyDeleted,
                    rank: ButtonRank.plain,
                    expand: false,
                    onPressed: () => onWhy(message),
                  ),
              ],
              if (message.sending case final sending?)
                _Next(row: row, message: message, sending: sending, host: host),
            ],
          ),
        ),
      ),
    );
  }
}

/// Who sent a message of a channel, and the role in the community.
class _Name extends StatelessWidget {
  const _Name({required this.name, required this.role});

  final String name;
  final CommunityRole? role;

  @override
  Widget build(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    return Row(
      mainAxisSize: MainAxisSize.min,
      spacing: Gaps.xs,
      children: [
        Flexible(
          child: Text(
            oneLine(name),
            maxLines: 1,
            overflow: TextOverflow.ellipsis,
            style: Theme.of(context).textTheme.labelMedium!
                .copyWith(color: UsirColors.of(context).muted),
          ),
        ),
        switch (role) {
          CommunityRole.owner => Tag(
            label: texts.conversationOwner,
            tone: Tone.info,
          ),
          CommunityRole.admin => Tag(
            label: texts.conversationAdmin,
            tone: Tone.info,
          ),
          _ => const SizedBox.shrink(),
        },
      ],
    );
  }
}

/// What a message says, on a colour that tells whose it is.
class _Bubble extends StatelessWidget {
  const _Bubble({required this.row, required this.message, required this.host});

  final TimelineRow row;
  final MessageView message;
  final ConversationHost host;

  @override
  Widget build(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    final colors = UsirColors.of(context);
    final content = message.content;
    final body = switch (content) {
      // A text itself, for a last line that it shares with the time.
      MessageContent_Text(:final text, :final mentions)
          when beginningOf(text) == null =>
        MessageText(text: text, mentions: mentions),
      MessageContent_Text(:final text, :final mentions) => ShortenedText(
        text: text,
        mentions: mentions,
        onWhole: () => host.openText(message),
      ),
      MessageContent_Image() => MessageImage(
        message: message,
        content: content,
        host: host,
      ),
      MessageContent_Voice() => MessageVoice(
        message: message,
        content: content,
        host: host,
      ),
      MessageContent_File(:final file) => MessageFile(
        message: message,
        file: file,
        host: host,
      ),
      MessageContent_Unreadable(:final reason) => _Instead(
        icon: Icons.lock_outline,
        text: switch (reason) {
          UnreadableReason.keyMissing => texts.conversationKeyMissing,
          UnreadableReason.damaged => texts.conversationDamaged,
        },
      ),
      _ => _Instead(
        icon: Icons.system_update_outlined,
        text: texts.conversationUnknown,
      ),
    };
    return DecoratedBox(
      decoration: BoxDecoration(
        color: message.outgoing ? colors.ownBubble : colors.peerBubble,
        borderRadius: BorderRadius.circular(Corners.medium),
      ),
      child: Padding(
        padding: content is MessageContent_Image
            ? const EdgeInsets.all(Gaps.xs)
            : const EdgeInsets.symmetric(horizontal: Gaps.m, vertical: Gaps.s),
        child: BubbleLayout(
          top: switch (message.quote) {
            null => null,
            final quote => _Quoted(quote: quote, host: host),
          },
          body: body,
          meta: Padding(
            // Beside the edge of an image, not on it.
            padding: content is MessageContent_Image
                ? const EdgeInsets.fromLTRB(Gaps.xs, 2, Gaps.xs, 2)
                : EdgeInsets.zero,
            child: MessageMeta(message: message, dated: row.dated),
          ),
        ),
      ),
    );
  }
}

/// The message that another one answers, above it.
class _Quoted extends StatelessWidget {
  const _Quoted({required this.quote, required this.host});

  final Quote quote;
  final ConversationHost host;

  @override
  Widget build(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    final quoted = quote.quoted;
    final name = switch (quoted) {
      null => null,
      QuotedMessage(outgoing: true) => texts.conversationMe,
      QuotedMessage(:final senderName) => oneLine(
        nameOfSender(context, senderName, inChannel: host.showsSenders),
      ),
    };
    final text = quoted == null
        ? texts.conversationQuoteMissing
        : messageOnOneLine(context, quoted.kind, quoted.text);
    void goThere() => host.goTo(quote.messageId);
    return Semantics(
      button: true,
      // Only read out, it would be a part of the message below it.
      label: name == null ? text : texts.conversationQuoteRead(name, text),
      excludeSemantics: true,
      onTap: goThere,
      child: InkWell(
        key: const Key('message.quote'),
        onTap: goThere,
        child: ConstrainedBox(
          constraints: const BoxConstraints(minHeight: minTapHeight),
          child: Align(
            alignment: AlignmentDirectional.centerStart,
            heightFactor: 1,
            child: QuoteBlock(title: name, text: text),
          ),
        ),
      ),
    );
  }
}

/// Why a message does not show, in its place.
class _Instead extends StatelessWidget {
  const _Instead({required this.icon, required this.text});

  final IconData icon;
  final String text;

  @override
  Widget build(BuildContext context) {
    final muted = UsirColors.of(context).muted;
    return Row(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.start,
      spacing: Gaps.s,
      children: [
        Icon(icon, size: 20, color: muted),
        Flexible(
          child: Text(
            text,
            style: Theme.of(context).textTheme.bodyMedium!
                .copyWith(color: muted),
          ),
        ),
      ],
    );
  }
}

/// A few words below a bubble.
class _Below extends StatelessWidget {
  const _Below({required this.text, this.icon, this.tone});

  final String text;
  final IconData? icon;
  final Tone? tone;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    final ink = tone?.ink(colors) ?? colors.muted;
    return Padding(
      padding: const EdgeInsets.only(bottom: Gaps.xs),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.start,
        spacing: Gaps.xs,
        children: [
          if (icon != null) Icon(icon, size: 16, color: ink),
          Flexible(
            child: Text(
              text,
              style: Theme.of(context).textTheme.bodySmall!
                  .copyWith(color: ink),
            ),
          ),
        ],
      ),
    );
  }
}

/// Why an own message has not arrived or is still there, and what the user can
/// do about it.
class _Next extends StatelessWidget {
  const _Next({
    required this.row,
    required this.message,
    required this.sending,
    required this.host,
  });

  final TimelineRow row;
  final MessageView message;
  final SendState sending;
  final ConversationHost host;

  @override
  Widget build(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    final asks = sending is SendState_AsksForServer;
    final actions = message.actions;
    final text = row.explains
        ? sending.explanation(
            context,
            host.describe,
            hasFile: attachmentOf(message.content) != null,
          )
        : null;
    final buttons = [
      if (actions.contains(MessageAction.allowServer))
        _button(
          key: 'message.allow',
          label: asks ? texts.conversationAllow : texts.conversationAllowServer,
          onPressed: () => host.answer(message, allow: true),
        ),
      if (asks)
        _button(
          key: 'message.wait',
          label: texts.conversationKeepWaiting,
          onPressed: () => host.answer(message, allow: false),
        ),
      if (actions.contains(MessageAction.sendNow))
        _button(
          key: 'message.sendNow',
          label: sending is SendState_Failed
              ? CommonLocalizations.of(context).commonRetry
              : texts.conversationSendNow,
          onPressed: () => host.sendNow(message),
        ),
      if (sending is SendState_NotRecalled &&
          actions.contains(MessageAction.recall))
        _button(
          key: 'message.recallAgain',
          label: texts.conversationRecallAgain,
          onPressed: () => host.recallAgain(message),
        ),
    ];
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.end,
      children: [
        if (text != null)
          _Below(
            text: text,
            tone: switch (sending) {
              SendState_Failed() || SendState_NotRecalled() => Tone.danger,
              _ => null,
            },
          ),
        if (buttons.isNotEmpty) Wrap(children: buttons),
        if (host.onNudge case final onNudge? when row.lastToWait)
          _Nudge(nudged: host.nudged, onNudge: onNudge),
      ],
    );
  }

  Widget _button({
    required String key,
    required String label,
    required VoidCallback onPressed,
  }) => UsirButton(
    key: Key(key),
    label: label,
    rank: ButtonRank.plain,
    expand: false,
    onPressed: onPressed,
  );
}

/// Asks the peer to open the app, which is what the message above waits for,
/// and says when the user last did that.
class _Nudge extends StatelessWidget {
  const _Nudge({required this.nudged, required this.onNudge});

  final ValueListenable<Nudged> nudged;
  final VoidCallback onNudge;

  @override
  Widget build(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    return ValueListenableBuilder(
      valueListenable: nudged,
      builder: (context, nudged, _) => Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.end,
        children: [
          if (nudged.at case final at?)
            _Below(text: texts.conversationNudgedAt(timeOfDay(context, at))),
          UsirButton(
            key: const Key('message.nudge'),
            label: nudged.at == null
                ? texts.conversationNudge
                : texts.conversationNudgeAgain,
            rank: ButtonRank.plain,
            expand: false,
            busy: nudged.running,
            onPressed: onNudge,
          ),
        ],
      ),
    );
  }
}

/// In place of a message that the server could have made up. Its text shows
/// only when the user asks for it, with a warning and without a name.
class _Unvouched extends StatefulWidget {
  const _Unvouched({required this.reason, required this.text});

  final UnvouchedReason reason;
  final String? text;

  @override
  State<_Unvouched> createState() => _UnvouchedState();
}

class _UnvouchedState extends State<_Unvouched> {
  bool _shown = false;

  @override
  Widget build(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    final text = widget.text;
    return Column(
      children: [
        TimelineLine(
          text: unvouchedText(context, widget.reason),
          icon: Icons.no_encryption_outlined,
        ),
        if (text != null && !_shown)
          UsirButton(
            key: const Key('message.showAnyway'),
            label: texts.conversationShowAnyway,
            rank: ButtonRank.plain,
            expand: false,
            onPressed: () => setState(() => _shown = true),
          ),
        if (text != null && _shown)
          Padding(
            padding: const EdgeInsets.fromLTRB(Gaps.xl, 0, Gaps.xl, Gaps.s),
            child: NoticeCard(
              tone: Tone.warning,
              title: texts.conversationMaybeMadeUp,
              text: beginningOf(text) ?? text,
            ),
          ),
      ],
    );
  }
}
