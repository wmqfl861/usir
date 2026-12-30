// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/conversation.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'attachments.dart';
import 'conversation_host.dart';
import 'l10n/conversation_localizations.dart';
import 'message_files.dart';
import 'message_menu.dart';
import 'message_texts.dart';
import 'outside.dart';
import 'thumbnail.dart';
import 'whole_image.dart';

/// The image of a message on a page of its own, dark whatever the app is. It
/// comes to this phone if it is not here yet; until then the small version
/// is in its place.
class MessageImagePage extends StatefulWidget {
  const MessageImagePage({
    super.key,
    required this.message,
    required this.messages,
    required this.host,
  });

  /// The message, an image.
  final MessageView message;

  /// The messages around it, which know how the image gets on.
  final ShownMessages messages;

  /// The page that opened this one.
  final FileHost host;

  @override
  State<MessageImagePage> createState() => _MessageImagePageState();
}

class _MessageImagePageState extends State<MessageImagePage> {
  late MessageView _message = widget.message;
  final _fetching = UserAction();
  final _saving = UserAction();
  bool _asked = false;

  /// The image as it was sent, once it is here.
  ImageProvider? _image;
  bool _opening = false;
  UsirError? _error;

  /// Counts the messages that have had this place.
  int _turn = 0;

  /// Whether the file is no image that the app can show. The user can still
  /// save it.
  bool get _broken => _error?.kind == ErrorKind.invalidInput;

  Conversation get _conversation => widget.host.conversation;

  @override
  void initState() {
    super.initState();
    widget.messages.addListener(_onChange);
    _goOn();
  }

  @override
  void dispose() {
    widget.messages.removeListener(_onChange);
    _image?.evict();
    _fetching.dispose();
    _saving.dispose();
    super.dispose();
  }

  void _onChange() {
    final now = widget.messages.message(_message.messageId);
    if (now == null || now == _message) return;
    setState(() {
      if (isVouchedFor(now) != isVouchedFor(_message)) _forget();
      _message = now;
    });
    _goOn();
  }

  /// The next message has an image of its own.
  void _forget() {
    _turn++;
    _image?.evict();
    _image = null;
    _error = null;
    _asked = _opening = false;
  }

  void _goOn() {
    if (_message.content case MessageContent_Image(:final file)) {
      switch (stateHere(_message, file, widget.host.source)) {
        case AttachmentState_Remote() || AttachmentState_Failed():
          // Opening the page asks for it, once.
          if (!_asked) _fetch();
        case AttachmentState_Local():
          if (_image == null && !_opening) _open();
        case AttachmentState_Transferring() || AttachmentState_Paused():
          break;
        case AttachmentState_Gone():
          // The same message can come again, with an image that is there.
          _asked = false;
      }
    }
  }

  void _fetch() {
    _asked = true;
    unawaited(
      _fetching.run(
        () => _conversation.download(messageId: _message.messageId),
      ),
    );
  }

  Future<void> _open() async {
    final turn = _turn;
    _opening = true;
    _error = null;
    ImageProvider? image;
    UsirError? failure;
    try {
      final bytes = await _conversation.media(messageId: _message.messageId);
      image = WholeImage(bytes);
    } on UsirError catch (error) {
      failure = error;
    }
    if (!mounted || turn != _turn) return;
    setState(() {
      _opening = false;
      _image = image;
      _error = failure;
    });
  }

  void _onSave() => unawaited(
    _saving.run(() => addToPhotos(context, _conversation, _message)),
  );

  DateTime get _sentAt =>
      DateTime.fromMillisecondsSinceEpoch(_message.sentAtMs);

  @override
  Widget build(BuildContext context) => Theme(
    data: usirTheme(Brightness.dark),
    child: UsirPage.custom(
      title: fullDate(context, _sentAt),
      subtitle: Text(timeOfDay(context, _sentAt)),
      actions: [
        if (_message.content is MessageContent_Image && isKeptHere(_message))
          ListenableBuilder(
            listenable: _saving,
            builder: (context, _) => IconButton(
              key: const Key('image.save'),
              tooltip: ConversationLocalizations.of(context)
                  .conversationToPhotos,
              icon: const Icon(Icons.save_alt),
              onPressed: _saving.running ? null : _onSave,
            ),
          ),
        if (widget.host.onForward case final forward? when mayForward(_message))
          IconButton(
            key: const Key('image.forward'),
            tooltip: ConversationLocalizations.of(context).conversationForward,
            icon: const Icon(Icons.shortcut),
            onPressed: () => forward(context, _message),
          ),
      ],
      body: Builder(
        builder: (context) => switch (_message.content) {
          MessageContent_Image(:final file) => _shown(
            context,
            stateHere(_message, file, widget.host.source),
          ),
          _ => PagePlaceholder(
            icon: Icons.hide_image_outlined,
            title: ConversationLocalizations.of(context).conversationImageGone,
          ),
        },
      ),
    ),
  );

  Widget _shown(BuildContext context, AttachmentState state) => Stack(
    fit: StackFit.expand,
    children: [
      _Zoom(child: _picture(context)),
      if (state is AttachmentState_Transferring || _opening)
        IgnorePointer(
          child: Center(
            child: TransferValue(
              conversation: _conversation,
              messageId: _message.messageId,
              builder: (context, progress) => TransferWheel(progress: progress),
            ),
          ),
        ),
      Positioned(
        left: 0,
        right: 0,
        bottom: 0,
        child: SafeArea(
          child: Padding(
            padding: const EdgeInsets.all(Gaps.l),
            child: ListenableBuilder(
              listenable: Listenable.merge([_fetching, _saving]),
              builder: (context, _) => _notice(context, state),
            ),
          ),
        ),
      ),
    ],
  );

  Widget _picture(BuildContext context) {
    final small = Image(
      image: Thumbnail.of(
        _message,
        conversation: _conversation,
        conversationId: widget.host.conversationId,
      ),
      fit: BoxFit.contain,
      excludeFromSemantics: true,
      // What is wrong is said below.
      errorBuilder: (context, error, stack) => const SizedBox.shrink(),
    );
    return Semantics(
      image: true,
      label: ConversationLocalizations.of(context).conversationImageLabel,
      child: switch (_image) {
        null when _broken => const _Broken(),
        null => small,
        final image => Image(
          key: const Key('image.whole'),
          image: image,
          fit: BoxFit.contain,
          excludeFromSemantics: true,
          frameBuilder: (context, child, frame, atOnce) =>
              frame == null ? small : child,
          errorBuilder: (context, error, stack) => const _Broken(),
        ),
      },
    );
  }

  /// Why the image is not here, or could not be saved, and what the user can
  /// do about it.
  Widget _notice(BuildContext context, AttachmentState state) {
    Widget problem(UsirError error, VoidCallback again) => ErrorNotice(
      error: error,
      text: widget.host.describe(context, error),
      actions: [
        UsirButton(
          key: const Key('image.retry'),
          label: CommonLocalizations.of(context).commonRetry,
          rank: ButtonRank.plain,
          expand: false,
          onPressed: again,
        ),
      ],
    );
    if (_saving.error case final error?) return problem(error, _onSave);
    final error =
        _fetching.error ??
        (_broken ? null : _error) ??
        switch (state) {
          AttachmentState_Failed(:final error) when !_fetching.running => error,
          _ => null,
        };
    if (error != null) {
      return problem(error, state is AttachmentState_Local ? _open : _fetch);
    }
    return switch (state) {
      AttachmentState_Gone() => NoticeCard(
        text: onlySmallText(context, _message.content, widget.host.source),
      ),
      AttachmentState_Paused() => NoticeCard(
        text: widget.host.whyPaused(context),
      ),
      _ => const SizedBox.shrink(),
    };
  }
}

/// In place of an image that cannot be shown.
class _Broken extends StatelessWidget {
  const _Broken();

  @override
  Widget build(BuildContext context) => PagePlaceholder(
    icon: Icons.broken_image_outlined,
    title: ConversationLocalizations.of(context).conversationImageBroken,
  );
}

/// Lets the user spread [child] with two fingers, or with two taps where they
/// tap, and move it around.
class _Zoom extends StatefulWidget {
  const _Zoom({required this.child});

  final Widget child;

  @override
  State<_Zoom> createState() => _ZoomState();
}

class _ZoomState extends State<_Zoom> with SingleTickerProviderStateMixin {
  final _view = TransformationController();
  late final _moving = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 200),
  )..addListener(_move);
  Matrix4Tween? _way;
  Offset _tapped = Offset.zero;

  static const _most = 8.0;
  static const _twoTaps = 3.0;

  @override
  void dispose() {
    _moving.dispose();
    _view.dispose();
    super.dispose();
  }

  void _move() {
    if (_way case final way?) {
      _view.value = way.transform(Curves.easeOut.transform(_moving.value));
    }
  }

  void _onTwoTaps() {
    final large = _view.value.getMaxScaleOnAxis() > 1.01;
    final at = _view.toScene(_tapped);
    _way = Matrix4Tween(
      begin: _view.value,
      end: large
          ? Matrix4.identity()
          // What is under the finger stays there.
          : (Matrix4.translationValues(
              at.dx * (1 - _twoTaps),
              at.dy * (1 - _twoTaps),
              0,
            )..scaleByDouble(_twoTaps, _twoTaps, 1, 1)),
    );
    _moving.forward(from: 0);
  }

  @override
  Widget build(BuildContext context) => GestureDetector(
    onDoubleTapDown: (details) => _tapped = details.localPosition,
    onDoubleTap: _onTwoTaps,
    child: InteractiveViewer(
      transformationController: _view,
      maxScale: _most,
      minScale: 1,
      onInteractionStart: (_) => _moving.stop(),
      child: SizedBox.expand(child: widget.child),
    ),
  );
}
