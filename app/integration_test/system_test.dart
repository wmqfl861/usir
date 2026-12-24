// SPDX-License-Identifier: AGPL-3.0-only

// What the phone does for the app's pages, on the phone's own system: links
// that open the app, the browser, the list of recent apps, screenshots, the
// screen lock, files, pictures and the network. tests/e2e/wp9/android_system.sh
// runs it and does what a user does. It waits for the lines that this test
// prints,
//
//   USIR_STEP <number> <what the user does>
//
// and opens the link usir://u#done once that is done.

import 'dart:async';
import 'dart:io';
import 'dart:math';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/generated/api/error.dart';
import 'package:usir_app/core_api/generated/api/selfcheck.dart';
import 'package:usir_app/core_api/library.dart';
import 'package:usir_app/platform/data_directory.dart';
import 'package:usir_app/platform/network.dart';
import 'package:usir_app/platform/phone_services.dart';
import 'package:usir_app/shell/system_services.dart';

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  // As in the app itself: it draws again when the system asks for it, as
  // Android 8 does after the app has been away.
  binding.framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;
  // What never happens fails the test.
  binding.defaultTestTimeout = const Timeout(Duration(minutes: 5));

  final system = PhoneServices();
  final links = StreamIterator(system.openedLinks);
  var steps = 0;

  Future<String> nextLink() async {
    expect(await links.moveNext(), isTrue);
    return links.current;
  }

  /// Has the script do [what].
  Future<void> user(String what) async {
    debugPrint('USIR_STEP ${++steps} $what');
    expect(await nextLink(), 'usir://u#done');
    // A link can be there before the app is in front again, and then it is too
    // early for a dialog.
    for (var i = 0; i < 50; i++) {
      if (binding.lifecycleState == AppLifecycleState.resumed) return;
      await Future<void>.delayed(const Duration(milliseconds: 100));
    }
  }

  /// Fills the screen with a color that the script can find in a screenshot.
  Future<void> showGreen(WidgetTester tester) async {
    await tester.pumpWidget(const ColoredBox(color: Color(0xff00ff00)));
    await tester.pump();
  }

  testWidgets('links that open the app', (tester) async {
    debugPrint('USIR_STEP ${++steps} open-links');
    expect(await nextLink(), 'usir://u#%E4%B8%80');
    // The website hands this over in two parts.
    expect(await nextLink(), 'usir://oidc#state=a&id_token=b%2Bc');
    expect(await nextLink(), 'https://usir.example/c#two');
    expect(await nextLink(), 'usir://u#done');
  });

  testWidgets('pages in the browser', (tester) async {
    expect(await system.openInBrowser('intent://example.org'), isFalse);
    expect(await system.openInBrowser('https://example.org/'), isTrue);
    await user('see-browser');
    expect(
      await system.openLoginPage('https://example.org/'),
      LoginPage.opened,
    );
    // The answer closes the page.
    await user('log-in');
    expect(await system.openAppSettings(), isTrue);
    await user('see-settings');
  });

  testWidgets('what screenshots and recent apps show', (tester) async {
    await showGreen(tester);
    await user('see-green');
    await system.hideScreen(hide: true);
    await user('see-nothing');
    await user('see-nothing-in-recent-apps');
    await system.hideScreen(hide: false);
    await user('see-green');
    await user('see-green-in-recent-apps');
    await system.hideInRecentApps(hide: true);
    await user('see-nothing-in-recent-apps');
    await system.hideInRecentApps(hide: false);
    await user('see-green-in-recent-apps');
  });

  testWidgets('a screen that stays on', (tester) async {
    await system.keepScreenOn(on: true);
    await user('see-screen-stays-on');
    await system.keepScreenOn(on: false);
    await user('see-screen-goes-off');
  });

  testWidgets('the owner of the phone', (tester) async {
    expect(
      await system.confirmOwner(reason: 'A test'),
      OwnerCheck.noScreenLock,
    );
    await user('set-pin');
    var check = system.confirmOwner(reason: 'A test');
    await user('type-pin');
    expect(await check, OwnerCheck.confirmed);
    check = system.confirmOwner(reason: 'A test');
    await user('go-back');
    expect(await check, OwnerCheck.closed);
    await user('clear-pin');
  });

  testWidgets('a picture', (tester) async {
    var picture = system.pickPicture(limit: 1 << 20);
    await user('go-back');
    expect(await picture, isNull);

    picture = system.pickPicture(limit: 1 << 20);
    await user('choose-picture');
    final bytes = (await picture)!;
    // The script's one, a PNG, as it is.
    expect(bytes.take(4), [0x89, 0x50, 0x4e, 0x47]);
    final image = await decodeImageFromList(bytes);
    expect((image.width, image.height), (48, 32));

    picture = system.pickPicture(limit: bytes.length - 1);
    final tooLarge = expectLater(
      picture,
      _throwsCode('USIR_APP_FILE_TOO_LARGE'),
    );
    await user('choose-picture');
    await tooLarge;
  });

  testWidgets('pictures to send', (tester) async {
    await user('add-picture');
    var chosen = system.pickPictures(most: 3);
    await user('go-back');
    expect((await chosen).pictures, isEmpty);

    chosen = system.pickPictures(most: 3);
    await user('choose-two-pictures');
    final ChosenPictures(:pictures, :unreadable, :tooMany) = await chosen;
    // The PNG file as it is, and the BMP file as a JPEG file: Android can make
    // one from 9 on.
    expect((pictures.length + unreadable, tooMany), (2, 0));
    expect(pictures, isNotEmpty);
    for (final picture in pictures) {
      final bytes = File(picture.path).readAsBytesSync();
      expect(bytes, hasLength(picture.bytes));
      final image = await decodeImageFromList(bytes);
      expect((
        bytes.first,
        image.width,
        image.height,
      ), anyOf((0x89, 48, 32), (0xff, 64, 40)));
      await system.deleteFile(picture.path);
    }
  });

  testWidgets('files', (tester) async {
    final random = Random();
    final contents = Uint8List.fromList(
      List.generate(3 << 20, (_) => random.nextInt(256)),
    );
    final path = await system.newFile();
    File(path).writeAsBytesSync(contents);

    var kept = system.keepFile(path, name: 'U社 test.backup');
    await user('go-back');
    expect(await kept, isFalse);
    kept = system.keepFile(path, name: 'U社 test.backup');
    await user('save-file');
    expect(await kept, isTrue);
    await system.deleteFile(path);

    final copy = await system.newFile();
    var name = system.pickFile(to: copy);
    await user('go-back');
    expect(await name, isNull);
    name = system.pickFile(to: copy, limit: contents.length);
    await user('choose-file');
    expect(await name, 'U社 test.backup');
    expect(listEquals(File(copy).readAsBytesSync(), contents), isTrue);
    await system.deleteFile(copy);

    name = system.pickFile(to: copy, limit: contents.length - 1);
    final tooLarge = expectLater(name, _throwsCode('USIR_APP_FILE_TOO_LARGE'));
    await user('choose-file');
    await tooLarge;
    expect(File(copy).existsSync(), isFalse);
  });

  testWidgets('the clipboard', (tester) async {
    await system.copySecret('12 words');
    final data = await Clipboard.getData(Clipboard.kTextPlain);
    expect(data?.text, '12 words');
  });

  testWidgets('the network', (tester) async {
    final networks = StreamIterator(phoneNetwork());
    expect(await networks.moveNext(), isTrue);
    expect(networks.current, isNot(NetworkKind.none));
    await user('leave-network');
    do {
      expect(await networks.moveNext(), isTrue);
    } while (networks.current != NetworkKind.none);
    await user('come-back');
    expect(await networks.moveNext(), isTrue);
    expect(networks.current, isNot(NetworkKind.none));
    await networks.cancel();
  });

  testWidgets('secrets, and a locked phone', (tester) async {
    await loadCoreLibrary();
    final dir = await coreDataDirectory();

    /// The code that a self-check fails with, if it does. It also looks at
    /// the secrets of the last one, which stay while the screen lock changes.
    Future<String?> problem() async {
      try {
        await runSelfcheck(dir: dir);
        return null;
      } on UsirError catch (error) {
        return error.code;
      }
    }

    expect(await problem(), isNull);
    await user('set-pin');
    expect(await problem(), isNull);

    // No link opens while the phone is locked, so nothing tells when that is
    // done.
    debugPrint('USIR_STEP ${++steps} lock');
    String? locked;
    for (var i = 0; i < 20 && locked == null; i++) {
      locked = await problem();
    }
    expect(locked, 'USIR_SECRET_STORE_LOCKED');
    await user('unlock');
    expect(await problem(), isNull);
    await user('clear-pin');
    expect(await problem(), isNull);

    await user('damage-secret');
    expect(await problem(), 'USIR_SECRET_STORE_LOST');
    expect(await problem(), isNull);
  });
}

Matcher _throwsCode(String code) =>
    throwsA(isA<UsirError>().having((e) => e.code, 'code', code));
