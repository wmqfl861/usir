// SPDX-License-Identifier: AGPL-3.0-only

import '../generated/api/backup.dart';
import 'mock_support.dart';

/// The mock of [BackupApi], on fake data in memory. WP4 adds a fake here
/// for every function it gives the Rust object.
class MockBackupApi with MockOpaque implements BackupApi {}
