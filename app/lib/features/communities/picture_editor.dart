// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:typed_data';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/system_services.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';
import '../conversation/message_texts.dart';
import '../pictures/square_picture.dart';
import 'l10n/communities_localizations.dart';

/// The picture of a community, or of the user in one, with a button for
/// another one, and for none where there is one. What the user chooses there
/// is done at once.
class PictureEditor extends StatefulWidget {
  const PictureEditor({
    super.key,
    required this.kind,
    required this.avatar,
    this.text,
    required this.hasPicture,
    required this.locked,
    required this.onChange,
    required this.describe,
    required this.changed,
    required this.removed,
  });

  /// Whose picture it is.
  final AvatarKind kind;

  /// What shows now, [ProfileHeader.avatarSize] wide.
  final Widget avatar;

  /// What there is to know about it.
  final String? text;

  /// Whether there is a picture that the user can take away.
  final bool hasPicture;

  /// Whether nothing can be changed now.
  final bool locked;

  /// Has the core library show the picture in this file, or none for `null`.
  final Future<void> Function(String? path) onChange;

  /// Why that did not work, where it has nothing to do with the file.
  final DescribeError describe;

  /// What to say for a moment once there is another picture.
  final String changed;

  /// What to say for a moment once there is none.
  final String removed;

  @override
  State<PictureEditor> createState() => _PictureEditorState();
}

enum _Wish { choose, remove }

class _PictureEditorState extends State<PictureEditor> {
  /// Taking the picture away, and what the user did not wait for on the page
  /// on which they cut another one.
  final _change = UserAction();

  @override
  void dispose() {
    _change.dispose();
    super.dispose();
  }

  Future<void> _onTap() async {
    _change.clear();
    final texts = CommunitiesLocalizations.of(context);
    final wish = widget.hasPicture
        ? await choose(
            context,
            choices: [
              Choice(
                value: _Wish.choose,
                label: texts.communitiesPictureNew,
                icon: Icons.photo_outlined,
              ),
              Choice(
                value: _Wish.remove,
                label: texts.communitiesPictureRemove,
                icon: Icons.delete_outline,
                danger: true,
              ),
            ],
          )
        : _Wish.choose;
    if (!mounted) return;
    final changed = switch (wish) {
      _Wish.choose => await _choose(),
      _Wish.remove => await _change.run(() => widget.onChange(null)),
      null => false,
    };
    if (!changed || !mounted) return;
    toast(context, wish == _Wish.choose ? widget.changed : widget.removed);
  }

  /// Has the user choose and cut a picture. True once it shows.
  Future<bool> _choose() async {
    final system = SystemScope.of(context);
    final PictureEditor(:onChange) = widget;
    var changed = false;
    Future<void>? underWay;

    Future<void> use(Uint8List file) async {
      final path = await system.writeFile(file);
      try {
        await onChange(path);
        changed = true;
      } finally {
        await system.deleteFile(path);
      }
    }

    await chooseSquarePicture(
      context,
      kind: widget.kind,
      onUse: (file) async {
        final using = underWay = use(file);
        try {
          await using;
        } finally {
          underWay = null;
        }
      },
      describe: _describe,
    );
    // They can leave that page while the picture is on its way. What becomes
    // of it shows here then.
    if (underWay case final using? when mounted) {
      await _change.run(() => using);
    }
    return changed;
  }

  static const _unsupported = 'USIR_COMMUNITY_PICTURE_UNSUPPORTED';

  String _describe(BuildContext context, UsirError error) =>
      error.code == _unsupported
      ? CommunitiesLocalizations.of(context).communitiesPictureUnsupported
      : fileErrorText(context, error, otherwise: widget.describe);

  @override
  Widget build(BuildContext context) {
    final texts = CommunitiesLocalizations.of(context);
    return ListenableBuilder(
      listenable: _change,
      builder: (context, _) => Column(
        spacing: Gaps.s,
        children: [
          widget.avatar,
          UsirButton(
            key: const Key('picture.change'),
            label: widget.hasPicture
                ? texts.communitiesPictureChange
                : texts.communitiesPictureSet,
            rank: ButtonRank.plain,
            expand: false,
            busy: _change.running,
            onPressed: widget.locked ? null : _onTap,
          ),
          if (_change.error case final error?)
            ErrorNotice(error: error, text: _describe(context, error)),
          if (widget.text case final text?)
            Text(
              text,
              textAlign: TextAlign.center,
              style: Theme.of(context).textTheme.bodyMedium!
                  .copyWith(color: UsirColors.of(context).muted),
            ),
        ],
      ),
    );
  }
}
