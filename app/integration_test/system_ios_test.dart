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
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/main.dart' show openCore;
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
  // databases. The simulator suspends it too, but does not end it for that.
  phoneTest('the core library rests before the system suspends the app', (
    tester,
  ) async {
    await openCore();

    /// How long the app goes on once nobody sees it any more.
    Future<Duration?> stayAway() async {
      DateTime? left;
      Duration? wentOn;
      final lifecycle = AppLifecycleListener(
        onPause: () => left ??= DateTime.now(),
      );
      var last = DateTime.now();
      final timer = Timer.periodic(const Duration(milliseconds: 200), (_) {
        final now = DateTime.now();
        if (left case final left?
            when now.difference(last) > const Duration(seconds: 5)) {
          wentOn ??= last.difference(left);
        }
        last = now;
      });
      await outside('stay-away');
      timer.cancel();
      lifecycle.dispose();
      return wentOn;
    }

    // The core library rests after 15 seconds, which can begin a little before
    // the app hears that nobody sees it. Without BackgroundChannel.swift it is
    // about two seconds. When nobody says that the app is done, the system
    // waits for about 30.
    bool isRight(Duration? time) =>
        time != null &&
        time >= const Duration(seconds: 14) &&
        time <= const Duration(seconds: 22);
    // Just after the simulator has started, the computer can be too busy for
    // the app to do anything in time.
    final wentOn = <Duration?>[];
    while (wentOn.length < 3 && !wentOn.any(isRight)) {
      wentOn.add(await stayAway());
    }
    debugPrint('went on for $wentOn');
    expect(isRight(wentOn.last), isTrue, reason: '$wentOn');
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
