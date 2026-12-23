// SPDX-License-Identifier: AGPL-3.0-only

import 'package:flutter/foundation.dart';

/// Logs uncaught errors by their type and the place in the code only. Their
/// texts can quote what the user wrote or received, and nothing of that may
/// get into the log of the phone. For release builds; while developing, the
/// texts are what helps.
void logErrorsWithoutTheirTexts() {
  void log(Object error, StackTrace? stack) {
    debugPrint('uncaught ${error.runtimeType}');
    debugPrintStack(stackTrace: stack, maxFrames: 30);
  }

  FlutterError.onError = (details) => log(details.exception, details.stack);
  PlatformDispatcher.instance.onError = (error, stack) {
    log(error, stack);
    return true;
  };
}
