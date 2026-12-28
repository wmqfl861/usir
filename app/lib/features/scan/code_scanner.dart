// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../design/design.dart';
import '../../shell/code_camera.dart';
import '../../shell/phone_settings.dart';
import '../../shell/system_services.dart';
import '../common/common.dart';
import 'l10n/scan_localizations.dart';

/// The picture of the camera, which looks for QR codes: every page that scans
/// one shows this. It fills the space it gets, and is a square on a page that
/// scrolls; the title and the hints around it belong to the page. Where the
/// camera does not work, it says why and what the user can do.
///
/// It gives the page the text of a code as it is, for `UsirApp.openLink` with
/// the entry of that page (`contracts/formats/links.md`, "入口"). Codes come
/// from the camera only, never from pictures on the phone.
///
/// It gives the same text again only once the code was out of the picture for
/// a moment ([rest]). While the page works on a code it sets [active] to
/// false: the picture stands still and nothing more is given. The scanner
/// takes a break as well while a dialog or a sheet is on top of its page, and
/// turns the camera off while another page covers it.
class CodeScanner extends StatefulWidget {
  const CodeScanner({
    super.key,
    required this.onCode,
    this.active = true,
    this.missingText,
  });

  /// Gets the text of a code that the camera sees.
  final ValueChanged<String> onCode;

  /// Whether to look for codes.
  final bool active;

  /// What to do on a phone without a camera, on a page where a link does not
  /// do instead of the code.
  final String? missingText;

  /// How long after a break, or after the code went out of the picture, the
  /// scanner gives the same text again: time enough to point the phone
  /// somewhere else.
  static const rest = Duration(seconds: 2);

  @override
  State<CodeScanner> createState() => _CodeScannerState();
}

class _CodeScannerState extends State<CodeScanner> {
  /// The scanners that are to be seen, the latest last. There are two while
  /// one page slides over another one or away from it, and the phone has only
  /// one camera: the other one waits until the first has let go of it.
  static final List<_CodeScannerState> _line = [];

  SystemServices? _system;

  /// The camera, while the page is to be seen and it is the turn of this one.
  CodeCamera? _camera;
  StreamSubscription<String>? _codes;

  /// Whether the camera looks for codes.
  bool _looking = false;

  /// The text that was given last, until it may be given again.
  String? _given;
  Timer? _forget;

  /// Whether [_given] was given before the last break.
  bool _givenBefore = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _system = SystemScope.of(context);
    // Pages that another one covers do not animate; nor do they need the
    // camera.
    final seen = TickerMode.valuesOf(context).enabled;
    if (seen && !_line.contains(this)) {
      _line.add(this);
      if (_line.length == 1) _open();
    } else if (!seen) {
      _leave();
    }
    _lookOrRest();
  }

  @override
  void didUpdateWidget(CodeScanner oldWidget) {
    super.didUpdateWidget(oldWidget);
    _lookOrRest();
  }

  @override
  void dispose() {
    _forget?.cancel();
    _leave();
    super.dispose();
  }

  /// This one is not to be seen any more. Who waits for the camera gets it.
  void _leave() {
    _line.remove(this);
    if (_camera == null) return;
    _close();
    // Not at once: this runs while pages are built.
    scheduleMicrotask(_passOn);
  }

  static void _passOn() {
    if (_line.isEmpty || _line.any((scanner) => scanner._camera != null)) {
      return;
    }
    _line.last
      ..setState(_line.last._open)
      .._lookOrRest();
  }

  void _open() {
    final camera = _camera = _system!.openCamera();
    _codes = camera.codes.listen(_onSeen);
    _looking = true;
    _afterBreak();
  }

  void _close() {
    _codes?.cancel();
    _camera?.close();
    _camera = null;
    _looking = false;
  }

  /// Opens the camera anew after it did not start.
  void _retry() {
    setState(() {
      _close();
      _open();
    });
    _lookOrRest();
  }

  void _lookOrRest() {
    final camera = _camera;
    if (camera == null) return;
    // False while a dialog is on top of the page.
    final look = widget.active && (ModalRoute.isCurrentOf(context) ?? true);
    if (look == _looking) return;
    _looking = look;
    if (look) {
      camera.resume();
      _afterBreak();
    } else {
      camera.pause();
      _forget?.cancel();
    }
  }

  /// Another page may also have covered this one while it worked on the code.
  void _afterBreak() {
    _givenBefore = true;
    _forgetLater();
  }

  void _onSeen(String text) {
    if (!_looking) return;
    if (text == _given) {
      // It is still in the picture. After a break it is given again all the
      // same, for a user who has not moved and wants to try once more.
      if (!_givenBefore) _forgetLater();
      return;
    }
    _given = text;
    _givenBefore = false;
    _forgetLater();
    widget.onCode(text);
  }

  void _forgetLater() {
    _forget?.cancel();
    _forget = Timer(CodeScanner.rest, () => _given = null);
  }

  @override
  Widget build(BuildContext context) {
    final camera = _camera;
    if (camera == null) return const _Space();
    return ValueListenableBuilder(
      valueListenable: camera.state,
      builder: (context, state, _) => switch (state) {
        CameraState.starting || CameraState.running => _picture(camera, state),
        CameraState.notAllowed ||
        CameraState.busy ||
        CameraState.missing => _problem(state),
      },
    );
  }

  Widget _picture(CodeCamera camera, CameraState state) => Semantics(
    container: true,
    label: ScanLocalizations.of(context).scanPicture,
    child: _Space(
      child: Stack(
        fit: StackFit.expand,
        children: [
          ClipRect(child: ExcludeSemantics(child: camera.picture)),
          if (state == CameraState.running)
            const CustomPaint(painter: _FramePainter())
          else
            // White, as the space is black in both themes.
            Theme(data: usirTheme(Brightness.dark), child: const PageLoading()),
        ],
      ),
    ),
  );

  Widget _problem(CameraState state) {
    final texts = ScanLocalizations.of(context);
    return switch (state) {
      CameraState.notAllowed => PagePlaceholder(
        icon: Icons.no_photography_outlined,
        title: texts.scanNotAllowedTitle,
        text: texts.scanNotAllowedText,
        action: const PhoneSettingsButton(key: Key('scan.settings')),
      ),
      CameraState.busy => PagePlaceholder(
        icon: Icons.videocam_off_outlined,
        title: texts.scanBusyTitle,
        text: texts.scanBusyText,
        action: UsirButton(
          key: const Key('scan.retry'),
          label: CommonLocalizations.of(context).commonRetry,
          rank: ButtonRank.secondary,
          expand: false,
          onPressed: _retry,
        ),
      ),
      _ => PagePlaceholder(
        icon: Icons.no_photography_outlined,
        title: texts.scanMissingTitle,
        text: widget.missingText ?? texts.scanMissingText,
      ),
    };
  }
}

/// The space for the picture of the camera, which is black without one: all
/// that there is, or a square on a page that scrolls.
class _Space extends StatelessWidget {
  const _Space({this.child});

  final Widget? child;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, space) => SizedBox(
      width: space.maxWidth,
      height: space.hasBoundedHeight ? space.maxHeight : space.maxWidth,
      child: ColoredBox(color: Colors.black, child: child),
    ),
  );
}

/// The body of a page that scans codes: the picture of the camera, and below
/// it what the page has to say. Long texts scroll there instead of pushing
/// out the picture.
class ScannerBody extends StatefulWidget {
  const ScannerBody({super.key, required this.scanner, required this.below});

  /// The picture.
  final CodeScanner scanner;

  /// What to scan, and what else there is to do.
  final Widget below;

  @override
  State<ScannerBody> createState() => _ScannerBodyState();
}

class _ScannerBodyState extends State<ScannerBody> {
  /// The picture goes to another place when the user turns the phone or
  /// changes the size of its texts. A new one would open the camera before the
  /// old one has closed it, and get no picture.
  final _picture = GlobalKey();

  @override
  Widget build(BuildContext context) {
    final text = Padding(
      padding: EdgeInsets.fromLTRB(
        Gaps.l,
        Gaps.l,
        Gaps.l,
        Gaps.l + MediaQuery.paddingOf(context).bottom,
      ),
      child: widget.below,
    );
    // The text below keeps clear of the phone's buttons, not the picture.
    final scanner = MediaQuery.removePadding(
      key: _picture,
      context: context,
      removeBottom: true,
      child: widget.scanner,
    );
    if (TextSizes.areLarge(context)) {
      // Half a page has room for a few words only, so all of it scrolls.
      return SingleChildScrollView(child: Column(children: [scanner, text]));
    }
    return LayoutBuilder(
      builder: (context, space) => Column(
        children: [
          Expanded(child: scanner),
          ConstrainedBox(
            constraints: BoxConstraints(maxHeight: space.maxHeight / 2),
            child: SingleChildScrollView(child: text),
          ),
        ],
      ),
    );
  }
}

/// Where to hold the code: a square in the middle, and what is around it a
/// little darker. The camera sees the codes outside of it as well.
class _FramePainter extends CustomPainter {
  const _FramePainter();

  /// The largest side of the square, and how much of the space it takes when
  /// that is smaller.
  static const _side = 260.0;
  static const _share = 0.7;

  static const _corner = 28.0;
  static const _stroke = 4.0;

  @override
  void paint(Canvas canvas, Size size) {
    final shortest = size.shortestSide * _share;
    final side = shortest < _side ? shortest : _side;
    final square = RRect.fromRectAndRadius(
      Rect.fromCenter(
        center: size.center(Offset.zero),
        width: side,
        height: side,
      ),
      const Radius.circular(Corners.sheet),
    );
    canvas
      ..drawDRRect(
        RRect.fromRectAndRadius(Offset.zero & size, Radius.zero),
        square,
        Paint()..color = const Color(0x73000000),
      )
      // Only the four corners of the edge.
      ..save()
      ..clipPath(_corners(square.outerRect))
      ..drawRRect(
        square.deflate(_stroke / 2),
        Paint()
          ..color = Colors.white
          ..style = PaintingStyle.stroke
          ..strokeWidth = _stroke,
      )
      ..restore();
  }

  Path _corners(Rect square) {
    const size = Size(_corner, _corner);
    final path = Path();
    for (final corner in [
      square.topLeft,
      square.topRight - const Offset(_corner, 0),
      square.bottomLeft - const Offset(0, _corner),
      square.bottomRight - const Offset(_corner, _corner),
    ]) {
      path.addRect(corner & size);
    }
    return path;
  }

  @override
  bool shouldRepaint(_FramePainter oldDelegate) => false;
}
