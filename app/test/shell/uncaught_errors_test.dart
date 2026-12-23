// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:usir_app/shell/uncaught_errors.dart';

void main() {
  test('the log has the type of an error and not its text', () {
    final onFlutterError = FlutterError.onError;
    final onError = PlatformDispatcher.instance.onError;
    final print = debugPrint;
    final log = StringBuffer();
    debugPrint = (message, {wrapWidth}) => log.writeln(message);
    addTearDown(() {
      FlutterError.onError = onFlutterError;
      PlatformDispatcher.instance.onError = onError;
      debugPrint = print;
    });

    logErrorsWithoutTheirTexts();
    const error = FormatException('bad', 'meet me at seven');
    FlutterError.onError!(
      FlutterErrorDetails(exception: error, stack: StackTrace.current),
    );
    expect(
      PlatformDispatcher.instance.onError!(error, StackTrace.current),
      isTrue,
    );

    expect('uncaught FormatException'.allMatches('$log'), hasLength(2));
    // Where it happened is in the code, not in what the user wrote.
    expect('$log', contains('uncaught_errors_test.dart'));
    expect('$log', isNot(contains('seven')));
  });
}
