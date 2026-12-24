// SPDX-License-Identifier: AGPL-3.0-only

// The icons of the app in the Android and the iOS project, and what the
// phones show while the app starts. The pictures are drawn from
// `lib/design/app_mark.dart`: `flutter test --update-goldens` writes them,
// and without it this test fails when one of them is not what it should be.
// Android's drawings and the colours of both projects are written by hand,
// and compared here.

import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';
import 'package:material_ui/material_ui.dart';
import 'package:usir_app/design/design.dart';

import '../support/png.dart';

const _android = 'android/app/src/main/res';
const _ios = 'ios/Runner/Assets.xcassets';

/// The whole icon, square, without a transparent spot: the App Store takes
/// no other, and iOS rounds the corners.
void _full(Canvas canvas) => canvas
  ..drawRect(AppIcon.area, AppIcon.backgroundPaint())
  ..drawPath(AppIcon.mark(), Paint()..color = AppIcon.ink);

/// For Android before version 8, which shows an icon as it is.
void _rounded(Canvas canvas) => canvas
  ..drawRRect(AppIcon.outline(), AppIcon.backgroundPaint())
  ..drawPath(AppIcon.mark(), Paint()..color = AppIcon.ink);

/// For the dark home screen of iOS, which puts its own background behind it.
void _dark(Canvas canvas) =>
    canvas.drawPath(AppIcon.mark(), Paint()..color = UsirColors.dark.accent);

/// For a home screen in one colour, which iOS mixes from the lightness.
void _tinted(Canvas canvas) => canvas
  ..drawRect(AppIcon.area, Paint()..color = const Color(0xff000000))
  ..drawPath(AppIcon.mark(), Paint()..color = AppIcon.ink);

void main() {
  for (final (density, side) in [
    ('mdpi', 48),
    ('hdpi', 72),
    ('xhdpi', 96),
    ('xxhdpi', 144),
    ('xxxhdpi', 192),
  ]) {
    _icon(
      '$_android/mipmap-$density/ic_launcher.png',
      _rounded,
      side: side,
      // With the margin that icons on Android have.
      shown: AppIcon.square.inflate(8),
    );
  }
  const set = '$_ios/AppIcon.appiconset';
  _icon('$set/AppIcon.png', _full, side: 1024, isOpaque: true);
  _icon('$set/AppIcon-dark.png', _dark, side: 1024);
  _icon('$set/AppIcon-tinted.png', _tinted, side: 1024, isOpaque: true);

  test('iOS finds every icon', () {
    final images = _images('$set/Contents.json');
    expect(
      {for (final image in images) image['filename']},
      {
        for (final file in Directory(set).listSync())
          if (file.path.endsWith('.png')) file.uri.pathSegments.last,
      },
    );
    expect({for (final image in images) image['size']}, {'1024x1024'});
  });

  test('Android draws the same mark', () {
    for (final name in ['ic_launcher_foreground', 'launch_mark', 'notice']) {
      final drawing = File('$_android/drawable/$name.xml').readAsStringSync();
      final paths = [
        for (final match in RegExp('pathData="([^"]+)"').allMatches(drawing))
          _path(match[1]!),
      ];
      expect(
        paths,
        contains(_covers(AppIcon.mark())),
        reason: 'the mark in $name.xml',
      );
      if (name == 'launch_mark') {
        expect(
          paths,
          contains(_covers(Path()..addRRect(AppIcon.outline()))),
          reason: 'the outline in $name.xml',
        );
      }
    }
  });

  test('the website and the console show the same icon', () {
    final drawing = File('../web/shared/icon.svg').readAsStringSync();
    List<String> all(String attribute) => [
      for (final match in RegExp('$attribute="([^"]+)"').allMatches(drawing))
        match[1]!,
    ];
    final Rect(:left, :top, :width, :height) = AppIcon.square;
    expect(all('viewBox').single.split(' ').map(double.parse), [
      left,
      top,
      width,
      height,
    ]);
    expect(all('stop-color'), [
      for (final color in AppIcon.background) _hex(color),
    ]);
    expect(all(' d').map(_path), [
      _covers(Path()..addRRect(AppIcon.outline())),
      _covers(AppIcon.mark()),
    ]);
  });

  test('Android has the colours of the app', () {
    for (final name in ['ic_launcher_background', 'launch_mark']) {
      final drawing = File('$_android/drawable/$name.xml').readAsStringSync();
      expect(
        [
          for (final match in RegExp(
            '(?:start|end)Color="(#[0-9A-F]{6})"',
          ).allMatches(drawing))
            match[1],
        ],
        [for (final color in AppIcon.background) _hex(color)],
        reason: name,
      );
    }
    for (final (folder, colors) in [
      ('values', UsirColors.light),
      ('values-night', UsirColors.dark),
    ]) {
      expect(
        File('$_android/$folder/colors.xml').readAsStringSync(),
        contains('<color name="page">${_hex(colors.page)}</color>'),
        reason: folder,
      );
    }
  });

  test('iOS has the colours of the app', () {
    final colors =
        (jsonDecode(
              File('$_ios/Page.colorset/Contents.json').readAsStringSync(),
            ) as Map<String, Object?>)['colors']!
            as List<Object?>;
    String shade(Object? entry) {
      final parts =
          ((entry! as Map<String, Object?>)['color']!
                  as Map<String, Object?>)['components']!
              as Map<String, Object?>;
      return '#${[
        for (final part in ['red', 'green', 'blue']) (parts[part]! as String).substring(2),
      ].join()}';
    }

    expect(colors, hasLength(2));
    expect((colors[0]! as Map<String, Object?>)['appearances'], isNull);
    expect(shade(colors[0]), _hex(UsirColors.light.page));
    expect(
      (colors[1]! as Map<String, Object?>)['appearances'].toString(),
      contains('dark'),
    );
    expect(shade(colors[1]), _hex(UsirColors.dark.page));
    expect(
      File('ios/Runner/Base.lproj/LaunchScreen.storyboard').readAsStringSync(),
      contains('<color key="backgroundColor" name="Page"/>'),
    );
  });
}

/// Checks that the file at [path] shows [draw], or writes it. [shown] is
/// what it shows of [AppIcon.area], on [side] pixels each way.
void _icon(
  String path,
  void Function(Canvas canvas) draw, {
  required int side,
  Rect shown = AppIcon.square,
  bool isOpaque = false,
}) => testWidgets('is the icon in $path', (tester) async {
  await tester.runAsync(() async {
    final recorder = ui.PictureRecorder();
    final canvas = Canvas(recorder)
      ..scale(side / shown.width)
      ..translate(-shown.left, -shown.top);
    draw(canvas);
    final picture = recorder.endRecording();
    final image = await picture.toImage(side, side);
    picture.dispose();
    final pixels = await pixelsOf(image);
    image.dispose();

    final file = File(path);
    if (autoUpdateGoldenFiles) {
      file.writeAsBytesSync(encodePng(pixels, width: side, isOpaque: isOpaque));
      return;
    }
    final bytes = file.readAsBytesSync();
    expect(hasAlpha(bytes), !isOpaque);
    final codec = await ui.instantiateImageCodec(bytes);
    final stored = (await codec.getNextFrame()).image;
    expect((stored.width, stored.height), (side, side));
    final found = await pixelsOf(stored);
    stored.dispose();
    codec.dispose();
    // Not a matcher, which would print all of them.
    var differ = 0;
    for (var i = 0; i < pixels.length; i++) {
      if (pixels[i] != found[i]) differ++;
    }
    expect(differ, 0, reason: 'run it again with --update-goldens');
  });
});

List<Map<String, Object?>> _images(String path) => [
  for (final image
      in (jsonDecode(File(path).readAsStringSync())
              as Map<String, Object?>)['images']!
          as List<Object?>)
    image! as Map<String, Object?>,
];

String _hex(Color color) =>
    '#${(color.toARGB32() & 0xffffff).toRadixString(16).padLeft(6, '0').toUpperCase()}';

/// A path that covers what [expected] covers, to a tenth of a unit.
Matcher _covers(Path expected) => predicate<Path>((path) {
  for (var x = 0.05; x < AppIcon.area.width; x += 0.5) {
    for (var y = 0.05; y < AppIcon.area.height; y += 0.5) {
      final at = Offset(x, y);
      if (path.contains(at) != expected.contains(at)) return false;
    }
  }
  return true;
}, 'covers the same');

/// The path that [data] describes, as in SVG and in Android's drawings, with
/// the commands M, H, V, A and Z.
Path _path(String data) {
  final path = Path();
  var at = Offset.zero;
  for (final match in RegExp('([A-Z])([^A-Z]*)').allMatches(data)) {
    final numbers = [
      for (final number in match[2]!.trim().split(RegExp('[ ,]+')))
        if (number.isNotEmpty) double.parse(number),
    ];
    switch (match[1]) {
      case 'M':
        at = Offset(numbers[0], numbers[1]);
        path.moveTo(at.dx, at.dy);
      case 'H':
        at = Offset(numbers[0], at.dy);
        path.lineTo(at.dx, at.dy);
      case 'V':
        at = Offset(at.dx, numbers[0]);
        path.lineTo(at.dx, at.dy);
      case 'A':
        at = Offset(numbers[5], numbers[6]);
        path.arcToPoint(
          at,
          radius: Radius.elliptical(numbers[0], numbers[1]),
          largeArc: numbers[3] == 1,
          clockwise: numbers[4] == 1,
        );
      case 'Z':
        path.close();
      case final other:
        throw FormatException('no such command here', other);
    }
  }
  return path;
}
