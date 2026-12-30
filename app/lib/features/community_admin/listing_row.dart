// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/community.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';
import '../../shell/navigation.dart';
import '../communities/community_value.dart';
import 'l10n/community_admin_localizations.dart';
import 'listing_page.dart';

/// The way to the [ListingPage] of [community], which belongs to the user,
/// with whether the community is in the public directory.
///
/// The directory may refuse a community that its owner has listed, also long
/// after it took it, and nobody tells the owner: this asks when it appears,
/// so that they find out without opening the page.
class ListingRow extends StatefulWidget {
  const ListingRow({super.key, required this.community});

  /// The community.
  final CommunityView community;

  @override
  State<ListingRow> createState() => _ListingRowState();
}

class _ListingRowState extends State<ListingRow> {
  bool _isRefused = false;
  bool _hasAsked = false;

  bool get _isListed => widget.community.settings?.listing?.listed ?? false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_hasAsked) return;
    _hasAsked = true;
    unawaited(_ask());
  }

  Future<void> _ask() async {
    if (!_isListed) return;
    try {
      final status = await withCommunity(
        CoreScope.of(context),
        widget.community.communityId,
        (community) => community.listingStatus(),
      );
      if (!mounted) return;
      setState(() => _isRefused = status.state is ListingState_Refused);
    } on UsirError {
      // The page says why, and asks again.
    }
  }

  Future<void> _onTap() async {
    await openPage<bool>(context, ListingPage(community: widget.community));
    if (mounted) await _ask();
  }

  @override
  Widget build(BuildContext context) {
    final texts = CommunityAdminLocalizations.of(context);
    return SectionRow(
      title: texts.adminListing,
      value: switch (_isListed) {
        false => texts.adminListingOff,
        true when _isRefused => texts.adminListingRefused,
        true => texts.adminListingOn,
      },
      onTap: _onTap,
    );
  }
}
