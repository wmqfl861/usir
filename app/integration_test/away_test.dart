// SPDX-License-Identifier: AGPL-3.0-only

// The user puts the app away, somebody writes meanwhile, and the user comes
// back; then the phone goes to another network: on the real core library and a
// real server, one of the development environment. An iPhone stops an app that
// is away after some seconds and closes its connections. It leaves them open
// when the address is gone from which they go.
//
// tests/e2e/wp9/ios_server.sh runs it. It waits for the lines that this test
// prints,
//
//   USIR_STEP <number> <stay-away or change-network>
//
// and puts a file called usir-step-<number> into the app's directory for
// temporary files once the app is back, or the address is gone.

import 'dart:io';

import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:integration_test/integration_test.dart';
import 'package:usir_app/core_api/generated/api/app.dart' show NetworkKind;
import 'package:usir_app/main.dart' show openCore;

import '../test/scenarios/communities.dart';
import '../test/scenarios/email_sign_up.dart';
import '../test/scenarios/messages.dart';
import '../test/support/clipboard.dart';
import '../test/support/dev_server.dart';

void main() {
  IntegrationTestWidgetsFlutterBinding.ensureInitialized();

  testWidgets('what somebody writes is there soon after the app is back, and '
      'soon after the phone is in another network', (tester) async {
    final address = 'away${DateTime.now().millisecondsSinceEpoch}@example.org';
    final core = (await tester.runAsync(openCore))!;
    await emailSignUp(
      tester,
      core,
      server: devServer,
      address: address,
      code: () => codeFromMail(address),
    );
    const name = '周末拼车';
    final community = (await tester.runAsync(() => othersCommunity(name)))!;
    watchClipboard(tester, text: community.link);
    await joinByLink(tester, name: name, asksFirst: false);
    await tester.runAsync(() => community.write('第零条'));
    await findMessage(tester, '第零条');

    for (final number in ['一', '二', '三']) {
      final text = '第$number条';
      await tester.runAsync(
        () => community.write(text, after: const Duration(seconds: 30)),
      );
      final stopped = (await tester.runAsync(() => _outside('stay-away')))!;
      final back = Stopwatch()..start();
      await findMessage(tester, text);
      final read = back.elapsedMilliseconds;
      await writeMessage(tester, '收到$text');
      await findMarks(tester, '收到$text', ['已发出']);
      debugPrint(
        'USIR_AWAY stopped for ${stopped.inSeconds} s; back: '
        'read after $read ms, answered after ${back.elapsedMilliseconds} ms',
      );
    }

    // Somebody who waits for a connection that is dead waits for 15 to 25
    // seconds, and that every time. A busy computer is slow once in a while.
    const soon = Duration(seconds: 12);
    var took = const Duration(minutes: 1);
    for (var time = 1; time <= 3 && took >= soon; time++) {
      await tester.runAsync(() => _outside('change-network'));
      core.setNetwork(network: NetworkKind.none);
      // The simulator does not tell the app of changes, only how it is when
      // somebody begins to listen. What it says goes to the app's own listener.
      const native = MethodChannel('org.usir.app/network');
      await tester.runAsync(() => native.invokeMethod<void>('listen'));
      final moved = Stopwatch()..start();
      final text = '换了$time次网络';
      await tester.runAsync(() => community.write(text));
      await findMessage(tester, text);
      final read = moved.elapsedMilliseconds;
      await writeMessage(tester, '收到$text');
      await findMarks(tester, '收到$text', ['已发出']);
      took = moved.elapsed;
      debugPrint(
        'USIR_AWAY in another network: read after $read ms, answered after '
        '${took.inMilliseconds} ms',
      );
    }
    expect(took, lessThan(soon));
  }, timeout: const Timeout(Duration(minutes: 15)));
}

int _steps = 0;

/// Has the script do [what]. Gives for how long the system has stopped the app
/// meanwhile.
Future<Duration> _outside(String what) async {
  final done = File('${Directory.systemTemp.path}/usir-step-${++_steps}');
  debugPrint('USIR_STEP $_steps $what');
  var last = DateTime.now();
  var longest = Duration.zero;
  while (!done.existsSync()) {
    await Future<void>.delayed(const Duration(milliseconds: 200));
    final now = DateTime.now();
    if (now.difference(last) > longest) longest = now.difference(last);
    last = now;
  }
  done.deleteSync();
  return longest;
}
