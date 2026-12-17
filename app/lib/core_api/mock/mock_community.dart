// SPDX-License-Identifier: AGPL-3.0-only

import '../generated/api/community.dart';
import 'mock_support.dart';

/// The mock of [Community], on fake data in memory. WP6 adds a fake here
/// for every function it gives the Rust object.
class MockCommunity with MockOpaque implements Community {
  MockCommunity(this.id);

  /// The community.
  final String id;
}
