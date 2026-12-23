// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart' show Colors;
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/platform/phone_camera.dart';
import 'package:usir_app/shell/code_camera.dart';

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();
  final messenger = binding.defaultBinaryMessenger;
  const system = MethodChannel('org.usir.app/camera');
  const events = EventChannel('org.usir.app/camera/events');

  /// What the native side was told, in order.
  final told = <String>[];
  late MockStreamHandlerEventSink sink;

  setUp(told.clear);
  tearDown(() {
    messenger.setMockMethodCallHandler(system, null);
    messenger.setMockStreamHandler(events, null);
    binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
  });

  /// The camera of a phone that is held upright, 1920 by 1080 as it comes
  /// from there.
  void showPicture({int turns = 1, int drawnTurns = 1}) => sink.success({
    'what': 'picture',
    'texture': 7,
    'width': 1920,
    'height': 1080,
    'turns': turns,
    'drawnTurns': drawnTurns,
  });

  void showCode(String text, double x, double y) =>
      sink.success({'what': 'code', 'text': text, 'x': x, 'y': y});

  /// Opens the camera and shows it in a space of [width] by [height].
  Future<(PhoneCamera, List<String>)> open(
    WidgetTester tester, {
    double width = 400,
    double height = 400,
  }) async {
    messenger.setMockMethodCallHandler(system, (call) async {
      told.add('${call.method} ${call.arguments}');
      return null;
    });
    messenger.setMockStreamHandler(
      events,
      MockStreamHandler.inline(
        onListen: (mayAsk, events) {
          told.add('on, may ask: $mayAsk');
          sink = events;
        },
        onCancel: (_) => told.add('off'),
      ),
    );
    final camera = PhoneCamera();
    final codes = <String>[];
    camera.codes.listen(codes.add);
    await tester.pumpWidget(
      Center(
        child: SizedBox(width: width, height: height, child: camera.picture),
      ),
    );
    return (camera, codes);
  }

  /// Lets what the native side has said arrive.
  Future<void> settle(WidgetTester tester) async {
    await tester.idle();
    await tester.pump();
  }

  void goTo(List<AppLifecycleState> states) =>
      states.forEach(binding.handleAppLifecycleStateChanged);

  void leave() => goTo([AppLifecycleState.inactive, AppLifecycleState.hidden]);

  void comeBack() =>
      goTo([AppLifecycleState.inactive, AppLifecycleState.resumed]);

  testWidgets('shows what the camera sees, upright', (tester) async {
    final (camera, _) = await open(tester, height: 300);
    expect(told, ['on, may ask: true']);
    expect(camera.state.value, CameraState.starting);
    expect(find.byType(Texture), findsNothing);
    expect(
      tester.widget<ColoredBox>(find.byType(ColoredBox)).color,
      Colors.black,
    );

    showPicture();
    await settle(tester);
    expect(camera.state.value, CameraState.running);
    expect(tester.widget<Texture>(find.byType(Texture)).textureId, 7);
    // As wide as the space, and cut off above and below.
    final drawn = tester.getRect(find.byType(Texture));
    expect(drawn.width, moreOrLessEquals(400));
    expect(drawn.height, moreOrLessEquals(400 * 1920 / 1080));
    expect(drawn.center, tester.getCenter(find.byType(FittedBox)));
    expect(tester.widget<RotatedBox>(find.byType(RotatedBox)).quarterTurns, 1);

    // The phone is turned.
    showPicture(turns: 0, drawnTurns: 3);
    await settle(tester);
    expect(tester.widget<RotatedBox>(find.byType(RotatedBox)).quarterTurns, 3);
    expect(tester.getSize(find.byType(FittedBox)), const Size(400, 300));
    camera.close();
  });

  testWidgets('gives the codes that the user sees', (tester) async {
    // Of the picture's 1920 lines the 1080 in the middle fit in a square.
    final (camera, codes) = await open(tester);
    // For each turn the point of the camera's picture that comes out at the
    // left edge, in the middle of the height.
    const left = [(0.02, 0.5), (0.5, 0.98), (0.98, 0.5), (0.5, 0.02)];
    const top = [(0.5, 0.02), (0.02, 0.5), (0.5, 0.98), (0.98, 0.5)];
    for (var turns = 0; turns < 4; turns++) {
      codes.clear();
      showPicture(turns: turns);
      showCode('middle', 0.5, 0.5);
      showCode('left', left[turns].$1, left[turns].$2);
      showCode('top', top[turns].$1, top[turns].$2);
      await settle(tester);
      // Upright it is higher than wide only when it is turned by a quarter.
      expect(codes, ['middle', turns.isOdd ? 'left' : 'top'], reason: '$turns');
    }
    camera.close();
  });

  testWidgets('knows the part that a wide and a high space show', (
    tester,
  ) async {
    final (camera, codes) = await open(tester, width: 400, height: 100);
    showPicture();
    // Upright it is 1080 by 1920, and 270 lines of that are to be seen.
    for (final y in [0.42, 0.44, 0.56, 0.58]) {
      showCode('$y', y, 0.5);
    }
    await settle(tester);
    expect(codes, ['0.44', '0.56']);
    camera.close();
  });

  testWidgets('stands still and gives no codes after pause', (tester) async {
    final (camera, codes) = await open(tester);
    showPicture();
    await settle(tester);
    camera.pause();
    showCode('a', 0.5, 0.5);
    await settle(tester);
    expect(codes, isEmpty);
    expect(tester.widget<Texture>(find.byType(Texture)).freeze, isTrue);

    camera.resume();
    showCode('b', 0.5, 0.5);
    await settle(tester);
    expect(codes, ['b']);
    expect(tester.widget<Texture>(find.byType(Texture)).freeze, isFalse);
    expect(told, ['on, may ask: true', 'look false', 'look true']);
    camera.close();
  });

  testWidgets('is off while nobody sees the app', (tester) async {
    final (camera, _) = await open(tester);
    showPicture();
    camera.pause();
    await settle(tester);
    // A dialog of the system, such as the one that asks for the permission,
    // is no reason.
    goTo([AppLifecycleState.inactive, AppLifecycleState.resumed]);
    await settle(tester);
    told.clear();

    leave();
    await settle(tester);
    expect(told, ['off']);
    expect(camera.state.value, CameraState.starting);
    told.clear();

    comeBack();
    await settle(tester);
    // It does not ask the user again, and still stands still.
    expect(told, ['on, may ask: false', 'look false']);
    expect(find.byType(Texture), findsNothing);
    showPicture();
    await settle(tester);
    expect(camera.state.value, CameraState.running);
    camera.close();
  });

  testWidgets('says why there is no picture', (tester) async {
    final (camera, _) = await open(tester);
    showPicture();
    for (final (name, state) in [
      ('busy', CameraState.busy),
      ('notAllowed', CameraState.notAllowed),
      ('missing', CameraState.missing),
    ]) {
      sink.success({'what': name});
      await settle(tester);
      expect(camera.state.value, state);
      expect(find.byType(Texture), findsNothing);
    }
    camera.close();
  });

  testWidgets('is off once it is closed', (tester) async {
    final (camera, _) = await open(tester);
    showPicture();
    await settle(tester);
    told.clear();
    camera.close();
    await settle(tester);
    expect(told, ['off']);
    leave();
    comeBack();
    await settle(tester);
    expect(told, ['off']);
  });
}
