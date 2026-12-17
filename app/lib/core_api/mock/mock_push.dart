// SPDX-License-Identifier: AGPL-3.0-only

import '../generated/api/push.dart';
import 'mock_support.dart';

/// The mock of [PushApi], on fake data in memory. WP9 adds a fake here
/// for every function it gives the Rust object.
class MockPushApi with MockOpaque implements PushApi {}
