// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../common/common.dart';
import 'composer.dart';
import 'conversation_host.dart';
import 'emoji_panel.dart';
import 'l10n/conversation_localizations.dart';
import 'message_texts.dart';
import 'quote_block.dart';

/// Where the user writes: the text, emoji, and the message that it answers.
class InputBar extends StatefulWidget {
  const InputBar({
    super.key,
    required this.composer,
    required this.host,
    this.hint,
    required this.onSent,
  });

  /// What the user writes. It outlives the bar.
  final Composer composer;

  /// The page around it.
  final ConversationHost host;

  /// What the field says while it is empty, if not just that it is for
  /// messages.
  final String? hint;

  /// Called when a message went out.
  final VoidCallback onSent;

  @override
  State<InputBar> createState() => InputBarState();
}

class InputBarState extends State<InputBar> with WidgetsBindingObserver {
  final _focus = FocusNode();
  final _field = GlobalKey();

  /// Whether the emoji show in place of the keyboard.
  bool _emoji = false;

  /// How much of the screen the keyboard covers now, and the most it did.
  double _keyboard = 0;
  double _highest = 0;

  /// How high the emoji are before the keyboard was ever there.
  static const _panelHeight = 280.0;

  Composer get _composer => widget.composer;

  /// Opens the keyboard.
  void focus() {
    setState(() => _emoji = false);
    _focus.requestFocus();
  }

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _focus.addListener(() {
      // Scrolling takes the focus and closes the keyboard; the emoji too.
      if (_emoji && !_focus.hasFocus) setState(() => _emoji = false);
    });
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _measure();
  }

  @override
  void didChangeMetrics() => _measure();

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _focus.dispose();
    super.dispose();
  }

  void _measure() {
    final view = View.of(context);
    final keyboard = view.viewInsets.bottom / view.devicePixelRatio;
    if (keyboard == _keyboard) return;
    // The emoji take the room that the keyboard leaves.
    setState(() {
      _keyboard = keyboard;
      _highest = math.max(_highest, keyboard);
    });
  }

  void _showEmoji() {
    // With the focus, so that the cursor shows where they go.
    _focus.requestFocus();
    setState(() => _emoji = true);
  }

  Future<void> _send() async {
    if (await _composer.send()) widget.onSent();
  }

  @override
  Widget build(BuildContext context) => PopScope(
    canPop: !_emoji,
    onPopInvokedWithResult: (popped, _) {
      if (!popped) setState(() => _emoji = false);
    },
    child: Material(
      color: UsirColors.of(context).surface,
      child: SafeArea(
        top: false,
        child: ListenableBuilder(
          listenable: _composer,
          builder: (context, _) => Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Flexible(
                child: Center(
                  heightFactor: 1,
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(
                      maxWidth: maxContentWidth,
                    ),
                    child: _bar(context),
                  ),
                ),
              ),
              if (_emoji)
                Flexible(
                  child: SizedBox(
                    height: math.max(
                      0,
                      (_highest > 0 ? _highest : _panelHeight) - _keyboard,
                    ),
                    child: ContentWidth(
                      child: EmojiPanel(
                        onChosen: _composer.insert,
                        onDelete: _composer.deleteBefore,
                      ),
                    ),
                  ),
                ),
            ],
          ),
        ),
      ),
    ),
  );

  Widget _bar(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    final colors = UsirColors.of(context);
    final over = _composer.over;
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (_composer.error case final error?)
          Padding(
            padding: const EdgeInsets.fromLTRB(Gaps.m, Gaps.s, Gaps.m, 0),
            child: ErrorNotice(
              error: error,
              text: widget.host.describe(context, error),
            ),
          ),
        if (_composer.replyTo != null)
          Row(
            children: [
              Expanded(
                child: Padding(
                  padding: const EdgeInsetsDirectional.only(start: Gaps.l),
                  child: _answered(context),
                ),
              ),
              IconButton(
                key: const Key('input.cancelReply'),
                tooltip: texts.conversationReplyCancel,
                icon: const Icon(Icons.close),
                onPressed: _composer.answerNothing,
              ),
            ],
          ),
        if (over > 0)
          Padding(
            padding: const EdgeInsets.fromLTRB(Gaps.l, Gaps.s, Gaps.l, 0),
            child: Semantics(
              liveRegion: true,
              child: Text(
                texts.conversationTooLong(Composer.maxLength, over),
                key: const Key('input.tooLong'),
                style: Theme.of(context).textTheme.bodySmall!
                    .copyWith(color: colors.danger),
              ),
            ),
          ),
        Flexible(
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.end,
            children: [
              _button(
                key: 'input.emoji',
                label: _emoji
                    ? texts.conversationKeyboard
                    : texts.conversationEmoji,
                icon: _emoji
                    ? Icons.keyboard_outlined
                    : Icons.emoji_emotions_outlined,
                onPressed: _emoji ? focus : _showEmoji,
              ),
              Expanded(
                child: Padding(
                  padding: const EdgeInsets.symmetric(vertical: Gaps.xs),
                  child: TextField(
                    key: _field,
                    controller: _composer.text,
                    focusNode: _focus,
                    // The emoji go where the cursor is, without a keyboard.
                    readOnly: _emoji,
                    showCursor: true,
                    onTap: _emoji ? focus : null,
                    minLines: 1,
                    maxLines: 5,
                    keyboardType: TextInputType.multiline,
                    textCapitalization: TextCapitalization.sentences,
                    decoration: InputDecoration(
                      hintText: widget.hint ?? texts.conversationField,
                      isDense: true,
                      // As high as the buttons beside it.
                      contentPadding: const EdgeInsets.all(Gaps.m),
                    ),
                  ),
                ),
              ),
              _button(
                key: 'input.send',
                label: texts.conversationSend,
                icon: Icons.send,
                ink: colors.accent,
                onPressed: _composer.ready ? _send : null,
              ),
            ],
          ),
        ),
      ],
    );
  }

  Widget _button({
    required String key,
    required String label,
    required IconData icon,
    Color? ink,
    required VoidCallback? onPressed,
  }) => Padding(
    padding: const EdgeInsets.only(bottom: Gaps.xs),
    child: IconButton(
      key: Key(key),
      tooltip: label,
      color: ink,
      icon: Icon(icon),
      onPressed: onPressed,
    ),
  );

  /// Which message the text answers.
  Widget _answered(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    final message = _composer.answered;
    if (message == null) {
      return QuoteBlock(title: null, text: texts.conversationReplyToUnknown);
    }
    return QuoteBlock(
      title: message.outgoing
          ? texts.conversationReplyToSelf
          : texts.conversationReplyTo(
              oneLine(
                nameOfSender(
                  context,
                  message.sender?.name,
                  inChannel: widget.host.showsSenders,
                ),
              ),
            ),
      text: contentOnOneLine(context, message.content),
    );
  }
}
