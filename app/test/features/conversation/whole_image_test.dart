// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';
import 'dart:ui' as ui;

import 'package:flutter/painting.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/features/conversation/whole_image.dart';

import '../../support/pictures.dart';

void main() {
  test('an image is unpacked no larger than a phone can bear', () {
    (int?, int?) of(int width, int height) {
      final size = WholeImage.sizeOf(width, height);
      return (size.width, size.height);
    }

    const asItIs = (null, null);
    expect(of(1, 1), asItIs);
    expect(of(3000, 2000), asItIs);
    expect(of(4096, 4096), asItIs);
    // The screenshot of a page: as wide as it stays easy to read.
    expect(of(1080, 8192), asItIs);
    expect(of(1080, 12000), (737, 8192));
    expect(of(12000, 1080), (8192, 737));
    // A photo of 48 megapixels.
    expect(of(8000, 6000), (4729, 3547));
    expect(of(20000, 2), (8192, 1));
  });

  testWidgets('it unpacks in that size', (tester) async {
    await tester.runAsync(() async {
      for (final (height, unpacked) in [(400, (60, 400)), (9000, (54, 8192))]) {
        final file = await pictureFile(
          60,
          height,
          (canvas) => canvas.drawColor(const Color(0xFF335577), BlendMode.src),
        );
        final shown = Completer<ui.Image>();
        final stream = WholeImage(file).resolve(ImageConfiguration.empty);
        stream.addListener(
          ImageStreamListener((info, _) => shown.complete(info.image)),
        );
        final image = await shown.future;
        expect((image.width, image.height), unpacked);
      }
    });
  });
}
