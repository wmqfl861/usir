// SPDX-License-Identifier: AGPL-3.0-only

import 'dart:async';

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/app.dart';
import '../../core_api/generated/api/directory.dart';
import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/core_scope.dart';

/// The name of an interest in the language of the app. The names come from
/// the directory, which has them at least in Chinese and in English.
String categoryName(BuildContext context, DirectoryCategory category) {
  String? name(String language) => category.names
      .where((n) => n.lang == language || n.lang.startsWith('$language-'))
      .firstOrNull
      ?.name;
  return name(Localizations.localeOf(context).languageCode) ??
      name('en') ??
      category.names.firstOrNull?.name ??
      category.key;
}

/// Builds on the interests that the directory knows, and on null while the
/// app does not have them. It asks for them whenever the phone gets
/// connected, until there is an answer; without one the user can still
/// search.
class CategoriesValue extends StatefulWidget {
  const CategoriesValue({super.key, this.known, required this.builder});

  /// The interests, when another page has asked already.
  final List<DirectoryCategory>? known;

  /// Builds on them.
  final Widget Function(
    BuildContext context,
    List<DirectoryCategory>? categories,
  )
  builder;

  @override
  State<CategoriesValue> createState() => _CategoriesValueState();
}

class _CategoriesValueState extends State<CategoriesValue> {
  late List<DirectoryCategory>? _categories = widget.known;
  StreamSubscription<Connection>? _connection;
  bool _asking = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_connection != null || _categories != null) return;
    final core = CoreScope.of(context);
    _connection = core.connection().listen((connection) {
      if (connection == Connection.connected) _ask(core.directory());
    });
  }

  @override
  void dispose() {
    _connection?.cancel();
    super.dispose();
  }

  Future<void> _ask(DirectoryApi directory) async {
    if (_asking || _categories != null) return;
    _asking = true;
    try {
      final categories = await directory.categories();
      if (mounted) setState(() => _categories = categories);
    } on UsirError {
      // Without them there is one way less to look for communities.
    } finally {
      _asking = false;
    }
  }

  @override
  Widget build(BuildContext context) => widget.builder(context, _categories);
}

/// One of several things to choose from, on a line with the others. The
/// chosen one keeps in view: the line may be longer than the phone is wide.
class DirectoryChip extends StatefulWidget {
  const DirectoryChip({
    super.key,
    required this.label,
    this.selected,
    required this.onTap,
  });

  /// What it is called.
  final String label;

  /// Whether it is the one chosen; null where tapping it leads elsewhere.
  final bool? selected;

  /// Chooses it; without it nothing can be chosen now.
  final VoidCallback? onTap;

  @override
  State<DirectoryChip> createState() => _DirectoryChipState();
}

class _DirectoryChipState extends State<DirectoryChip> {
  bool get _chosen => widget.selected ?? false;

  @override
  void initState() {
    super.initState();
    if (_chosen) _show(Duration.zero);
  }

  @override
  void didUpdateWidget(DirectoryChip oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (_chosen && oldWidget.selected != widget.selected) {
      _show(const Duration(milliseconds: 200));
    }
  }

  void _show(Duration duration) {
    // Where the chip is, is known only once the page has been laid out.
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      final line = Scrollable.maybeOf(context, axis: Axis.horizontal);
      final chip = context.findRenderObject();
      if (line == null || chip == null) return;
      line.position.ensureVisible(chip, alignment: 0.5, duration: duration);
    });
  }

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    final chosen = _chosen;
    final style = Theme.of(context).textTheme.bodyMedium!
        .copyWith(color: chosen ? colors.accent : colors.text);
    final side = BorderSide(color: chosen ? colors.accent : colors.line);
    return switch (widget.selected) {
      null => ActionChip(
        label: Text(widget.label),
        labelStyle: style,
        backgroundColor: colors.surface,
        side: side,
        shape: const StadiumBorder(),
        onPressed: widget.onTap,
      ),
      final selected => ChoiceChip(
        label: Text(widget.label),
        labelStyle: style,
        backgroundColor: colors.surface,
        selectedColor: colors.infoPanel,
        side: side,
        shape: const StadiumBorder(),
        showCheckmark: false,
        selected: selected,
        onSelected: switch (widget.onTap) {
          null => null,
          final onTap => (_) => onTap(),
        },
      ),
    };
  }
}

/// A tag that can be taken away again, on a line with [DirectoryChip]s or
/// with others.
class TagChip extends StatelessWidget {
  const TagChip({
    super.key,
    required this.label,
    required this.offLabel,
    required this.onOff,
  });

  /// What it is.
  final String label;

  /// What taking it away means.
  final String offLabel;

  /// Takes it away; without it nothing can be changed now.
  final VoidCallback? onOff;

  @override
  Widget build(BuildContext context) {
    final colors = UsirColors.of(context);
    return InputChip(
      label: Text(label),
      labelStyle: Theme.of(context).textTheme.bodyMedium!
          .copyWith(color: colors.accent),
      backgroundColor: colors.infoPanel,
      side: BorderSide(color: colors.accent),
      shape: const StadiumBorder(),
      deleteIconColor: colors.accent,
      deleteButtonTooltipMessage: offLabel,
      isEnabled: onOff != null,
      // The cross is small, so the whole chip does it.
      onPressed: onOff,
      // The room for the cross stays.
      onDeleted: onOff ?? () {},
    );
  }
}

/// [DirectoryChip]s on one line, which scrolls sideways.
class ChipLine extends StatelessWidget {
  const ChipLine({super.key, required this.children});

  /// The chips.
  final List<Widget> children;

  @override
  Widget build(BuildContext context) => SingleChildScrollView(
    scrollDirection: Axis.horizontal,
    padding: const EdgeInsets.symmetric(horizontal: Gaps.l),
    child: Row(spacing: Gaps.s, children: children),
  );
}
