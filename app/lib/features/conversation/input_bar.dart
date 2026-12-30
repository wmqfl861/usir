// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';
import 'dart:math' as math;

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/conversation.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../../shell/voice.dart';
import '../common/common.dart';
import 'action_problem.dart';
import 'attach_panel.dart';
import 'chosen_file.dart';
import 'composer.dart';
import 'conversation_host.dart';
import 'emoji_panel.dart';
import 'file_names.dart';
import 'l10n/conversation_localizations.dart';
import 'mentioning.dart';
import 'message_texts.dart';
import 'quote_block.dart';
import 'send_pictures_page.dart';
import 'voice_bar.dart';

/// Where the user writes or speaks: the text, emoji, the message that it
/// answers, and what goes besides text.
class InputBar extends StatefulWidget {
  const InputBar({
    super.key,
    required this.composer,
    required this.host,
    this.hint,
    this.whom,
    this.offersEveryone = false,
    this.tellsMuted = true,
    required this.onSent,
  });

  /// What the user writes. It outlives the bar.
  final Composer composer;

  /// The page around it.
  final ConversationHost host;

  /// What the field says while it is empty, if not just that it is for
  /// messages.
  final String? hint;

  /// Asks the user whom to mention, once they have written an "@"; `null`
  /// where there is nobody to choose from.
  final Future<Mentioned?> Function()? whom;

  /// Whether there is a tick for mentioning everyone.
  final bool offersEveryone;

  /// Whether a mention also reaches those who have muted the conversation.
  final bool tellsMuted;

  /// Called when a message went out.
  final VoidCallback onSent;

  @override
  State<InputBar> createState() => InputBarState();
}

class InputBarState extends State<InputBar> with WidgetsBindingObserver {
  final _focus = FocusNode();
  final _field = GlobalKey();

  /// What shows in place of the keyboard.
  _Panel? _panel;

  /// How much of the screen the keyboard covers now, and the most it did.
  double _keyboard = 0;
  double _highest = 0;

  /// How high a panel is before the keyboard was ever there.
  static const _panelHeight = 280.0;

  /// Whether the user speaks instead of writing.
  bool _speaks = false;

  /// The user starts to record a voice message.
  final _recording = UserAction();

  /// The user sends something besides text, and what that is.
  final _attaching = UserAction();
  AttachSource? _source;

  /// The file that the user sends is being taken in. A large one takes a
  /// moment until it is among the messages.
  bool _takesIn = false;

  /// Which way a file would go, as of when the user last wanted to send one.
  Future<FileRoute?>? _route;

  /// How many characters of the name of a file show in a question.
  static const _nameLength = 40;

  Composer get _composer => widget.composer;

  /// Opens the keyboard.
  void focus() {
    setState(() {
      _panel = null;
      _speaks = false;
    });
    _recording.clear();
    _focus.requestFocus();
  }

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _focus.addListener(() {
      // Scrolling takes the focus and closes the keyboard; a panel too.
      if (_panel != null && !_focus.hasFocus) setState(() => _panel = null);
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
    _recording.dispose();
    _attaching.dispose();
    super.dispose();
  }

  void _measure() {
    final view = View.of(context);
    final keyboard = view.viewInsets.bottom / view.devicePixelRatio;
    if (keyboard == _keyboard) return;
    // A panel takes the room that the keyboard leaves.
    setState(() {
      _keyboard = keyboard;
      _highest = math.max(_highest, keyboard);
    });
  }

  void _show(_Panel panel) {
    // With the focus, so that the cursor shows where the emoji go.
    _focus.requestFocus();
    setState(() {
      _panel = panel;
      _speaks = false;
    });
    _recording.clear();
  }

  /// Without opening the keyboard.
  void _closePanel() {
    _focus.unfocus();
    setState(() => _panel = null);
  }

  Future<void> _send() async {
    if (await _composer.send()) widget.onSent();
  }

  // Whom the text mentions.

  Future<void> _onTyped() async {
    final whom = widget.whom;
    if (whom == null || !_composer.text.asks) return;
    final chosen = await whom();
    if (!mounted) return;
    if (chosen != null) _composer.text.mention(chosen);
    focus();
  }

  void _mentionEveryone(bool on) {
    const everyone = MentionTarget.everyone();
    if (on) {
      _composer.text.mentionFirst((
        target: everyone,
        name: ConversationLocalizations.of(context).conversationEveryone,
      ));
    } else {
      _composer.text.forget(everyone);
    }
  }

  // What the user says.

  Future<void> _speak() async {
    final access = await SystemScope.of(context).askForMicrophone();
    if (!mounted) return;
    _closePanel();
    if (access == MicrophoneAccess.allowed) {
      setState(() => _speaks = true);
    } else {
      await _tellNoMicrophone(access);
    }
  }

  /// The user may have taken the permission away since.
  Future<void> _onNotRecording() async {
    final access = await SystemScope.of(context).askForMicrophone();
    if (!mounted || access == MicrophoneAccess.allowed) return;
    _recording.clear();
    setState(() => _speaks = false);
    await _tellNoMicrophone(access);
  }

  Future<void> _tellNoMicrophone(MicrophoneAccess access) async {
    final texts = ConversationLocalizations.of(context);
    if (access == MicrophoneAccess.missing) {
      return tell(context, title: texts.conversationMicrophoneMissing);
    }
    final goes = await confirm(
      context,
      title: texts.conversationMicrophoneNotAllowed,
      text: texts.conversationMicrophoneNotAllowedText,
      confirmLabel: CommonLocalizations.of(context).commonOpenSettings,
    );
    if (!goes || !mounted) return;
    final opened = await SystemScope.of(context).openAppSettings();
    if (opened || !mounted) return;
    toast(context, CommonLocalizations.of(context).commonNoSettings);
  }

  String _describeRecording(BuildContext context, UsirError error) =>
      error.code == SystemErrorCodes.microphoneBusy
      ? ConversationLocalizations.of(context).conversationMicrophoneBusy
      : widget.host.describe(context, error);

  // What goes besides text.

  void _showSources() {
    _route = _askRoute();
    _show(_Panel.sources);
  }

  Future<FileRoute?> _askRoute() async {
    try {
      return await widget.host.conversation.fileRoute();
    } on UsirError {
      // Then the message says so when it does not go.
      return null;
    }
  }

  /// Hands something to the core library. This works even when the bar is
  /// gone by then: the user may be muted while they look at the pictures.
  Future<void> Function(NewContent content) _sender() {
    final composer = _composer;
    return (content) async {
      await composer.attach(content);
      if (mounted) widget.onSent();
    };
  }

  Future<void> _attach(AttachSource source) async {
    if (_attaching.running) return;
    _source = source;
    switch (source) {
      case AttachSource.pictures:
        await _attachPictures();
      case AttachSource.file:
        await _attachFile();
    }
  }

  Future<void> _attachPictures() async {
    final system = SystemScope.of(context);
    var chosen = const ChosenPictures();
    await _attaching.run(() async {
      chosen = await system.pickPictures(most: maxPictures);
      if (chosen.pictures.isEmpty && chosen.unreadable > 0) {
        throw const UsirError(
          kind: ErrorKind.invalidInput,
          code: SystemErrorCodes.fileUnreadable,
          message: 'the phone can read none of the pictures',
        );
      }
    });
    if (chosen.pictures.isEmpty) return;
    if (!mounted) {
      for (final picture in chosen.pictures) {
        unawaited(system.deleteFile(picture.path));
      }
      return;
    }
    _closePanel();
    await openPage<void>(
      context,
      SendPicturesPage(
        chosen: chosen,
        route: _route ?? Future.value(),
        inChannel: widget.host.showsSenders,
        describe: widget.host.describe,
        send: _sender(),
      ),
    );
  }

  Future<void> _attachFile() async {
    final system = SystemScope.of(context);
    final send = _sender();
    void takesIn(bool now) {
      if (mounted) setState(() => _takesIn = now);
    }

    await _attaching.run(() async {
      final route = await _route;
      await sendChosenFile(
        system: system,
        limit: route?.maxBytes?.toInt(),
        agrees: (name, {required asItIs}) async =>
            mounted && await _agreesToSend(name, route, asItIs: asItIs),
        send: (content) async {
          takesIn(true);
          try {
            await send(content);
          } finally {
            takesIn(false);
          }
        },
      );
    });
  }

  Future<bool> _agreesToSend(
    String name,
    FileRoute? route, {
    required bool asItIs,
  }) {
    // The dialog takes the focus, and would give it back to the field with
    // the keyboard.
    _closePanel();
    final texts = ConversationLocalizations.of(context);
    final lines = [
      if (asItIs) texts.conversationFileAsItIs,
      if (route != null)
        routeText(context, route, inChannel: widget.host.showsSenders),
    ];
    return confirm(
      context,
      title: texts.conversationFileSend(
        cutFileName(fileName(context, name), _nameLength),
      ),
      text: lines.isEmpty ? null : lines.join('\n\n'),
      confirmLabel: asItIs
          ? texts.conversationFileSendAsItIs
          : texts.conversationSend,
    );
  }

  @override
  Widget build(BuildContext context) => PopScope(
    canPop: _panel == null,
    onPopInvokedWithResult: (popped, _) {
      if (!popped) setState(() => _panel = null);
    },
    child: Material(
      color: UsirColors.of(context).surface,
      child: SafeArea(
        top: false,
        child: ListenableBuilder(
          listenable: Listenable.merge([_composer, _recording, _attaching]),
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
              if (_panel case final panel?)
                Flexible(
                  child: SizedBox(
                    height: math.max(
                      0,
                      (_highest > 0 ? _highest : _panelHeight) - _keyboard,
                    ),
                    child: ContentWidth(
                      child: switch (panel) {
                        _Panel.emoji => EmojiPanel(
                          onChosen: _composer.insert,
                          onDelete: _composer.deleteBefore,
                        ),
                        _Panel.sources => AttachPanel(
                          route: _route,
                          inChannel: widget.host.showsSenders,
                          busy: _attaching.running ? _source : null,
                          onChosen: _attach,
                        ),
                      },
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
    final emoji = _panel == _Panel.emoji;
    final sources = _panel == _Panel.sources;
    final above = [
      if (_recording.error != null)
        Padding(
          padding: const EdgeInsets.only(top: Gaps.s),
          child: ActionProblem(
            action: _recording,
            describe: _describeRecording,
          ),
        ),
      if (_attaching.error != null)
        Padding(
          padding: const EdgeInsets.only(top: Gaps.s),
          child: ActionProblem(
            action: _attaching,
            describe: (context, error) =>
                fileErrorText(context, error, otherwise: widget.host.describe),
          ),
        ),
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
      if (widget.offersEveryone && !_speaks)
        CheckRow(
          key: const Key('input.everyone'),
          title: texts.conversationMentionEveryone,
          subtitle: _composer.mentionsEveryone && !widget.tellsMuted
              ? texts.conversationMentionMuted
              : null,
          value: _composer.mentionsEveryone,
          onChanged: _mentionEveryone,
        ),
      if (_composer.over case final over when over > 0)
        _tooMuch(
          'input.tooLong',
          texts.conversationTooLong(Composer.maxLength, over),
        ),
      if (_composer.tooMany case final over when over > 0)
        _tooMuch(
          'input.tooMany',
          texts.conversationTooMany(Composer.maxMentions, over),
        ),
    ];
    return LayoutBuilder(
      builder: (context, constraints) => Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (above.isNotEmpty)
            Flexible(
              child: SingleChildScrollView(
                primary: false,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: above,
                ),
              ),
            ),
          ConstrainedBox(
            // On a small screen with large text the field leaves some room
            // to what is above it.
            constraints: BoxConstraints(
              maxHeight: constraints.maxHeight * (above.isEmpty ? 1 : 0.6),
            ),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.end,
              children: [
                _button(
                  key: 'input.voice',
                  label: _speaks
                      ? texts.conversationKeyboard
                      : texts.conversationSpeak,
                  icon: _speaks ? Icons.keyboard_outlined : Icons.mic_none,
                  onPressed: _speaks ? focus : _speak,
                ),
                Expanded(
                  child: Padding(
                    padding: const EdgeInsets.symmetric(vertical: Gaps.xs),
                    child: _speaks
                        ? VoiceBar(
                            starting: _recording,
                            onFailed: _onNotRecording,
                            describe: widget.host.describe,
                            send: _sender(),
                          )
                        : HintedField(
                            hint: widget.hint ?? texts.conversationField,
                            controller: _composer.text,
                            multiline: true,
                            field: (hint) => TextField(
                              key: _field,
                              controller: _composer.text,
                              focusNode: _focus,
                              // The emoji go where the cursor is, without a
                              // keyboard.
                              readOnly: _panel != null,
                              showCursor: true,
                              onTap: _panel != null ? focus : null,
                              onChanged: (_) => _onTyped(),
                              minLines: 1,
                              maxLines: 5,
                              keyboardType: TextInputType.multiline,
                              textCapitalization: TextCapitalization.sentences,
                              decoration: InputDecoration(
                                hintText: hint,
                                isDense: true,
                                // As high as the buttons beside it.
                                contentPadding: const EdgeInsets.all(Gaps.m),
                              ),
                            ),
                          ),
                  ),
                ),
                _button(
                  key: 'input.emoji',
                  label: emoji
                      ? texts.conversationKeyboard
                      : texts.conversationEmoji,
                  icon: emoji
                      ? Icons.keyboard_outlined
                      : Icons.emoji_emotions_outlined,
                  onPressed: emoji ? focus : () => _show(_Panel.emoji),
                ),
                if (_speaks || _composer.isEmpty)
                  _button(
                    key: 'input.attach',
                    label: sources
                        ? texts.conversationKeyboard
                        : texts.conversationAttach,
                    icon: sources
                        ? Icons.keyboard_outlined
                        : Icons.add_circle_outline,
                    busy: _takesIn,
                    onPressed: sources ? focus : _showSources,
                  )
                else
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
      ),
    );
  }

  /// Why the text cannot go as it is.
  Widget _tooMuch(String key, String text) => Padding(
    padding: const EdgeInsets.fromLTRB(Gaps.l, Gaps.s, Gaps.l, 0),
    child: Semantics(
      liveRegion: true,
      child: Text(
        text,
        key: Key(key),
        style: Theme.of(context).textTheme.bodySmall!
            .copyWith(color: UsirColors.of(context).danger),
      ),
    ),
  );

  Widget _button({
    required String key,
    required String label,
    required IconData icon,
    Color? ink,
    bool busy = false,
    required VoidCallback? onPressed,
  }) => Padding(
    padding: const EdgeInsets.only(bottom: Gaps.xs),
    child: IconButton(
      key: Key(key),
      tooltip: label,
      color: ink,
      icon: busy
          ? SizedBox.square(
              dimension: 24,
              child: CircularProgressIndicator(
                strokeWidth: 2,
                semanticsLabel: ConversationLocalizations.of(context)
                    .conversationReading,
              ),
            )
          : Icon(icon),
      onPressed: busy ? null : onPressed,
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
              nameOfSender(
                context,
                message.sender?.name,
                inChannel: widget.host.showsSenders,
              ),
            ),
      text: contentOnOneLine(context, message.content),
    );
  }
}

/// What shows in place of the keyboard.
enum _Panel { emoji, sources }
