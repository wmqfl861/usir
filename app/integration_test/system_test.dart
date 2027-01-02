// SPDX-License-Identifier: AGPL-3.0-only

// What the phone does for the app's pages, on the phone's own system: links
// that open the app, the browser, the list of recent apps, screenshots, the
// screen lock, files, pictures, the camera, voice messages, pushes and the
// network.
// tests/e2e/wp9/android_system.sh runs it and does what a user does. It waits
// for the lines that this test prints,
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
import 'package:usir_app/core_api/mock/mock_server.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/features/messages/blocked_page.dart';
import 'package:usir_app/generated/usir_constants.g.dart';
import 'package:usir_app/platform/data_directory.dart';
import 'package:usir_app/platform/network.dart';
import 'package:usir_app/platform/phone_services.dart';
import 'package:usir_app/platform/push.dart';
import 'package:usir_app/shell/code_camera.dart';
import 'package:usir_app/shell/system_services.dart';
import 'package:usir_app/shell/voice.dart';

import '../test/scenarios/email_sign_up.dart';
import '../test/support/core_harness.dart';
import 'system.dart';

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized();
  // As in the app itself: it draws again when the system asks for it, as
  // Android 8 does after the app has been away.
  binding.framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;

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

  phoneTest('links that open the app', (tester) async {
    debugPrint('USIR_STEP ${++steps} open-links');
    expect(await nextLink(), 'usir://u#%E4%B8%80');
    // The website hands this over in two parts.
    expect(await nextLink(), 'usir://oidc#state=a&id_token=b%2Bc');
    expect(await nextLink(), 'https://${UsirConstants.websiteDomain}/c#two');
    expect(await nextLink(), 'usir://u#done');
  });

  phoneTest('pages in the browser', (tester) async {
    expect(await system.openInBrowser('intent://example.org'), isFalse);
    expect(await system.openInBrowser('https://example.org/'), isTrue);
    await user('see-browser');
    final login = system.openLoginPage('https://example.org/');
    // The script's link closes the page. A browser with Auth Tab tells only
    // then that there is no answer.
    await user('log-in');
    expect(await login, isNot(LoginPage.noBrowser));
    expect(await system.openAppSettings(), isTrue);
    await user('see-settings');
  });

  phoneTest('a browser that hands the answer of a login over', (tester) async {
    await user('change-browser');
    Future<LoginPage> open(String page) =>
        system.openLoginPage('https://login.example/$page');
    expect(await open('closed'), LoginPage.closed);
    expect(await open('done'), LoginPage.opened);
    expect(
      await nextLink(),
      'https://${UsirConstants.websiteDomain}/oidc#state=auth-tab',
    );
    // When it cannot tell that the website is this app's, a tab is the way.
    expect(await open('not-ours'), LoginPage.opened);
    expect(await nextLink(), 'usir://oidc#state=tab');
    await user('change-browser-back');
  });

  phoneTest('what screenshots and recent apps show', (tester) async {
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

  phoneTest('a screen that stays on', (tester) async {
    await system.keepScreenOn(on: true);
    await user('see-screen-stays-on');
    await system.keepScreenOn(on: false);
    await user('see-screen-goes-off');
  });

  phoneTest('the owner of the phone', (tester) async {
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

  phoneTest('a picture', (tester) async {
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

  phoneTest('pictures to send', (tester) async {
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

  phoneTest('a picture for the photos', (tester) async {
    final path = await system.newFile();
    File(path).writeAsBytesSync(await greenPicture());
    final saved = system.savePicture(path, name: 'U社 test.png');
    await user('allow-photos');
    expect(await saved, isTrue);
    // It is another one, not the same again. Its ending does not fit.
    expect(await system.savePicture(path, name: 'U社 test'), isTrue);
    await user('see-photos');

    File(path).writeAsStringSync('no picture');
    await expectLater(
      system.savePicture(path, name: 'U社 test.png'),
      _throwsCode('USIR_APP_FILE_UNREADABLE'),
    );
    await system.deleteFile(path);
  });

  phoneTest('files', (tester) async {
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

  phoneTest('a file in another app', (tester) async {
    final path = await system.newFile();
    File(path).writeAsStringSync('What the file says');
    // Whoever sent it could have the user install it.
    expect(await system.openFile(path, name: 'U社.apk'), isFalse);
    expect(File(path).existsSync(), isTrue);

    expect(await system.openFile(path, name: 'U社 test.txt'), isTrue);
    await user('read-file');
  });

  phoneTest('a code in front of the camera', (tester) async {
    // An emulator's camera can stay dark. That is no reason to wait as long as a test may take.
    const limit = Duration(minutes: 1);
    final camera = system.openCamera();
    var seen = Completer<String>();
    final codes = camera.codes.listen((text) {
      if (!seen.isCompleted) seen.complete(text);
    });
    await tester.pumpWidget(
      Directionality(
        textDirection: TextDirection.ltr,
        child: SizedBox.expand(child: camera.picture),
      ),
    );
    expect(camera.state.value, CameraState.starting);
    await user('allow-camera');
    expect(await seen.future.timeout(limit), 'usir://u#code');
    expect(camera.state.value, CameraState.running);

    // Others can use the camera while the app is away.
    await user('leave-camera');
    seen = Completer();
    expect(await seen.future.timeout(limit), 'usir://u#code');

    camera.close();
    await codes.cancel();
    await user('see-camera-off');
  });

  phoneTest('voice messages', (tester) async {
    var access = system.askForMicrophone();
    await user('refuse');
    expect(await access, MicrophoneAccess.notAllowed);
    access = system.askForMicrophone();
    await user('allow-microphone');
    expect(await access, MicrophoneAccess.allowed);
    expect(await system.askForMicrophone(), MicrophoneAccess.allowed);
    await recordAndPlay(system);

    final path = await system.newFile();
    // A slow machine takes its time to leave the app and to come back.
    final length = await recordUntil(system, path, () => user('leave-app'));
    final player = system.openVoice(File(path).readAsBytesSync());
    bool isOver(VoicePlayerState state) => state == VoicePlayerState.ended;
    await until(player.state, isOver, longer: length);
    await recordUntil(system, path, () => user('take-a-call'));
    await expectLater(
      system.recordVoice(to: path),
      _throwsCode(SystemErrorCodes.microphoneBusy),
    );
    expect(File(path).existsSync(), isFalse);
    player.play();
    await wait(1000);
    expect(player.state.value, isNot(VoicePlayerState.playing));
    await user('end-the-call');
    // Android may keep the sound for a moment after the call. A user would
    // press once more, too.
    for (var i = 0; i < 20; i++) {
      player.play();
      await wait(1000);
      if (player.state.value == VoicePlayerState.playing) break;
    }
    expect(player.state.value, VoicePlayerState.playing);
    player.close();
  });

  phoneTest('the clipboard', (tester) async {
    Future<String?> clipboard() async =>
        (await Clipboard.getData(Clipboard.kTextPlain))?.text;
    await system.copySecret('12 words');
    expect(await clipboard(), '12 words');

    // The user has been to their password manager. An app may look at the
    // clipboard only once its window has the keyboard again.
    await user('leave-app');
    await wait(1000);
    expect(await clipboard(), anyOf(isNull, isEmpty));

    // What they have copied since is not to go.
    await system.copySecret('12 words');
    await Clipboard.setData(const ClipboardData(text: 'their own'));
    await user('leave-app');
    await wait(1000);
    expect(await clipboard(), 'their own');
  });

  phoneTest('pushes', (tester) async {
    final core = MockUsirApp(
      session: const SessionState(
        phase: SessionPhase.signedIn,
        userId: '@a:usir.test',
      ),
    );
    final push = PhonePush(core);
    // Before Android 13 nobody asks.
    await user('allow-notices');
    expect(push.problem.value, isNot(NoticeProblem.notAllowed));

    await push.openSettings();
    await user('see-notice-settings');
    // An emulator has no maker with settings of its own.
    expect(push.ways.value.maker, isNull);
    await push.openMakersSettings();
    await user('see-settings');

    // While the app is in front the core library decides.
    core.pushApi.onScreen.add('!seen:usir.test');
    await user('push-seen');
    expect(core.pushApi.signals, [('!seen:usir.test', r'$1')]);
    core.pushApi.unreadRooms.add('!other:usir.test');
    core.pushApi.unread.value = 1;
    await user('push-other');
    expect(core.pushApi.signals.last, ('!other:usir.test', r'$2'));
    core.pushApi.unreadRooms.clear();
    core.pushApi.unread.value = 0;
    await user('see-no-notice');

    // Nothing of what comes behind the app's back goes through Dart.
    await user('push-behind-and-tap');
    expect(core.pushApi.signals, hasLength(2));
    expect(await push.tapped.first, '!behind:usir.test');
    push.dispose();
  });

  // The script has given the phone one more address, 10.9.8.7, and two in one
  // local network. None is of the network that the phone uses. So what goes from
  // the first ends when the network changes, and what stays near does not.
  phoneTest('the network', (tester) async {
    final old = await OwnConnection.between('10.9.8.7', '127.0.0.1');
    final near = await OwnConnection.between('10.9.7.7', '10.9.7.8');
    final own = await OwnConnection.between('127.0.0.1', '127.0.0.1');
    final networks = StreamIterator(phoneNetwork());
    expect(await networks.moveNext(), isTrue);
    expect(networks.current, isNot(NetworkKind.none));
    expect(old.isOver, isFalse);
    await user('leave-network');
    do {
      expect(await networks.moveNext(), isTrue);
    } while (networks.current != NetworkKind.none);
    await user('come-back');
    expect(await networks.moveNext(), isTrue);
    expect(networks.current, isNot(NetworkKind.none));
    await old.ends();
    await near.works();
    await own.works();
    await networks.cancel();
  });

  // Newer Androids want to know beforehand whether the app goes back by itself;
  // older ones tell it that the user wants to. Here with the whole app, whose
  // tabs and lock have a say in it as well.
  phoneTest('going back', (tester) async {
    Finder key(String name) => find.byKey(Key(name));
    Future<void> open(String row) async {
      await scrollTo(tester, key(row));
      await tapWhenFound(tester, key(row));
    }

    // After each test Flutter forgets that the app is in front, and tells
    // Android nothing about going back until it hears so again.
    await user('leave-app');
    await emailSignUp(
      tester,
      MockUsirApp(),
      address: 'me@example.org',
      code: () async => MockCodeCheck.code,
    );
    await tapWhenFound(tester, key('tab.me'));
    for (var i = 0; i < 2; i++) {
      await open('me.privacy');
      await open('privacy.blocked');
      await pumpUntilFound(tester, find.byType(BlockedPage));
      await user('press-back');
      await pumpUntilGone(tester, find.byType(BlockedPage));
      expect(key('privacy.blocked'), findsOneWidget);
      await user('press-back');
      await pumpUntilGone(tester, key('privacy.blocked'));
      expect(key('me.privacy'), findsOneWidget);
      // There is nothing to go back to in the app. The user finds it again as
      // it was.
      await user('leave-by-back');
      expect(key('me.privacy'), findsOneWidget);
    }
    await tester.pumpWidget(const SizedBox());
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

  // The last one: it looks at all that was done until here.
  phoneTest('what is left open', (tester) async {
    await user('look-for-leaks');
  });
}

Matcher _throwsCode(String code) =>
    throwsA(isA<UsirError>().having((e) => e.code, 'code', code));
