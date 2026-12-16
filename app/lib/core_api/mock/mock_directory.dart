// SPDX-License-Identifier: AGPL-3.0-only

import '../generated/api/directory.dart';
import 'mock_support.dart';

/// The mock of [DirectoryApi], on fake data in memory. WP6 adds a fake here
/// for every function it gives the Rust object.
class MockDirectoryApi with MockOpaque implements DirectoryApi {}
