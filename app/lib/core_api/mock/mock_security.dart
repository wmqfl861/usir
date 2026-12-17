// SPDX-License-Identifier: AGPL-3.0-only

import '../generated/api/security.dart';
import 'mock_support.dart';

/// The mock of [SecurityApi], on fake data in memory. WP4 adds a fake here
/// for every function it gives the Rust object.
class MockSecurityApi with MockOpaque implements SecurityApi {}
