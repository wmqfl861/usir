// SPDX-License-Identifier: AGPL-3.0-only

// Loads the core library packaged with the app.

import 'dart:io';

import 'package:flutter_rust_bridge/flutter_rust_bridge_for_generated.dart';

import 'generated/frb_generated.dart';

/// Where the core library is on iOS. cargokit builds a static library and
/// the pod UsirCore (app/rust_builder/ios/) links all of it into its own
/// framework, which the notification extension uses too. So the functions
/// are in `UsirCore.framework`, not in the `usir_ffi.framework` the bindings
/// would look for.
const iosFramework = 'UsirCore.framework/UsirCore';

/// Loads the core library of the app package, unless that is done already. On
/// Android the bindings find `libusir_ffi.so` in the package by themselves.
Future<void> loadCoreLibrary() async {
  if (RustLib.instance.initialized) return;
  await RustLib.init(
    externalLibrary: Platform.isIOS ? ExternalLibrary.open(iosFramework) : null,
  );
}
