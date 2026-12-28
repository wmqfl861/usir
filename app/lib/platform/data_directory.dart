// SPDX-License-Identifier: AGPL-3.0-only

// Where the core library keeps its data on Android and iOS.

import 'package:flutter/services.dart';

const _channel = MethodChannel('org.usir.core');

/// The directory of the core library's data, which exists on return.
///
/// The native side chooses it (the plugin in app/rust_builder/ on Android,
/// app/ios/Runner/CoreChannel.swift on iOS), because native code that uses the
/// library without Flutter, such as the notification extension, needs the same
/// one. The phone's own backups leave it out.
Future<String> coreDataDirectory() async =>
    (await _channel.invokeMethod<String>('dataDirectory'))!;
