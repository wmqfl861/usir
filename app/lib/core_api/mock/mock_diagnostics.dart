// SPDX-License-Identifier: AGPL-3.0-only

import '../generated/api/diagnostics.dart';
import 'mock_support.dart';

/// The mock of [DiagnosticsApi], on fake data in memory. WP3 adds a fake here
/// for every function it gives the Rust object.
class MockDiagnosticsApi with MockOpaque implements DiagnosticsApi {}
