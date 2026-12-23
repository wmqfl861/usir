// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/settings.dart';
import '../../design/design.dart';
import '../../shell/core_picture.dart';

/// The picture of the user's own account.
class OwnAvatar extends StatelessWidget {
  const OwnAvatar({super.key, required this.profile, required this.size});

  /// The account.
  final OwnProfile profile;

  /// Its width and height.
  final double size;

  @override
  Widget build(BuildContext context) => Avatar(
    id: profile.userId,
    name: profile.name,
    image: CorePicture.maybe(context, profile.avatar, width: size),
    size: size,
  );
}
