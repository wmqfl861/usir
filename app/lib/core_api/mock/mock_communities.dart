// SPDX-License-Identifier: AGPL-3.0-only

import '../generated/api/communities.dart';
import '../generated/api/community.dart';
import 'mock_community.dart';
import 'mock_support.dart';

/// The mock of [CommunitiesApi], on fake data in memory. WP6 adds a fake
/// here for every function it gives the Rust object.
class MockCommunitiesApi with MockOpaque implements CommunitiesApi {
  /// The communities opened so far.
  final Map<String, MockCommunity> communities = {};

  @override
  Future<Community> openCommunity({required String communityId}) async =>
      communities.putIfAbsent(communityId, () => MockCommunity(communityId));
}
