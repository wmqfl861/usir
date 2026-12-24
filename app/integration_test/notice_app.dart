// SPDX-License-Identifier: AGPL-3.0-only

// An app that does nothing but notices, for tests/e2e/wp9/ios_notice.sh: the
// app's own PhonePush, with an account on the mock core library. It writes
// down what it hears, one line each, in the file heard.txt in the app's
// directory for temporary files. Every message that it hears of is one more
// that the user has not read, and there is one in !unread:usir.test, until they
// open !away:usir.test.

import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:usir_app/core_api/generated/api/app.dart';
import 'package:usir_app/core_api/mock/mock_push.dart';
import 'package:usir_app/core_api/mock/mock_usir_app.dart';
import 'package:usir_app/platform/push.dart';

final _heard = File('${Directory.systemTemp.path}/heard.txt');

void _note(String what) =>
    _heard.writeAsStringSync('$what\n', mode: FileMode.append, flush: true);

/// Writes down the rooms of the notices that are still there, after the time
/// that it may take to remove some.
Future<void> _noteNotices() async {
  await Future<void>.delayed(const Duration(seconds: 3));
  const system = MethodChannel('org.usir.app/push');
  final shown = await system.invokeMapMethod<String, String>('shown');
  _note('notices ${shown!.values.toList()}');
}

void main() {
  WidgetsFlutterBinding.ensureInitialized();
  final core = MockUsirApp(
    session: const SessionState(
      phase: SessionPhase.signedIn,
      userId: '@user:usir.test',
    ),
    push: _Push(),
  );
  core.pushApi.onScreen.add('!seen:usir.test');
  core.pushApi.unreadRooms.add('!unread:usir.test');
  final push = PhonePush(core);
  push.tapped.listen((room) async {
    _note('tapped $room');
    if (room != '!away:usir.test') return;
    await _noteNotices();
    core.pushApi.unreadRooms.clear();
    core.pushApi.unread.value = 0;
    await _noteNotices();
  });
  push.problem.addListener(() => _note('problem ${push.problem.value?.name}'));
  core.pushApi.state().listen((state) => _note('way ${state.way}'));
  runApp(const ColoredBox(color: Color(0xFF2E7D32)));
}

class _Push extends MockPushApi {
  @override
  Future<bool> received({required String roomId, required String eventId}) {
    _note('signal $roomId');
    if (!onScreen.contains(roomId)) unread.value++;
    return super.received(roomId: roomId, eventId: eventId);
  }
}
