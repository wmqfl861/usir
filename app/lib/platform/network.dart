// SPDX-License-Identifier: AGPL-3.0-only

// Which network the phone uses. The native halves are NetworkChannel.kt and
// NetworkChannel.swift.

import 'package:flutter/services.dart';

import '../core_api/generated/api/app.dart';

const _channel = EventChannel('org.usir.app/network');

/// The network that the phone uses, and then every change. Between two of the
/// same kind it says [NetworkKind.none], so that the core library connects
/// anew. Whoever listens has to be the only one.
Stream<NetworkKind> phoneNetwork() => _channel.receiveBroadcastStream().map(
  (kind) => NetworkKind.values.byName(kind as String),
);
