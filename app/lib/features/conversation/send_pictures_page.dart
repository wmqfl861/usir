// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/conversation.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'l10n/conversation_localizations.dart';
import 'message_texts.dart';

/// How many pictures go at a time.
const maxPictures = 9;

/// The pictures that the user chose, before they go: each in a message of
/// its own, as a smaller version unless the user wants the original.
class SendPicturesPage extends StatefulWidget {
  const SendPicturesPage({
    super.key,
    required this.chosen,
    required this.route,
    required this.inChannel,
    required this.describe,
    required this.send,
  });

  /// What the user chose. The page deletes the copies of those that do not
  /// go.
  final ChosenPictures chosen;

  /// Which way they would go now, as far as anybody knows.
  final Future<FileRoute?> route;

  /// Whether they go to a channel.
  final bool inChannel;

  /// What to tell the user about an error.
  final DescribeError describe;

  /// Hands one to the core library, which owns its copy from then on.
  final Future<void> Function(NewContent content) send;

  @override
  State<SendPicturesPage> createState() => _SendPicturesPageState();
}

class _SendPicturesPageState extends State<SendPicturesPage> {
  /// Those that have not gone yet.
  late final _pictures = [...widget.chosen.pictures];

  /// The one that the core library is taking over now.
  ChosenPicture? _leaving;

  final _sending = UserAction();
  bool _original = false;
  FileRoute? _route;
  late SystemServices _system;

  @override
  void initState() {
    super.initState();
    widget.route.then((route) {
      if (mounted) setState(() => _route = route);
    });
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _system = SystemScope.of(context);
  }

  @override
  void dispose() {
    for (final picture in _pictures) {
      if (picture != _leaving) unawaited(_system.deleteFile(picture.path));
    }
    _sending.dispose();
    super.dispose();
  }

  /// Whether [picture] is larger than what goes the way it would go. Where no
  /// file goes at all, a smaller one would not help.
  bool _isTooLarge(ChosenPicture picture) {
    final largest = _route?.maxBytes?.toInt() ?? 0;
    return _original && largest > 0 && picture.bytes > largest;
  }

  void _leaveOut(ChosenPicture picture) {
    _sending.clear();
    setState(() => _pictures.remove(picture));
    unawaited(_system.deleteFile(picture.path));
  }

  Future<void> _onSend() async {
    await _sending.run(() async {
      if (_original) {
        // It can take a few seconds to look for the phone of the peer.
        await widget.route;
        if (_pictures.any(_isTooLarge)) return;
      }
      // When the user leaves the page, the rest stays here.
      while (mounted && _pictures.isNotEmpty) {
        final picture = _leaving = _pictures.first;
        try {
          await widget.send(
            NewContent.image(path: picture.path, original: _original),
          );
          _pictures.remove(picture);
        } finally {
          _leaving = null;
          if (!mounted && _pictures.contains(picture)) {
            unawaited(_system.deleteFile(picture.path));
          }
        }
        if (mounted) setState(() {});
      }
    });
    if (mounted && _pictures.isEmpty) closePageOf<void>(context);
  }

  String _describe(BuildContext context, UsirError error) =>
      error.kind == ErrorKind.invalidInput
      ? ConversationLocalizations.of(context)
            .conversationPicturesBroken(_pictures.length)
      : fileErrorText(context, error, otherwise: widget.describe);

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _sending,
    builder: (context, _) {
      final texts = ConversationLocalizations.of(context);
      final ChosenPictures(:unreadable, :tooMany) = widget.chosen;
      final count = _pictures.length;
      final busy = _sending.running;
      final bytes = _pictures.fold(0, (sum, picture) => sum + picture.bytes);
      final tooLarge = _pictures.where(_isTooLarge).length;
      return UsirPage(
        title: texts.conversationPicturesTitle,
        children: [
          if (unreadable > 0 || tooMany > 0)
            NoticeCard(
              tone: Tone.warning,
              text: [
                if (unreadable > 0)
                  texts.conversationPicturesUnreadable(unreadable),
                if (tooMany > 0)
                  texts.conversationPicturesTooMany(maxPictures, tooMany),
              ].join('\n\n'),
            ),
          _Pictures(
            pictures: _pictures,
            isTooLarge: _isTooLarge,
            onLeaveOut: busy ? null : _leaveOut,
          ),
          Section(
            footer: [
              texts.conversationOriginalEither,
              if (_route case final route? when _original)
                routeText(context, route, inChannel: widget.inChannel),
            ].join('\n'),
            children: [
              SwitchRow(
                key: const Key('pictures.original'),
                title: texts.conversationOriginal(count),
                subtitle: texts.conversationOriginalText(
                  count,
                  byteSize(context, bytes),
                ),
                value: _original,
                onChanged: busy
                    ? null
                    : (original) => setState(() => _original = original),
              ),
            ],
          ),
          Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            spacing: Gaps.m,
            children: [
              if (tooLarge > 0)
                NoticeCard(
                  key: const Key('pictures.tooLarge'),
                  tone: Tone.warning,
                  text: texts.conversationPicturesTooLarge(
                    tooLarge,
                    byteSize(context, _route!.maxBytes!.toInt()),
                  ),
                  announce: true,
                ),
              if (_sending.error case final error?)
                ErrorNotice(error: error, text: _describe(context, error)),
              UsirButton(
                key: const Key('pictures.send'),
                label: texts.conversationPicturesSend(count),
                busy: busy,
                onPressed: tooLarge > 0 || count == 0 ? null : _onSend,
              ),
            ],
          ),
        ],
      );
    },
  );
}

/// The pictures: one large, or several beside each other.
class _Pictures extends StatelessWidget {
  const _Pictures({
    required this.pictures,
    required this.isTooLarge,
    required this.onLeaveOut,
  });

  final List<ChosenPicture> pictures;
  final bool Function(ChosenPicture picture) isTooLarge;
  final ValueChanged<ChosenPicture>? onLeaveOut;

  static const _oneHeight = 320.0;
  static const _columns = 3;

  @override
  Widget build(BuildContext context) {
    if (pictures case [final picture]) {
      return SizedBox(
        height: _oneHeight,
        child: _tile(picture, 1, whole: true),
      );
    }
    return GridView.count(
      crossAxisCount: _columns,
      mainAxisSpacing: Gaps.s,
      crossAxisSpacing: Gaps.s,
      padding: EdgeInsets.zero,
      shrinkWrap: true,
      physics: const NeverScrollableScrollPhysics(),
      children: [
        for (final (index, picture) in pictures.indexed)
          _tile(picture, index + 1),
      ],
    );
  }

  Widget _tile(ChosenPicture picture, int number, {bool whole = false}) =>
      _Picture(
        key: ValueKey(picture),
        picture: picture,
        number: number,
        count: pictures.length,
        whole: whole,
        tooLarge: isTooLarge(picture),
        // Instead of leaving out the only one the user goes back.
        onLeaveOut: whole || onLeaveOut == null
            ? null
            : () => onLeaveOut!(picture),
      );
}

class _Picture extends StatelessWidget {
  const _Picture({
    super.key,
    required this.picture,
    required this.number,
    required this.count,
    required this.whole,
    required this.tooLarge,
    required this.onLeaveOut,
  });

  final ChosenPicture picture;
  final int number;
  final int count;

  /// Whether all of it shows, or only the middle.
  final bool whole;
  final bool tooLarge;
  final VoidCallback? onLeaveOut;

  @override
  Widget build(BuildContext context) {
    final texts = ConversationLocalizations.of(context);
    final colors = UsirColors.of(context);
    return ClipRRect(
      borderRadius: BorderRadius.circular(Corners.medium),
      child: ColoredBox(
        color: colors.line,
        child: Stack(
          fit: StackFit.expand,
          children: [
            Semantics(
              image: true,
              label: [
                texts.conversationPictureOf(
                  number,
                  count,
                  byteSize(context, picture.bytes),
                ),
                if (tooLarge) texts.conversationPictureTooLarge,
              ].join('\n'),
              child: LayoutBuilder(builder: _image),
            ),
            if (tooLarge)
              PositionedDirectional(
                start: Gaps.xs,
                end: Gaps.xs,
                bottom: Gaps.xs,
                child: ExcludeSemantics(
                  child: Align(
                    child: Tag(
                      label: texts.conversationPictureTooLarge,
                      tone: Tone.danger,
                    ),
                  ),
                ),
              ),
            if (onLeaveOut case final onLeaveOut?)
              PositionedDirectional(
                top: 0,
                end: 0,
                child: IconButton(
                  key: Key('pictures.leaveOut.$number'),
                  tooltip: texts.conversationPictureLeaveOut(number),
                  icon: const DecoratedBox(
                    decoration: BoxDecoration(
                      color: Colors.black54,
                      shape: BoxShape.circle,
                    ),
                    child: Padding(
                      padding: EdgeInsets.all(Gaps.xs),
                      child: Icon(Icons.close, size: 16, color: Colors.white),
                    ),
                  ),
                  onPressed: onLeaveOut,
                ),
              ),
          ],
        ),
      ),
    );
  }

  Widget _image(BuildContext context, BoxConstraints constraints) {
    // Where only the middle shows, the shorter side has to fill the place:
    // twice its size is enough for that, and still small.
    final size =
        constraints.biggest *
        MediaQuery.devicePixelRatioOf(context) *
        (whole ? 1 : 2);
    return Image(
      image: ResizeImage(
        picture.image,
        width: size.width.ceil(),
        height: size.height.ceil(),
        policy: ResizeImagePolicy.fit,
      ),
      fit: whole ? BoxFit.contain : BoxFit.cover,
      excludeFromSemantics: true,
      gaplessPlayback: true,
      errorBuilder: (context, error, stack) => Icon(
        Icons.broken_image_outlined,
        color: UsirColors.of(context).muted,
      ),
    );
  }
}
