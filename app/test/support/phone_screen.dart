// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

/// Gives the app the screen of the smallest phone, whose lower part the
/// keyboard takes away while the user types. A page builds only what is near
/// the part that is left, so a scenario that gets by here does on the
/// emulators too.
void usePhoneScreen(WidgetTester tester) {
  tester.view
    ..devicePixelRatio = 1
    ..physicalSize = const Size(320, 568);
  addTearDown(tester.view.reset);

  void keyboard({required bool isUp}) => scheduleMicrotask(
    () => tester.view.viewInsets = FakeViewPadding(bottom: isUp ? 250 : 0),
  );
  final messenger = tester.binding.defaultBinaryMessenger;
  addTearDown(() => messenger.allMessagesHandler = null);
  messenger.allMessagesHandler = (channel, handler, message) {
    if (channel == SystemChannels.textInput.name) {
      switch (SystemChannels.textInput.codec.decodeMethodCall(message).method) {
        case 'TextInput.show':
          keyboard(isUp: true);
        case 'TextInput.hide' || 'TextInput.clearClient':
          keyboard(isUp: false);
      }
    }
    return handler == null
        ? messenger.delegate.send(channel, message)
        : handler(message);
  };
}
