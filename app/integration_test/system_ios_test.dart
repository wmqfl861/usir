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

import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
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

  phoneTest('voice messages', (tester) async {
    expect(await system.askForMicrophone(), MicrophoneAccess.allowed);
    await recordAndPlay(system);

    final path = await system.newFile();
    await recordUntil(system, path, () => outside('leave-app'));
    final player = system.openVoice(File(path).readAsBytesSync());
    await until(player.state, (state) => state == VoicePlayerState.ended);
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
