// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:clock/clock.dart';
import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/conversation.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/core_values.dart';
import '../../shell/navigation.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../../shell/voice.dart';
import '../common/common.dart';
import 'action_problem.dart';
import 'anchored_list.dart';
import 'attachments.dart';
import 'composer.dart';
import 'conversation_host.dart';
import 'image_page.dart';
import 'input_bar.dart';
import 'l10n/conversation_localizations.dart';
import 'loaded_window.dart';
import 'mentioning.dart';
import 'message_menu.dart';
import 'message_row.dart';
import 'message_texts.dart';
import 'opened_conversation.dart';
import 'outside.dart';
import 'text_page.dart';
import 'timeline.dart';
import 'timeline_lines.dart';
import 'voice_playback.dart';

/// The messages of a private chat or a channel, with the field for writing
/// below them: the body of a page.
///
/// It opens the conversation when it appears and disposes of it when it goes,
/// so a page that shows another one gives the view another key.
class ConversationView extends StatelessWidget {
  const ConversationView({
    super.key,
    required this.id,
    required this.open,
    this.start = const WindowStart.firstUnread(),
    this.showsSenders = false,
    this.onSender,
    this.whom,
    this.offersEveryone = false,
    this.onForward,
    this.onReport,
    this.onWhyDeleted,
    this.nudge,
    this.describe = fileErrorText,
    this.notices,
    this.above,
    this.commands,
    this.empty,
    this.panel,
    this.writes = true,
    this.hint,
    this.choosing,
  });

  /// Names the conversation among all of them.
  final String id;

  /// Opens it.
  final Future<Conversation> Function(UsirApp core) open;

  /// Where the user starts to read.
  final WindowStart start;

  /// Whether each message says who sent it, as in a channel.
  final bool showsSenders;

  /// Opens the page about who sent a message, for a tap on their picture.
  final void Function(BuildContext context, MessageSender sender)? onSender;

  /// Asks the user whom to mention, `null` where there is nobody to choose
  /// from. With `everyone` they may choose everyone, too.
  final Future<Mentioned?> Function(
    BuildContext context, {
    required bool everyone,
  })?
  whom;

  /// Whether those who may mention everyone have a tick for it, as where all
  /// messages are announcements.
  final bool offersEveryone;

  /// Lets the user send a message on to somewhere else; `null` where there is
  /// no way to do that.
  final Forward? onForward;

  /// Lets the user report a message; `null` where there is no way to do that.
  final void Function(BuildContext context, MessageView message)? onReport;

  /// Says why the operator of a server deleted a message of the user in the
  /// conversation, which stays open meanwhile; `null` where that does not
  /// happen.
  final void Function(
    BuildContext context, {
    required Conversation conversation,
    required MessageView message,
  })?
  onWhyDeleted;

  /// Has the phone of the peer of a private chat ask them to open the app;
  /// `null` where there is no way to do that.
  final Future<void> Function(UsirApp core)? nudge;

  /// What to tell the user about an error.
  final DescribeError describe;

  /// What goes above the messages, such as a warning; `null` for nothing.
  final Widget? Function(BuildContext context, ConversationState state)?
  notices;

  /// What stays above the messages and leads to some of them
  /// ([ConversationHost.goTo]).
  final Widget Function(BuildContext context, ConversationHost host)? above;

  /// What the user can do with a message here besides what every conversation
  /// offers.
  final List<MessageCommand> Function(
    BuildContext context,
    MessageView message,
  )?
  commands;

  /// What goes in place of the messages while there are none; `null` for a
  /// line that says so.
  final WidgetBuilder? empty;

  /// What goes in place of the field for writing while the user cannot
  /// write; `null` for a line that says why.
  final Widget? Function(BuildContext context, NoSendReason reason)? panel;

  /// Whether this is a place to write in. Where it is not, nothing takes the
  /// place of the field.
  final bool writes;

  /// What the field for writing says while it is empty, where what the user
  /// writes is more than a message.
  final String? hint;

  /// How the user picks messages here, which is then all that they can do
  /// with them; `null` where they do everything else.
  final MessageChoosing? choosing;

  @override
  Widget build(BuildContext context) => LoggedInValue(
    builder: (context, loggedIn) => OpenedConversation(
      open: open,
      describe: describe,
      builder: (context, conversation) =>
          _Opened(conversation: conversation, loggedIn: loggedIn, view: this),
    ),
  );
}

/// The view of a conversation that is open.
class _Opened extends StatefulWidget {
  const _Opened({
    required this.conversation,
    required this.loggedIn,
    required this.view,
  });

  final Conversation conversation;

  /// Whether this phone is logged in to the account.
  final bool loggedIn;
  final ConversationView view;

  @override
  State<_Opened> createState() => _OpenedState();
}

class _OpenedState extends State<_Opened>
    with WidgetsBindingObserver
    implements ConversationHost {
  late final StreamSubscription<ConversationState> _states;
  ConversationState? _state;

  /// The messages, and the list that shows them. Going far away opens a new
  /// window with a new list.
  LoadedWindow? _window;
  GlobalKey<AnchoredListState> _list = GlobalKey();
  UsirError? _windowError;

  /// Counts the windows that were asked for: only the last one counts.
  int _turn = 0;
  bool _opening = false;

  late final _composer = Composer(
    conversation,
    find: (messageId) => _window?.message(messageId),
  );
  final _input = GlobalKey<InputBarState>();

  @override
  late final voices = VoicePlayback(
    conversation,
    source: () => source,
    find: (messageId) => _window?.message(messageId),
    after: (messageId) => _window?.after(messageId),
    onError: (error) => _do(() => throw error),
  );

  /// What the user does with a message.
  final _action = UserAction();

  /// The same for what leaves the app, which can take longer.
  final _takingOut = UserAction();

  @override
  final ValueNotifier<String?> goesOut = ValueNotifier(null);

  /// The same for the reminder to the peer, which goes to the server.
  final _nudging = UserAction();

  @override
  final ValueNotifier<Nudged> nudged = ValueNotifier((
    running: false,
    at: null,
  ));

  final _atEnd = ValueNotifier(true);

  /// The message that the user just went to, for a moment.
  String? _highlighted;
  Timer? _highlight;

  /// The message up to which the user has read, as far as the core library
  /// knows.
  String? _read;
  Timer? _reading;
  bool _resumed = true;
  bool _onTop = true;

  static const _highlightTime = Duration(milliseconds: 1500);

  /// How long a message is on the screen before it counts as read. Scrolling
  /// past many tells the core library once.
  static const _readingTime = Duration(milliseconds: 300);

  @override
  Conversation get conversation => widget.conversation;

  @override
  String get conversationId => widget.view.id;

  @override
  ContentSource get source => switch (_state?.noSend) {
    NoSendReason_Archive() => ContentSource.archive,
    _ when widget.loggedIn => ContentSource.outside,
    _ => ContentSource.thisPhone,
  };

  @override
  bool get showsSenders => widget.view.showsSenders;

  @override
  MessageChoosing? get choosing => widget.view.choosing;

  @override
  ValueChanged<MessageSender>? get onSender => switch (widget.view.onSender) {
    null => null,
    final open => (sender) => open(context, sender),
  };

  @override
  ValueChanged<MessageSender>? get onMention {
    final state = _state;
    final writes = widget.view.writes && state != null && state.noSend == null;
    if (!writes || widget.view.whom == null) return null;
    return (sender) {
      _composer.text.mention((
        target: MentionTarget.member(memberId: sender.memberId),
        name: oneLine(nameOfSender(context, sender.name, inChannel: true)),
      ));
      _input.currentState?.focus();
    };
  }

  @override
  void Function(BuildContext context, MessageView message)? get onForward =>
      switch ((widget.view.onForward, _window)) {
        (final forward?, final window?) => (context, message) => forward(
          context,
          message: message,
          messages: window,
          host: this,
        ),
        _ => null,
      };

  @override
  ValueChanged<MessageView>? get onWhyDeleted =>
      switch (widget.view.onWhyDeleted) {
        null => null,
        final open => (message) => open(
          context,
          conversation: conversation,
          message: message,
        ),
      };

  @override
  void initState() {
    super.initState();
    _states = conversation.state().listen((state) {
      setState(() => _state = state);
      _noteRead();
    });
    final state = WidgetsBinding.instance.lifecycleState;
    _resumed = state == null || state == AppLifecycleState.resumed;
    WidgetsBinding.instance.addObserver(this);
    _composer;
    _open();
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _onTop = ModalRoute.isCurrentOf(context) ?? true;
    _noteRead();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    _resumed = state == AppLifecycleState.resumed;
    // The day may be another one since.
    if (_resumed) setState(() {});
    if (!_resumed) _composer.save();
    _noteRead();
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _turn++;
    _highlight?.cancel();
    if (_reading?.isActive ?? false) _markRead();
    _composer
      ..save()
      ..dispose();
    _states.cancel();
    voices.dispose();
    _window?.dispose();
    _action.dispose();
    _takingOut.dispose();
    goesOut.dispose();
    _nudging.dispose();
    nudged.dispose();
    _atEnd.dispose();
    super.dispose();
  }

  // Where the user is.

  /// Opens where the page is to begin. If that is a certain message, it stands
  /// out.
  void _open() {
    final start = widget.view.start;
    _go(start, mark: start is WindowStart_Message);
  }

  /// Opens a window at [start] in place of the one that is there. With
  /// [mark] the message it opens at stands out for a moment.
  Future<void> _go(WindowStart start, {bool mark = false}) async {
    final turn = ++_turn;
    setState(() {
      _opening = true;
      _windowError = null;
    });
    LoadedWindow? window;
    UsirError? failure;
    try {
      window = LoadedWindow(await conversation.openWindow(start: start));
      if (turn == _turn) await window.ready;
    } on UsirError catch (error) {
      failure = error;
    }
    if (turn != _turn) return window?.dispose();
    setState(() {
      _opening = false;
      if (failure != null) {
        _windowError = failure;
        return;
      }
      _window?.dispose();
      _window = window
        ?..addListener(voices.look)
        ..addListener(_composer.look);
      _list = GlobalKey();
    });
    voices.look();
    _composer.look();
    if (failure != null) {
      final gone =
          start is WindowStart_Message && failure.kind == ErrorKind.notFound;
      // While there are messages, an error does not take their place.
      if (_window != null || gone) _tellNotThere(failure);
      // The page was to open at that one: it shows the others.
      if (_window == null && gone) await _go(const WindowStart.firstUnread());
      return;
    }
    if (mark) _mark(window?.place.messageId);
  }

  void _tellNotThere(UsirError error) {
    final texts = ConversationLocalizations.of(context);
    toast(
      context,
      error.kind != ErrorKind.notFound
          ? describe(context, error)
          : switch (source) {
              ContentSource.outside => texts.conversationMessageGone,
              ContentSource.thisPhone => texts.conversationPhoneNoMessage,
              ContentSource.archive => texts.conversationArchiveNoMessage,
            },
    );
  }

  void _mark(String? messageId) {
    _highlight?.cancel();
    setState(() => _highlighted = messageId);
    _highlight = Timer(
      _highlightTime,
      () => setState(() => _highlighted = null),
    );
  }

  void _toEnd() {
    if (_window?.complete ?? false) {
      _list.currentState?.toEnd();
    } else {
      _go(const WindowStart.latest());
    }
  }

  @override
  void goTo(String messageId) {
    if (_window?.message(messageId) == null) {
      _go(WindowStart.message(messageId: messageId), mark: true);
      return;
    }
    _list.currentState?.show(
      ListPlace.item(messageRowId(messageId), fromTop: 0.3),
    );
    _mark(messageId);
  }

  // What the user has read.

  void _look(LoadedWindow window, SeenItems seen) {
    if (window != _window) return;
    window.look(seen);
    _atEnd.value = seen.atEnd && window.complete;
    _noteRead();
  }

  void _noteRead() {
    if (_reading?.isActive ?? false) return;
    // Behind another page or another app the user reads nothing.
    if (!_resumed || !_onTop) return;
    if ((_state?.unread ?? 0) == 0) return;
    final seen = _window?.lastSeen?.messageId;
    if (seen == null || seen == _read) return;
    _reading = Timer(_readingTime, _markRead);
  }

  void _markRead() {
    _reading?.cancel();
    final seen = _window?.lastSeen?.messageId;
    if (seen == null || seen == _read) return;
    _read = seen;
    unawaited(
      conversation
          .markRead(messageId: seen)
          // It went meanwhile; the next one counts.
          .onError<UsirError>((error, stack) {}),
    );
  }

  // What the user does with a message.

  @override
  String describe(BuildContext context, UsirError error) =>
      widget.view.describe(context, error);

  @override
  String whyPaused(BuildContext context) => pausedText(context, _state?.noSend);

  @override
  Future<void> openMenu(MessageView asked) async {
    final choice = await chooseForMessage(
      context,
      asked,
      forwards: onForward != null,
      reports: widget.view.onReport != null,
      more: widget.view.commands?.call(context, asked) ?? const [],
    );
    if (!mounted || choice == null) return;
    // As it is now: it may have gone while the menu was open.
    final message = _window?.message(asked.messageId) ?? asked;
    if (message.content is MessageContent_Recalled) {
      final texts = ConversationLocalizations.of(context);
      return toast(context, texts.conversationGoneMeanwhile);
    }
    if (choice is MessageCommand) return _do(choice.run);
    switch (choice as MessageChoice) {
      case MessageChoice.copy:
        if (message.content case MessageContent_Text(:final text)) {
          await copyText(context, text);
        }
      case MessageChoice.open:
        await _takeOut(message, openOutside);
      case MessageChoice.keep:
        await _takeOut(message, keepOutside);
      case MessageChoice.toPhotos:
        await _takeOut(message, addToPhotos);
      case MessageChoice.quote:
        _composer.answer(message);
        _input.currentState?.focus();
      case MessageChoice.forward:
        onForward?.call(context, message);
      case MessageChoice.report:
        widget.view.onReport?.call(context, message);
      case MessageChoice.sendNow:
        sendNow(message);
      case MessageChoice.allowServer:
        answer(message, allow: true);
      case MessageChoice.recall:
        if (await confirmRecall(context, message)) _recall(message);
      case MessageChoice.delete:
        if (!await confirmDelete(context)) return;
        _do(() => conversation.delete(messageId: message.messageId));
    }
  }

  void _do(Future<void> Function() action) => unawaited(_action.run(action));

  /// One at a time, and the page says which one.
  Future<void> _takeOut(
    MessageView message,
    Future<void> Function(BuildContext, Conversation, MessageView) how,
  ) async {
    if (_takingOut.running) return;
    goesOut.value = message.messageId;
    await _takingOut.run(() => how(context, conversation, message));
    if (mounted) goesOut.value = null;
  }

  @override
  void answer(MessageView message, {required bool allow}) => _do(
    () => conversation.answerServerQuestion(
      messageId: message.messageId,
      allow: allow,
    ),
  );

  @override
  void sendNow(MessageView message) =>
      _do(() => conversation.sendNow(messageId: message.messageId));

  @override
  void recallAgain(MessageView message) => _recall(message);

  void _recall(MessageView message) =>
      _do(() => conversation.recall(messageId: message.messageId));

  @override
  VoidCallback? get onNudge {
    final state = _state;
    final nudge = widget.view.nudge;
    // What keeps the user from writing, such as a warning about who the peer
    // is, keeps them from this, too.
    final may = nudge != null && state != null && state.noSend == null;
    return may ? () => _nudge(nudge) : null;
  }

  Future<void> _nudge(Future<void> Function(UsirApp core) nudge) async {
    final core = CoreScope.of(context);
    final texts = ConversationLocalizations.of(context);
    final agreed = await confirm(
      context,
      title: texts.conversationNudgeAsk,
      text: texts.conversationNudgeText,
      confirmLabel: texts.conversationNudgeSend,
    );
    if (!agreed || !mounted) return;
    nudged.value = (running: true, at: nudged.value.at);
    final went = await _nudging.run(() => nudge(core));
    if (!mounted) return;
    nudged.value = (running: false, at: went ? clock.now() : nudged.value.at);
    if (went) toast(context, texts.conversationNudgeSent);
  }

  @override
  void download(MessageView message) =>
      _do(() => conversation.download(messageId: message.messageId));

  @override
  void cancelDownload(MessageView message) =>
      _do(() => conversation.cancelDownload(messageId: message.messageId));

  @override
  void openFile(MessageView message) => unawaited(
    _takeOut(message, mayOpen(message) ? openOutside : keepOutside),
  );

  @override
  void playVoice(MessageView message) =>
      voices.play(SystemScope.of(context), message);

  @override
  void fillGap(String gapId) => _window?.fillGap(gapId);

  @override
  void openText(MessageView message) => openPage<void>(
    context,
    MessageTextPage(message: message, messages: _window),
  );

  @override
  void openImage(MessageView message) {
    final window = _window;
    if (window == null) return;
    openPage<void>(
      context,
      MessageImagePage(message: message, messages: window, host: this),
    );
  }

  // What it looks like.

  @override
  Widget build(BuildContext context) {
    final state = _state;
    return LayoutBuilder(
      builder: (context, constraints) {
        // What is around the messages scrolls on its own where there is
        // little room, such as with many long warnings and large text.
        Widget atMost(double part, Widget child) => ConstrainedBox(
          constraints: BoxConstraints(maxHeight: constraints.maxHeight * part),
          child: child,
        );
        final above = [
          if (state != null) ?widget.view.notices?.call(context, state),
          ?widget.view.above?.call(context, this),
        ];
        return Column(
          children: [
            if (above.isNotEmpty)
              atMost(
                0.4,
                SingleChildScrollView(
                  primary: false,
                  child: Column(children: above),
                ),
              ),
            Expanded(child: _messages(context)),
            // The phone would fall asleep in the middle of a long one.
            ListenableBuilder(
              listenable: voices,
              builder: (context, _) =>
                  voices.player?.state.value == VoicePlayerState.playing
                  ? const KeepScreenOn(child: SizedBox.shrink())
                  : const SizedBox.shrink(),
            ),
            atMost(
              0.6,
              Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  atMost(
                    0.3,
                    SingleChildScrollView(
                      primary: false,
                      child: Column(
                        children: [
                          for (final action in [_action, _takingOut, _nudging])
                            ActionProblem(action: action, describe: describe),
                        ],
                      ),
                    ),
                  ),
                  if (!widget.view.writes)
                    SizedBox(height: MediaQuery.paddingOf(context).bottom)
                  else if (state != null)
                    Flexible(child: _bottom(context, state)),
                ],
              ),
            ),
          ],
        );
      },
    );
  }

  Widget _bottom(BuildContext context, ConversationState state) {
    final reason = state.noSend;
    if (reason == null) {
      final everyone = state.mayMentionEveryone;
      return InputBar(
        key: _input,
        composer: _composer,
        host: this,
        hint: widget.view.hint,
        whom: switch (widget.view.whom) {
          null => null,
          final ask => () => ask(context, everyone: everyone),
        },
        offersEveryone: widget.view.offersEveryone && everyone,
        // A server that cannot see whom a message mentions cannot make an
        // exception for them.
        tellsMuted: state.mute.mentions != null,
        onSent: _toEnd,
      );
    }
    return SingleChildScrollView(
      child:
          widget.view.panel?.call(context, reason) ??
          WhyNoSending(
            reason: reason,
            builder: (context, text) => ClosedPanel(text: text),
          ),
    );
  }

  Widget _messages(BuildContext context) {
    final window = _window;
    if (window == null) {
      return switch (_windowError) {
        null => const PageLoading(),
        final error => PageError(
          error: error,
          text: describe(context, error),
          onRetry: _open,
        ),
      };
    }
    return Stack(
      children: [
        ListenableBuilder(
          listenable: window,
          builder: (context, _) => window.rows.isEmpty
              ? _nothing(context, window)
              : _timeline(context, window),
        ),
        if (_opening)
          const Positioned(
            top: 0,
            left: 0,
            right: 0,
            child: LinearProgressIndicator(minHeight: 2),
          ),
        PositionedDirectional(
          end: Gaps.m,
          bottom: Gaps.m,
          child: _Jumps(
            atEnd: _atEnd,
            unread: _state?.unread ?? 0,
            mentions: _state?.unreadMentions ?? 0,
            toEnd: _toEnd,
            toMention: () => _go(const WindowStart.firstMention(), mark: true),
          ),
        ),
      ],
    );
  }

  Widget _timeline(BuildContext context, LoadedWindow window) => AnchoredList(
    key: _list,
    ids: window.ids,
    start: switch (window.start) {
      null => const ListPlace.end(),
      final id => ListPlace.item(id),
    },
    startWaits: window.startWaits,
    follow: window.complete,
    above: _older(context, window),
    below: _newer(context, window),
    onSeen: (seen) => _look(window, seen),
    keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
    itemBuilder: (context, index) {
      final row = window.rows[index];
      return TimelineRowView(
        row: row,
        host: this,
        highlighted:
            _highlighted != null && row.id == messageRowId(_highlighted!),
      );
    },
  );

  /// In place of the messages when there are none.
  Widget _nothing(BuildContext context, LoadedWindow window) =>
      switch (window.older) {
        WindowEdge_More() || WindowEdge_Loading() => const PageLoading(),
        WindowEdge_Failed(:final error) when source.explains(error) =>
          PagePlaceholder(
            icon: Icons.chat_bubble_outline,
            title: ConversationLocalizations.of(context).conversationPhoneEmpty,
          ),
        WindowEdge_Failed(:final error) => PageError(
          error: error,
          text: describe(context, error),
          onRetry: window.loadOlder,
        ),
        WindowEdge_End(:final start) =>
          widget.view.empty?.call(context) ??
              PagePlaceholder(
                icon: Icons.chat_bubble_outline,
                title: ConversationLocalizations.of(context).conversationEmpty,
                text: switch (start) {
                  null || HistoryStart_Beginning() => null,
                  final start => historyStartText(context, start),
                },
              ),
      };

  Widget _older(BuildContext context, LoadedWindow window) {
    final texts = ConversationLocalizations.of(context);
    Widget first(String text) => Padding(
      padding: const EdgeInsets.only(top: Gaps.m),
      child: TimelineLine(text: text),
    );
    return switch (window.older) {
      WindowEdge_More() || WindowEdge_Loading() => const _MoreComes(),
      WindowEdge_Failed(:final error) when source.explains(error) => first(
        texts.conversationPhoneStart,
      ),
      WindowEdge_Failed() => TimelineLine(
        key: const Key('timeline.older'),
        text: texts.conversationOlderFailed,
        icon: Icons.refresh,
        onTap: window.loadOlder,
      ),
      WindowEdge_End(:final start) => first(
        historyStartText(context, start ?? const HistoryStart.beginning()),
      ),
    };
  }

  Widget _newer(BuildContext context, LoadedWindow window) =>
      switch (window.newer) {
        WindowEdge_More() || WindowEdge_Loading() => const _MoreComes(),
        WindowEdge_Failed() => TimelineLine(
          key: const Key('timeline.newer'),
          text: ConversationLocalizations.of(context).conversationNewerFailed,
          icon: Icons.refresh,
          onTap: window.loadNewer,
        ),
        WindowEdge_End() => const SizedBox(height: Gaps.s),
      };
}

/// More messages are on their way.
class _MoreComes extends StatelessWidget {
  const _MoreComes();

  @override
  Widget build(BuildContext context) => const Padding(
    padding: EdgeInsets.all(Gaps.m),
    child: Center(
      child: SizedBox.square(
        dimension: 20,
        child: CircularProgressIndicator(strokeWidth: 2),
      ),
    ),
  );
}

/// The ways to what the user has not seen: a message that mentions them, and
/// the end.
class _Jumps extends StatelessWidget {
  const _Jumps({
    required this.atEnd,
    required this.unread,
    required this.mentions,
    required this.toEnd,
    required this.toMention,
  });

  final ValueListenable<bool> atEnd;
  final int unread;
  final int mentions;
  final VoidCallback toEnd;
  final VoidCallback toMention;

  @override
  Widget build(BuildContext context) => ValueListenableBuilder(
    valueListenable: atEnd,
    builder: (context, atEnd, _) {
      if (atEnd) return const SizedBox.shrink();
      final texts = ConversationLocalizations.of(context);
      return Column(
        mainAxisSize: MainAxisSize.min,
        spacing: Gaps.s,
        children: [
          if (mentions > 0)
            _JumpButton(
              key: const Key('conversation.toMention'),
              icon: Icons.alternate_email,
              label: texts.conversationToMention,
              count: mentions,
              onPressed: toMention,
            ),
          _JumpButton(
            key: const Key('conversation.toEnd'),
            icon: Icons.keyboard_arrow_down,
            label: unread == 0
                ? texts.conversationToEnd
                : texts.conversationToEndUnread(unread),
            count: unread,
            onPressed: toEnd,
          ),
        ],
      );
    },
  );
}

class _JumpButton extends StatelessWidget {
  const _JumpButton({
    super.key,
    required this.icon,
    required this.label,
    required this.count,
    required this.onPressed,
  });

  final IconData icon;
  final String label;
  final int count;
  final VoidCallback onPressed;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    return Stack(
      clipBehavior: Clip.none,
      alignment: Alignment.topCenter,
      children: [
        Material(
          color: colors.surface,
          elevation: 2,
          shape: const CircleBorder(),
          child: IconButton(
            tooltip: label,
            icon: Icon(icon, color: colors.accent),
            onPressed: onPressed,
          ),
        ),
        Positioned(
          top: -8,
          child: IgnorePointer(
            child: ExcludeSemantics(child: CountBadge(count: count)),
          ),
        ),
      ],
    );
  }
}

/// What a page shows in place of the field for writing.
class ClosedPanel extends StatelessWidget {
  const ClosedPanel({super.key, required this.text, this.children = const []});

  /// Why the user cannot write.
  final String text;

  /// What they can do about it.
  final List<Widget> children;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    return Material(
      color: colors.surface,
      child: SafeArea(
        top: false,
        child: ContentWidth(
          child: Padding(
            padding: const EdgeInsets.all(Gaps.l),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              spacing: Gaps.m,
              children: [
                Text(
                  text,
                  key: const Key('conversation.closed'),
                  textAlign: TextAlign.center,
                  style: Theme.of(context).textTheme.bodyMedium!
                      .copyWith(color: colors.muted),
                ),
                ...children,
              ],
            ),
          ),
        ),
      ),
    );
  }
}
