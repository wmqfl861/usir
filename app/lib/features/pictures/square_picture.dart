// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/navigation.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import 'l10n/pictures_localizations.dart';

/// Has the user choose one of their pictures, and what of it shows, for the
/// picture of an account or a community, and has [onUse] do the rest, such
/// as sending it to the server. It gets a square PNG file, at most
/// [SquarePicturePage.maxSide] pixels wide, with nothing in it but the
/// picture: not where or when it was taken.
///
/// The page stays open while [onUse] works, and when it fails, so that the
/// user can try again; [describe] is as in [ActionError]. When the file is no
/// picture, the user is told here.
Future<void> chooseSquarePicture(
  BuildContext context, {
  required AvatarKind kind,
  required Future<void> Function(Uint8List file) onUse,
  String? Function(BuildContext context, UsirError error)? describe,
}) async {
  final Uint8List? file;
  try {
    file = await SystemScope.of(context).pickPicture(limit: _maxFileBytes);
  } on UsirError catch (error) {
    if (context.mounted) await _explain(context, error);
    return;
  }
  if (file == null) return;
  final picture = await _decode(file);
  if (!context.mounted) {
    picture?.dispose();
    return;
  }
  if (picture == null) return _explain(context, null);
  await openPage<void>(
    context,
    SquarePicturePage(
      picture: picture,
      kind: kind,
      onUse: onUse,
      describe: describe,
    ),
    modal: true,
  );
}

/// The largest file that the app takes: more than any phone makes of a photo.
const _maxFileBytes = 64 * 1024 * 1024;

/// Says what is wrong with the file; without an [error] it is no picture.
Future<void> _explain(BuildContext context, UsirError? error) {
  final texts = PicturesLocalizations.of(context);
  final (title, text) = switch (error) {
    null || UsirError(code: SystemErrorCodes.fileUnreadable) => (
      texts.picturesUnreadable,
      texts.picturesUnreadableText,
    ),
    UsirError(code: SystemErrorCodes.fileTooLarge) => (
      texts.picturesTooLarge,
      texts.picturesTooLargeText,
    ),
    final error => (errorText(context, error), null),
  };
  return tell(context, title: title, text: text);
}

/// The picture in [file], `null` when it is none.
Future<ui.Image?> _decode(Uint8List file) async {
  try {
    final codec = await ui.instantiateImageCodecWithSize(
      await ui.ImmutableBuffer.fromUint8List(file),
      getTargetSize: _targetSize,
    );
    try {
      return (await codec.getNextFrame()).image;
    } finally {
      codec.dispose();
    }
  } on Exception {
    return null;
  }
}

/// Large enough to look good when the user zooms in, but no larger than a
/// phone can draw, and never so large that it fills the memory.
ui.TargetImageSize _targetSize(int width, int height) {
  const maxShorter = 2048;
  const maxLonger = 4096;
  final scale = [
    1.0,
    maxShorter / math.min(width, height),
    maxLonger / math.max(width, height),
  ].reduce(math.min);
  return ui.TargetImageSize(
    width: math.max(1, (width * scale).floor()),
    height: math.max(1, (height * scale).floor()),
  );
}

/// Shows [picture] in the shape that it will have, and lets the user move it
/// about and zoom in. Closes once [onUse] went through; see
/// [chooseSquarePicture], which opens it.
class SquarePicturePage extends StatefulWidget {
  const SquarePicturePage({
    super.key,
    required this.picture,
    required this.kind,
    required this.onUse,
    this.describe,
  });

  /// What the user chose. The page disposes of it.
  final ui.Image picture;

  /// Whose picture it will be.
  final AvatarKind kind;

  /// Gets the file with what the user wants to show.
  final Future<void> Function(Uint8List file) onUse;

  /// What to tell the user when [onUse] fails, when the caller knows better
  /// than [errorText].
  final String? Function(BuildContext context, UsirError error)? describe;

  /// How many pixels of the result are next to each other, at most.
  static const maxSide = 512;

  /// How far the user can zoom in.
  static const maxZoom = 5.0;

  @override
  State<SquarePicturePage> createState() => _SquarePicturePageState();
}

class _SquarePicturePageState extends State<SquarePicturePage> {
  final _use = UserAction();

  @override
  void dispose() {
    _use.dispose();
    widget.picture.dispose();
    super.dispose();
  }

  Future<void> _onUse(Rect part) async {
    final used = await _use.run(
      () async => widget.onUse(await _cut(widget.picture, part)),
    );
    if (used && mounted) closePageOf(context);
  }

  @override
  Widget build(BuildContext context) => UsirPage.custom(
    title: PicturesLocalizations.of(context).picturesCut,
    body: LayoutBuilder(
      builder: (context, space) {
        // Large texts scroll in what is left below.
        final side = math.min(space.maxWidth, space.maxHeight * 0.6);
        return _Cutter(
          // It begins anew when the phone is turned.
          key: ValueKey(side),
          picture: widget.picture,
          kind: widget.kind,
          side: side,
          action: _use,
          onUse: _onUse,
          describe: widget.describe,
        );
      },
    ),
  );
}

/// The page once it is known how much room there is.
class _Cutter extends StatefulWidget {
  const _Cutter({
    super.key,
    required this.picture,
    required this.kind,
    required this.side,
    required this.action,
    required this.onUse,
    required this.describe,
  });

  final ui.Image picture;
  final AvatarKind kind;

  /// How wide and high the square is on the screen.
  final double side;

  /// What [onUse] runs in.
  final UserAction action;

  /// Gets what of the picture shows, in its pixels.
  final void Function(Rect part) onUse;
  final String? Function(BuildContext context, UsirError error)? describe;

  @override
  State<_Cutter> createState() => _CutterState();
}

class _CutterState extends State<_Cutter> {
  /// How the picture lies behind the square. At first its middle shows, and
  /// as much of it as fits.
  late final _view = TransformationController(
    _placed(1, _middle - _size.center(Offset.zero)),
  );

  double get _side => widget.side;

  Offset get _middle => Offset(_side / 2, _side / 2);

  /// The size of the picture on the screen without zoom: its shorter side is
  /// that of the square.
  Size get _size {
    final ui.Image(:width, :height) = widget.picture;
    return Size(width.toDouble(), height.toDouble()) *
        (_side / math.min(width, height));
  }

  double get _zoom => _view.value
      .getMaxScaleOnAxis()
      .clamp(1, SquarePicturePage.maxZoom)
      .toDouble();

  @override
  void dispose() {
    _view.dispose();
    super.dispose();
  }

  /// [zoom] with the corner of the picture [at] this place, or as near to it
  /// as the picture still covers all of the square.
  Matrix4 _placed(double zoom, Offset at) {
    final size = _size * zoom;
    double within(double place, double length) =>
        place.clamp(math.min(0, _side - length), 0).toDouble();
    return Matrix4.translationValues(
      within(at.dx, size.width),
      within(at.dy, size.height),
      0,
    )..scaleByDouble(zoom, zoom, 1, 1);
  }

  /// What is in the middle stays there.
  void _onZoom(double zoom) =>
      _view.value = _placed(zoom, _middle - _view.toScene(_middle) * zoom);

  Rect get _part {
    final scale = widget.picture.width / _size.width;
    return Rect.fromPoints(
      _view.toScene(Offset.zero) * scale,
      _view.toScene(Offset(_side, _side)) * scale,
    );
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: widget.action,
    builder: (context, _) => Column(
      children: [
        ColoredBox(
          color: Colors.black,
          child: Center(
            heightFactor: 1,
            child: SizedBox.square(dimension: _side, child: _square(context)),
          ),
        ),
        Expanded(
          child: ContentWidth(
            child: SingleChildScrollView(
              padding: EdgeInsets.fromLTRB(
                Gaps.l,
                Gaps.l,
                Gaps.l,
                Gaps.l + MediaQuery.paddingOf(context).bottom,
              ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: _below(context),
              ),
            ),
          ),
        ),
      ],
    ),
  );

  Widget _square(BuildContext context) => Stack(
    fit: StackFit.expand,
    children: [
      Semantics(
        image: true,
        label: PicturesLocalizations.of(context).picturesChosen,
        child: InteractiveViewer(
          key: const Key('picture.view'),
          transformationController: _view,
          constrained: false,
          minScale: 1,
          maxScale: SquarePicturePage.maxZoom,
          panEnabled: !widget.action.running,
          scaleEnabled: !widget.action.running,
          child: SizedBox.fromSize(
            size: _size,
            child: RawImage(
              image: widget.picture,
              fit: BoxFit.fill,
              filterQuality: FilterQuality.medium,
            ),
          ),
        ),
      ),
      IgnorePointer(child: CustomPaint(painter: _ShapePainter(widget.kind))),
    ],
  );

  List<Widget> _below(BuildContext context) {
    final texts = PicturesLocalizations.of(context);
    return [
      Text(
        texts.picturesCutText(widget.kind.name),
        textAlign: TextAlign.center,
        style: Theme.of(context).textTheme.bodyMedium!
            .copyWith(color: UsirColors.of(context).muted),
      ),
      Row(
        children: [
          const Icon(Icons.photo_size_select_small),
          Expanded(
            child: MergeSemantics(
              child: Semantics(
                label: texts.picturesZoom,
                child: ListenableBuilder(
                  listenable: _view,
                  builder: (context, _) => Slider(
                    key: const Key('picture.zoom'),
                    value: _zoom,
                    min: 1,
                    max: SquarePicturePage.maxZoom,
                    semanticFormatterCallback: (zoom) =>
                        '${(zoom * 100).round()}%',
                    onChanged: widget.action.running ? null : _onZoom,
                  ),
                ),
              ),
            ),
          ),
          const Icon(Icons.photo_size_select_large),
        ],
      ),
      const SizedBox(height: Gaps.s),
      if (widget.action.error case final error?) ...[
        ErrorNotice(error: error, text: widget.describe?.call(context, error)),
        const SizedBox(height: Gaps.l),
      ],
      UsirButton(
        key: const Key('picture.use'),
        label: texts.picturesUse,
        busy: widget.action.running,
        onPressed: () => widget.onUse(_part),
      ),
    ];
  }
}

/// The square [part] of [picture] as a PNG file.
Future<Uint8List> _cut(ui.Image picture, Rect part) async {
  // More pixels than the picture has make only the file larger.
  final side = part.width.round().clamp(1, SquarePicturePage.maxSide);
  final square = Offset.zero & Size.square(side.toDouble());
  final recorder = ui.PictureRecorder();
  Canvas(recorder, square)
    // What is see-through in the picture would come out black.
    ..drawColor(Colors.white, BlendMode.src)
    ..drawImageRect(
      picture,
      part,
      square,
      Paint()..filterQuality = FilterQuality.medium,
    );
  final drawing = recorder.endRecording();
  final cut = await drawing.toImage(side, side);
  drawing.dispose();
  final file = await cut.toByteData(format: ui.ImageByteFormat.png);
  cut.dispose();
  return Uint8List.sublistView(file!);
}

/// Darkens what the shape of the picture leaves out.
class _ShapePainter extends CustomPainter {
  const _ShapePainter(this.kind);

  final AvatarKind kind;

  @override
  void paint(Canvas canvas, Size size) {
    final square = Offset.zero & size;
    final shape = kind.corners(size.width).toRRect(square);
    canvas
      ..drawPath(
        Path()
          ..fillType = PathFillType.evenOdd
          ..addRect(square)
          ..addRRect(shape),
        Paint()..color = const Color(0x99000000),
      )
      ..drawRRect(
        shape.deflate(0.5),
        Paint()
          ..color = Colors.white
          ..style = PaintingStyle.stroke,
      );
  }

  @override
  bool shouldRepaint(_ShapePainter oldDelegate) => oldDelegate.kind != kind;
}
