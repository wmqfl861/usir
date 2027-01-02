// SPDX-License-Identifier: AGPL-3.0-only

// What the phone does for the app's pages, on an iOS simulator: as much of
// it as goes without a user who taps on what the system shows. The rest is in
// system_test.dart, on Android.
//
// tests/e2e/wp9/ios_system.sh runs it. It waits for the lines that this test
// prints,
//
//   USIR_STEP <number> <what happens>
//
// and puts a file called usir-step-<number> into the app's directory for
// temporary files once it has.

import 'dart:async';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart' show NetworkKind;
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/main.dart' show openCore;
import 'package:usir_app/platform/background.dart';
import 'package:usir_app/platform/network.dart';
import 'package:usir_app/platform/phone_services.dart';
import 'package:usir_app/platform/push.dart';
import 'package:usir_app/shell/voice.dart';

import 'system.dart';

void main() {
  final binding = IntegrationTestWidgetsFlutterBinding.ensureInitialized()
    ..framePolicy = LiveTestWidgetsFlutterBindingFramePolicy.fullyLive;

  final system = PhoneServices();
  var steps = 0;

  bool isInFront() => binding.lifecycleState == AppLifecycleState.resumed;

  /// Has the script do [what].
  Future<void> outside(String what) async {
    final done = File('${Directory.systemTemp.path}/usir-step-${++steps}');
    debugPrint('USIR_STEP $steps $what');
    while (!done.existsSync()) {
      await wait(200);
    }
    done.deleteSync();
  }

  phoneTest('a link that opens the app', (tester) async {
    final link = system.openedLinks.first;
    await outside('open-link');
    expect(await link, 'usir://u#%E4%B8%80');
  });

  // Before the voice messages: the simulator suspends no app any more that has
  // used the sound, also when that has given it back.
  //
  // The system ends an app that it suspends while that writes into its
  // databases, and one that has not said after half a minute that it is done.
  // The simulator does only the latter.
  phoneTest('the core library rests before the system suspends the app', (
    tester,
  ) async {
    final core = await openCore();
    addTearDown(() => restBeforeSuspension(core));

    /// Whether the user's stay in another app has gone as it should; null when
    /// it does not tell. When [isSlow], the app does nothing until the system
    /// says that the time is nearly up.
    Future<bool?> stayAway({required bool isSlow}) async {
      final away = Stopwatch();
      Duration? rested;
      Duration? hurried;
      // How long the app got no time at all, from when it left the screen until
      // the system had nothing more to wait for.
      var looked = Duration.zero;
      var stood = Duration.zero;
      void look() {
        if (rested != null && hurried != null) return;
        final now = away.elapsed;
        if (now - looked > stood) stood = now - looked;
        looked = now;
      }

      Future<void> rest(Future<void> Function() rests) async {
        core.setForeground(foreground: false);
        await rests();
        look();
        if (!isInFront()) rested ??= away.elapsed;
      }

      final app = MockUsirApp();
      app.rest = () {
        away.start();
        return isSlow ? Completer<void>().future : rest(core.restInBackground);
      };
      app.restNow = () {
        look();
        hurried ??= away.elapsed;
        return rest(core.restAtOnce);
      };
      restBeforeSuspension(app);
      final looks = Timer.periodic(
        const Duration(milliseconds: 200),
        (_) => look(),
      );
      await outside('stay-away');
      look();
      looks.cancel();
      core.setForeground(foreground: true);
      app.dispose();
      debugPrint(
        'slow: $isSlow, rested after $rested, hurried after $hurried, '
        'stood still for $stood',
      );
      return switch ((rested, hurried)) {
        // The system has heard that the app is done, or it would hurry.
        (final rested?, null) =>
          !isSlow && rested >= const Duration(seconds: 14),
        (final rested?, final hurried?)
            when isSlow && rested - hurried < const Duration(seconds: 3) =>
          true,
        // Back before the system had said anything.
        (null, null) => null,
        // The computer can be too busy for the app to do anything in time.
        _ => stood > const Duration(seconds: 2) ? null : false,
      };
    }

    for (final isSlow in [false, true]) {
      bool? isRight;
      for (var stay = 1; stay <= 5 && isRight == null; stay++) {
        isRight = await stayAway(isSlow: isSlow);
      }
      expect(isRight, isTrue, reason: 'slow: $isSlow');
    }
  });

  phoneTest('voice messages', (tester) async {
    expect(await system.askForMicrophone(), MicrophoneAccess.allowed);
    await recordAndPlay(system);

    final path = await system.newFile();
    // A slow machine takes its time to leave the app and to come back.
    final length = await recordUntil(system, path, () => outside('leave-app'));
    final player = system.openVoice(File(path).readAsBytesSync());
    bool isOver(VoicePlayerState state) => state == VoicePlayerState.ended;
    await until(player.state, isOver, longer: length);
    player.close();
  });

  phoneTest('a picture for the photos', (tester) async {
    final path = await system.newFile();
    File(path).writeAsBytesSync(await greenPicture());
    expect(await system.savePicture(path, name: 'U社 test.png'), isTrue);
    await outside('see-photo');
    await system.deleteFile(path);
  });

  phoneTest('the clipboard', (tester) async {
    await system.copySecret('12 words');
    final data = await Clipboard.getData(Clipboard.kTextPlain);
    expect(data?.text, '12 words');
  });

  phoneTest('the network', (tester) async {
    expect(await phoneNetwork().first, isNot(NetworkKind.none));
  });

  // The script has given the computer more addresses, 10.9.8.7 and two in one
  // local network, and takes the first away again, as a phone loses its address
  // when it leaves a network.
  phoneTest('connections from an address that the phone has lost', (
    tester,
  ) async {
    final old = await OwnConnection.between('10.9.8.7', '127.0.0.1');
    final near = await OwnConnection.between('10.9.7.7', '10.9.7.8');
    final own = await OwnConnection.between('127.0.0.1', '127.0.0.1');
    await outside('lose-address');
    expect(old.isOver, isFalse, reason: 'the system has ended it');
    await phoneNetwork().first;
    await old.ends();
    await near.works();
    await own.works();
  });

  phoneTest('the settings of the notices', (tester) async {
    final push = PhonePush(MockUsirApp());
    await push.openSettings();
    // The app is no longer in front. Nobody but the script brings it back.
    for (var i = 0; i < 50 && isInFront(); i++) {
      await wait(200);
    }
    expect(isInFront(), isFalse);
    await outside('leave-app');
    push.dispose();
  });

  // The last one: nobody closes it.
  phoneTest('a file over the app', (tester) async {
    await tester.pumpWidget(const ColoredBox(color: Color(0xff0000ff)));
    final path = await system.newFile();
    File(path).writeAsBytesSync(await greenPicture());
    expect(await system.openFile(path, name: '图 1.png'), isTrue);
    await outside('see-green');
  });
}
