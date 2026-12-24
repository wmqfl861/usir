// SPDX-License-Identifier: AGPL-3.0-only

import 'package:material_ui/material_ui.dart';

import '../../core_api/generated/api/error.dart';
import '../../design/design.dart';
import '../../shell/user_action.dart';
import '../common/common.dart';

/// A switch in a [Section] for something that the core library keeps. It
/// moves at once; when the change does not go through it moves back and says
/// why.
class SettingSwitch extends StatelessWidget {
  const SettingSwitch({
    super.key,
    this.leading,
    required this.title,
    this.subtitle,
    required this.value,
    this.mayChange,
    required this.onChange,
    this.describe,
  });

  /// An icon before the title.
  final Widget? leading;

  /// What it turns on.
  final String title;

  /// What that means.
  final String? subtitle;

  /// Whether it is on, as the core library has it.
  final bool value;

  /// Asks the user before the switch moves; false leaves it as it is.
  final Future<bool> Function(bool value)? mayChange;

  /// Tells the core library; without it the switch cannot be changed now.
  final Future<void> Function(bool value)? onChange;

  /// What to say about an error, when the page knows better than
  /// [errorText].
  final String Function(BuildContext context, UsirError error)? describe;

  @override
  Widget build(BuildContext context) => _Setting(
    value: value,
    mayChange: mayChange,
    onChange: onChange,
    describe: describe,
    builder: (context, value, onChanged, error) => Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        SwitchRow(
          leading: leading,
          title: title,
          subtitle: subtitle,
          value: value,
          onChanged: onChanged,
        ),
        ?error,
      ],
    ),
  );
}

/// One of several values for something that the core library keeps, each on
/// its own row; otherwise like [SettingSwitch].
class SettingChoices<T> extends StatelessWidget {
  const SettingChoices({
    super.key,
    this.title,
    this.footer,
    required this.choices,
    required this.value,
    required this.onChange,
  });

  /// What the choice is about.
  final String? title;

  /// An explanation below the rows.
  final String? footer;

  /// The values.
  final List<SettingChoice<T>> choices;

  /// The current one, as the core library has it.
  final T value;

  /// Tells the core library; without it the choice cannot be changed now.
  final Future<void> Function(T value)? onChange;

  @override
  Widget build(BuildContext context) => _Setting(
    value: value,
    onChange: onChange,
    builder: (context, value, onChanged, error) => Section(
      title: title,
      footer: footer,
      children: [
        for (final choice in choices)
          ChoiceRow(
            key: choice.key,
            title: choice.title,
            subtitle: choice.subtitle,
            selected: choice.value == value,
            onTap: onChanged == null || !choice.isPossible
                ? null
                : () => onChanged(choice.value),
          ),
        ?error,
      ],
    ),
  );
}

/// One of the values of [SettingChoices].
class SettingChoice<T> {
  const SettingChoice({
    required this.key,
    required this.value,
    required this.title,
    this.subtitle,
    this.isPossible = true,
  });

  /// The key of its row, for tests.
  final Key key;

  final T value;

  /// What it is called.
  final String title;

  /// What it means, or why it is not possible.
  final String? subtitle;

  /// Whether the user can choose it on this phone.
  final bool isPossible;
}

/// Builds on the value that the user wants while the core library takes it,
/// and on the one that the core library has otherwise.
class _Setting<T> extends StatefulWidget {
  const _Setting({
    required this.value,
    this.mayChange,
    required this.onChange,
    this.describe,
    required this.builder,
  });

  final T value;
  final Future<bool> Function(T value)? mayChange;
  final Future<void> Function(T value)? onChange;
  final String Function(BuildContext context, UsirError error)? describe;

  /// Gets what takes a new value, unless none can be taken now, and what is
  /// wrong with the last one.
  final Widget Function(
    BuildContext context,
    T value,
    ValueChanged<T>? onChanged,
    Widget? error,
  )
  builder;

  @override
  State<_Setting<T>> createState() => _SettingState<T>();
}

class _SettingState<T> extends State<_Setting<T>> {
  final _change = UserAction();

  /// What the user chose, until the core library has it or has refused it.
  (T,)? _wanted;

  @override
  void didUpdateWidget(_Setting<T> oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (_wanted == (widget.value,)) _wanted = null;
  }

  @override
  void dispose() {
    _change.dispose();
    super.dispose();
  }

  Future<void> _set(T value) async {
    if (_change.running || value == (_wanted?.$1 ?? widget.value)) return;
    final may = await widget.mayChange?.call(value) ?? true;
    if (!may || !mounted) return;
    setState(() => _wanted = (value,));
    final changed = await _change.run(() => widget.onChange!(value));
    // Otherwise the stream of the settings brings the new value, a moment
    // before this or after it.
    if (!changed && mounted) setState(() => _wanted = null);
  }

  @override
  Widget build(BuildContext context) => ListenableBuilder(
    listenable: _change,
    builder: (context, _) => widget.builder(
      context,
      switch (_wanted) {
        (final wanted,) => wanted,
        null => widget.value,
      },
      widget.onChange == null ? null : _set,
      switch (_change.error) {
        null => null,
        final error => Padding(
          padding: const EdgeInsets.fromLTRB(Gaps.l, 0, Gaps.l, Gaps.m),
          child: ErrorNotice(
            error: error,
            text: widget.describe?.call(context, error),
          ),
        ),
      },
    ),
  );
}
