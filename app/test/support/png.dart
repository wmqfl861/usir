// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';

/// The PNG file [path] shows what [draw] draws on [width] and [height].
/// `flutter test --update-goldens` writes it, without an alpha channel when
/// [isOpaque].
Future<void> expectPicture(
  String path,
  void Function(ui.Canvas canvas) draw, {
  required int width,
  required int height,
  bool isOpaque = false,
}) async {
  final recorder = ui.PictureRecorder();
  draw(ui.Canvas(recorder));
  final picture = recorder.endRecording();
  final image = await picture.toImage(width, height);
  picture.dispose();
  final pixels = await pixelsOf(image);
  image.dispose();

  final file = File(path);
  if (autoUpdateGoldenFiles) {
    file.writeAsBytesSync(encodePng(pixels, width: width, isOpaque: isOpaque));
    return;
  }
  final bytes = file.readAsBytesSync();
  expect(hasAlpha(bytes), !isOpaque);
  final codec = await ui.instantiateImageCodec(bytes);
  final stored = (await codec.getNextFrame()).image;
  expect((stored.width, stored.height), (width, height));
  final found = await pixelsOf(stored);
  stored.dispose();
  codec.dispose();
  // Not a matcher, which would print all of them.
  var differ = 0;
  for (var i = 0; i < pixels.length; i++) {
    if (pixels[i] != found[i]) differ++;
  }
  expect(differ, 0, reason: 'run it again with --update-goldens');
}

/// The pixels of [image], four bytes each: red, green, blue, alpha.
Future<Uint8List> pixelsOf(ui.Image image) async {
  final data = await image.toByteData(
    format: ui.ImageByteFormat.rawStraightRgba,
  );
  return data!.buffer.asUint8List();
}

/// A PNG file of [pixels], as [pixelsOf] gives them. Without an alpha channel
/// when [isOpaque], which the engine cannot write.
Uint8List encodePng(
  Uint8List pixels, {
  required int width,
  required bool isOpaque,
}) {
  final height = pixels.length ~/ (4 * width);
  final channels = isOpaque ? 3 : 4;
  final rows = BytesBuilder(copy: false);
  for (var y = 0; y < height; y++) {
    // Each row starts with how it is filtered: not at all.
    final row = Uint8List(1 + width * channels);
    for (var x = 0; x < width; x++) {
      final from = 4 * (y * width + x);
      if (isOpaque && pixels[from + 3] != 0xff) {
        throw ArgumentError('there is a transparent spot at $x, $y');
      }
      row.setRange(1 + x * channels, 1 + (x + 1) * channels, pixels, from);
    }
    rows.add(row);
  }
  final header = ByteData(13)
    ..setUint32(0, width)
    ..setUint32(4, height)
    ..setUint8(8, 8)
    ..setUint8(_colorType, isOpaque ? _rgb : _rgba);
  return (BytesBuilder()
        ..add(_signature)
        ..add(_chunk('IHDR', header.buffer.asUint8List()))
        ..add(_chunk('IDAT', ZLibCodec(level: 9).encode(rows.takeBytes())))
        ..add(_chunk('IEND', const [])))
      .takeBytes();
}

/// Whether the PNG file [bytes] has an alpha channel.
bool hasAlpha(Uint8List bytes) =>
    bytes[_signature.length + 8 + _colorType] == _rgba;

const _signature = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];

/// Where in the header the kind of the colours stands, and two kinds.
const _colorType = 9;
const _rgb = 2;
const _rgba = 6;

Uint8List _chunk(String type, List<int> content) {
  final body = [...ascii.encode(type), ...content];
  return (BytesBuilder()
        ..add(_number(content.length))
        ..add(body)
        ..add(_number(_crc32(body))))
      .takeBytes();
}

Uint8List _number(int value) =>
    (ByteData(4)..setUint32(0, value)).buffer.asUint8List();

int _crc32(List<int> bytes) {
  var crc = 0xffffffff;
  for (final byte in bytes) {
    crc ^= byte;
    for (var bit = 0; bit < 8; bit++) {
      crc = crc.isOdd ? (crc >> 1) ^ 0xedb88320 : crc >> 1;
    }
  }
  return crc ^ 0xffffffff;
}
