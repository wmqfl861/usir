// SPDX-License-Identifier: AGPL-3.0-only

// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint, type=warning, deprecated_member_use, deprecated_member_use_from_same_package
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'community.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$ApplicationListDiff {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ApplicationListDiff);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ApplicationListDiff()';
}


}

/// @nodoc
class $ApplicationListDiffCopyWith<$Res>  {
$ApplicationListDiffCopyWith(ApplicationListDiff _, $Res Function(ApplicationListDiff) __);
}


/// Adds pattern-matching-related methods to [ApplicationListDiff].
extension ApplicationListDiffPatterns on ApplicationListDiff {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( ApplicationListDiff_Reset value)?  reset,TResult Function( ApplicationListDiff_Insert value)?  insert,TResult Function( ApplicationListDiff_Update value)?  update,TResult Function( ApplicationListDiff_Remove value)?  remove,required TResult orElse(),}){
final _that = this;
switch (_that) {
case ApplicationListDiff_Reset() when reset != null:
return reset(_that);case ApplicationListDiff_Insert() when insert != null:
return insert(_that);case ApplicationListDiff_Update() when update != null:
return update(_that);case ApplicationListDiff_Remove() when remove != null:
return remove(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( ApplicationListDiff_Reset value)  reset,required TResult Function( ApplicationListDiff_Insert value)  insert,required TResult Function( ApplicationListDiff_Update value)  update,required TResult Function( ApplicationListDiff_Remove value)  remove,}){
final _that = this;
switch (_that) {
case ApplicationListDiff_Reset():
return reset(_that);case ApplicationListDiff_Insert():
return insert(_that);case ApplicationListDiff_Update():
return update(_that);case ApplicationListDiff_Remove():
return remove(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( ApplicationListDiff_Reset value)?  reset,TResult? Function( ApplicationListDiff_Insert value)?  insert,TResult? Function( ApplicationListDiff_Update value)?  update,TResult? Function( ApplicationListDiff_Remove value)?  remove,}){
final _that = this;
switch (_that) {
case ApplicationListDiff_Reset() when reset != null:
return reset(_that);case ApplicationListDiff_Insert() when insert != null:
return insert(_that);case ApplicationListDiff_Update() when update != null:
return update(_that);case ApplicationListDiff_Remove() when remove != null:
return remove(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( List<JoinApplication> items)?  reset,TResult Function( int index,  JoinApplication item)?  insert,TResult Function( int index,  JoinApplication item)?  update,TResult Function( int index)?  remove,required TResult orElse(),}) {final _that = this;
switch (_that) {
case ApplicationListDiff_Reset() when reset != null:
return reset(_that.items);case ApplicationListDiff_Insert() when insert != null:
return insert(_that.index,_that.item);case ApplicationListDiff_Update() when update != null:
return update(_that.index,_that.item);case ApplicationListDiff_Remove() when remove != null:
return remove(_that.index);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( List<JoinApplication> items)  reset,required TResult Function( int index,  JoinApplication item)  insert,required TResult Function( int index,  JoinApplication item)  update,required TResult Function( int index)  remove,}) {final _that = this;
switch (_that) {
case ApplicationListDiff_Reset():
return reset(_that.items);case ApplicationListDiff_Insert():
return insert(_that.index,_that.item);case ApplicationListDiff_Update():
return update(_that.index,_that.item);case ApplicationListDiff_Remove():
return remove(_that.index);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( List<JoinApplication> items)?  reset,TResult? Function( int index,  JoinApplication item)?  insert,TResult? Function( int index,  JoinApplication item)?  update,TResult? Function( int index)?  remove,}) {final _that = this;
switch (_that) {
case ApplicationListDiff_Reset() when reset != null:
return reset(_that.items);case ApplicationListDiff_Insert() when insert != null:
return insert(_that.index,_that.item);case ApplicationListDiff_Update() when update != null:
return update(_that.index,_that.item);case ApplicationListDiff_Remove() when remove != null:
return remove(_that.index);case _:
  return null;

}
}

}

/// @nodoc


class ApplicationListDiff_Reset extends ApplicationListDiff {
  const ApplicationListDiff_Reset({required  List<JoinApplication> items}): _items = items,super._();
  

/// Every application, in order.
 final  List<JoinApplication> _items;
/// Every application, in order.
 List<JoinApplication> get items {
  if (_items is EqualUnmodifiableListView) return _items;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_items);
}


/// Create a copy of ApplicationListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ApplicationListDiff_ResetCopyWith<ApplicationListDiff_Reset> get copyWith => _$ApplicationListDiff_ResetCopyWithImpl<ApplicationListDiff_Reset>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ApplicationListDiff_Reset&&const DeepCollectionEquality().equals(other.items, _items));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_items));
}

@override
String toString() {
    return 'ApplicationListDiff.reset(items: $items)';
}


}

/// @nodoc
abstract mixin class $ApplicationListDiff_ResetCopyWith<$Res> implements $ApplicationListDiffCopyWith<$Res> {
  factory $ApplicationListDiff_ResetCopyWith(ApplicationListDiff_Reset value, $Res Function(ApplicationListDiff_Reset) _then) = _$ApplicationListDiff_ResetCopyWithImpl;
@useResult
$Res call({
 List<JoinApplication> items
});




}
/// @nodoc
class _$ApplicationListDiff_ResetCopyWithImpl<$Res>
    implements $ApplicationListDiff_ResetCopyWith<$Res> {
  _$ApplicationListDiff_ResetCopyWithImpl(this._self, this._then);

  final ApplicationListDiff_Reset _self;
  final $Res Function(ApplicationListDiff_Reset) _then;

/// Create a copy of ApplicationListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? items = null,}) {
  return _then(ApplicationListDiff_Reset(
items: null == items ? _self._items : items // ignore: cast_nullable_to_non_nullable
as List<JoinApplication>,
  ));
}


}

/// @nodoc


class ApplicationListDiff_Insert extends ApplicationListDiff {
  const ApplicationListDiff_Insert({required this.index, required this.item}): super._();
  

/// Position in the list as it is after the changes before this one.
 final  int index;
/// The new application.
 final  JoinApplication item;

/// Create a copy of ApplicationListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ApplicationListDiff_InsertCopyWith<ApplicationListDiff_Insert> get copyWith => _$ApplicationListDiff_InsertCopyWithImpl<ApplicationListDiff_Insert>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ApplicationListDiff_Insert&&(identical(other.index, index) || other.index == index)&&(identical(other.item, item) || other.item == item));
}


@override
int get hashCode {
    return Object.hash(runtimeType,index,item);
}

@override
String toString() {
    return 'ApplicationListDiff.insert(index: $index, item: $item)';
}


}

/// @nodoc
abstract mixin class $ApplicationListDiff_InsertCopyWith<$Res> implements $ApplicationListDiffCopyWith<$Res> {
  factory $ApplicationListDiff_InsertCopyWith(ApplicationListDiff_Insert value, $Res Function(ApplicationListDiff_Insert) _then) = _$ApplicationListDiff_InsertCopyWithImpl;
@useResult
$Res call({
 int index, JoinApplication item
});




}
/// @nodoc
class _$ApplicationListDiff_InsertCopyWithImpl<$Res>
    implements $ApplicationListDiff_InsertCopyWith<$Res> {
  _$ApplicationListDiff_InsertCopyWithImpl(this._self, this._then);

  final ApplicationListDiff_Insert _self;
  final $Res Function(ApplicationListDiff_Insert) _then;

/// Create a copy of ApplicationListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? index = null,Object? item = null,}) {
  return _then(ApplicationListDiff_Insert(
index: null == index ? _self.index : index // ignore: cast_nullable_to_non_nullable
as int,item: null == item ? _self.item : item // ignore: cast_nullable_to_non_nullable
as JoinApplication,
  ));
}


}

/// @nodoc


class ApplicationListDiff_Update extends ApplicationListDiff {
  const ApplicationListDiff_Update({required this.index, required this.item}): super._();
  

/// Position in the list as it is after the changes before this one.
 final  int index;
/// The application as it is now.
 final  JoinApplication item;

/// Create a copy of ApplicationListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ApplicationListDiff_UpdateCopyWith<ApplicationListDiff_Update> get copyWith => _$ApplicationListDiff_UpdateCopyWithImpl<ApplicationListDiff_Update>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ApplicationListDiff_Update&&(identical(other.index, index) || other.index == index)&&(identical(other.item, item) || other.item == item));
}


@override
int get hashCode {
    return Object.hash(runtimeType,index,item);
}

@override
String toString() {
    return 'ApplicationListDiff.update(index: $index, item: $item)';
}


}

/// @nodoc
abstract mixin class $ApplicationListDiff_UpdateCopyWith<$Res> implements $ApplicationListDiffCopyWith<$Res> {
  factory $ApplicationListDiff_UpdateCopyWith(ApplicationListDiff_Update value, $Res Function(ApplicationListDiff_Update) _then) = _$ApplicationListDiff_UpdateCopyWithImpl;
@useResult
$Res call({
 int index, JoinApplication item
});




}
/// @nodoc
class _$ApplicationListDiff_UpdateCopyWithImpl<$Res>
    implements $ApplicationListDiff_UpdateCopyWith<$Res> {
  _$ApplicationListDiff_UpdateCopyWithImpl(this._self, this._then);

  final ApplicationListDiff_Update _self;
  final $Res Function(ApplicationListDiff_Update) _then;

/// Create a copy of ApplicationListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? index = null,Object? item = null,}) {
  return _then(ApplicationListDiff_Update(
index: null == index ? _self.index : index // ignore: cast_nullable_to_non_nullable
as int,item: null == item ? _self.item : item // ignore: cast_nullable_to_non_nullable
as JoinApplication,
  ));
}


}

/// @nodoc


class ApplicationListDiff_Remove extends ApplicationListDiff {
  const ApplicationListDiff_Remove({required this.index}): super._();
  

/// Position in the list as it is after the changes before this one.
 final  int index;

/// Create a copy of ApplicationListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ApplicationListDiff_RemoveCopyWith<ApplicationListDiff_Remove> get copyWith => _$ApplicationListDiff_RemoveCopyWithImpl<ApplicationListDiff_Remove>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ApplicationListDiff_Remove&&(identical(other.index, index) || other.index == index));
}


@override
int get hashCode {
    return Object.hash(runtimeType,index);
}

@override
String toString() {
    return 'ApplicationListDiff.remove(index: $index)';
}


}

/// @nodoc
abstract mixin class $ApplicationListDiff_RemoveCopyWith<$Res> implements $ApplicationListDiffCopyWith<$Res> {
  factory $ApplicationListDiff_RemoveCopyWith(ApplicationListDiff_Remove value, $Res Function(ApplicationListDiff_Remove) _then) = _$ApplicationListDiff_RemoveCopyWithImpl;
@useResult
$Res call({
 int index
});




}
/// @nodoc
class _$ApplicationListDiff_RemoveCopyWithImpl<$Res>
    implements $ApplicationListDiff_RemoveCopyWith<$Res> {
  _$ApplicationListDiff_RemoveCopyWithImpl(this._self, this._then);

  final ApplicationListDiff_Remove _self;
  final $Res Function(ApplicationListDiff_Remove) _then;

/// Create a copy of ApplicationListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? index = null,}) {
  return _then(ApplicationListDiff_Remove(
index: null == index ? _self.index : index // ignore: cast_nullable_to_non_nullable
as int,
  ));
}


}

/// @nodoc
mixin _$ChannelAccess {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ChannelAccess);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ChannelAccess()';
}


}

/// @nodoc
class $ChannelAccessCopyWith<$Res>  {
$ChannelAccessCopyWith(ChannelAccess _, $Res Function(ChannelAccess) __);
}


/// Adds pattern-matching-related methods to [ChannelAccess].
extension ChannelAccessPatterns on ChannelAccess {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( ChannelAccess_Joined value)?  joined,TResult Function( ChannelAccess_Invited value)?  invited,TResult Function( ChannelAccess_Waiting value)?  waiting,TResult Function( ChannelAccess_NotJoined value)?  notJoined,required TResult orElse(),}){
final _that = this;
switch (_that) {
case ChannelAccess_Joined() when joined != null:
return joined(_that);case ChannelAccess_Invited() when invited != null:
return invited(_that);case ChannelAccess_Waiting() when waiting != null:
return waiting(_that);case ChannelAccess_NotJoined() when notJoined != null:
return notJoined(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( ChannelAccess_Joined value)  joined,required TResult Function( ChannelAccess_Invited value)  invited,required TResult Function( ChannelAccess_Waiting value)  waiting,required TResult Function( ChannelAccess_NotJoined value)  notJoined,}){
final _that = this;
switch (_that) {
case ChannelAccess_Joined():
return joined(_that);case ChannelAccess_Invited():
return invited(_that);case ChannelAccess_Waiting():
return waiting(_that);case ChannelAccess_NotJoined():
return notJoined(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( ChannelAccess_Joined value)?  joined,TResult? Function( ChannelAccess_Invited value)?  invited,TResult? Function( ChannelAccess_Waiting value)?  waiting,TResult? Function( ChannelAccess_NotJoined value)?  notJoined,}){
final _that = this;
switch (_that) {
case ChannelAccess_Joined() when joined != null:
return joined(_that);case ChannelAccess_Invited() when invited != null:
return invited(_that);case ChannelAccess_Waiting() when waiting != null:
return waiting(_that);case ChannelAccess_NotJoined() when notJoined != null:
return notJoined(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( HistoryAccess history)?  joined,TResult Function()?  invited,TResult Function( ChannelWait wait)?  waiting,TResult Function()?  notJoined,required TResult orElse(),}) {final _that = this;
switch (_that) {
case ChannelAccess_Joined() when joined != null:
return joined(_that.history);case ChannelAccess_Invited() when invited != null:
return invited();case ChannelAccess_Waiting() when waiting != null:
return waiting(_that.wait);case ChannelAccess_NotJoined() when notJoined != null:
return notJoined();case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( HistoryAccess history)  joined,required TResult Function()  invited,required TResult Function( ChannelWait wait)  waiting,required TResult Function()  notJoined,}) {final _that = this;
switch (_that) {
case ChannelAccess_Joined():
return joined(_that.history);case ChannelAccess_Invited():
return invited();case ChannelAccess_Waiting():
return waiting(_that.wait);case ChannelAccess_NotJoined():
return notJoined();}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( HistoryAccess history)?  joined,TResult? Function()?  invited,TResult? Function( ChannelWait wait)?  waiting,TResult? Function()?  notJoined,}) {final _that = this;
switch (_that) {
case ChannelAccess_Joined() when joined != null:
return joined(_that.history);case ChannelAccess_Invited() when invited != null:
return invited();case ChannelAccess_Waiting() when waiting != null:
return waiting(_that.wait);case ChannelAccess_NotJoined() when notJoined != null:
return notJoined();case _:
  return null;

}
}

}

/// @nodoc


class ChannelAccess_Joined extends ChannelAccess {
  const ChannelAccess_Joined({required this.history}): super._();
  

/// How much of the history it shows.
 final  HistoryAccess history;

/// Create a copy of ChannelAccess
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ChannelAccess_JoinedCopyWith<ChannelAccess_Joined> get copyWith => _$ChannelAccess_JoinedCopyWithImpl<ChannelAccess_Joined>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ChannelAccess_Joined&&(identical(other.history, history) || other.history == history));
}


@override
int get hashCode {
    return Object.hash(runtimeType,history);
}

@override
String toString() {
    return 'ChannelAccess.joined(history: $history)';
}


}

/// @nodoc
abstract mixin class $ChannelAccess_JoinedCopyWith<$Res> implements $ChannelAccessCopyWith<$Res> {
  factory $ChannelAccess_JoinedCopyWith(ChannelAccess_Joined value, $Res Function(ChannelAccess_Joined) _then) = _$ChannelAccess_JoinedCopyWithImpl;
@useResult
$Res call({
 HistoryAccess history
});


$HistoryAccessCopyWith<$Res> get history;

}
/// @nodoc
class _$ChannelAccess_JoinedCopyWithImpl<$Res>
    implements $ChannelAccess_JoinedCopyWith<$Res> {
  _$ChannelAccess_JoinedCopyWithImpl(this._self, this._then);

  final ChannelAccess_Joined _self;
  final $Res Function(ChannelAccess_Joined) _then;

/// Create a copy of ChannelAccess
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? history = null,}) {
  return _then(ChannelAccess_Joined(
history: null == history ? _self.history : history // ignore: cast_nullable_to_non_nullable
as HistoryAccess,
  ));
}

/// Create a copy of ChannelAccess
/// with the given fields replaced by the non-null parameter values.
@override
@pragma('vm:prefer-inline')
$HistoryAccessCopyWith<$Res> get history {
  
  return $HistoryAccessCopyWith<$Res>(_self.history, (value) {
    return _then(_self.copyWith(history: value));
  });
}
}

/// @nodoc


class ChannelAccess_Invited extends ChannelAccess {
  const ChannelAccess_Invited(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ChannelAccess_Invited);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ChannelAccess.invited()';
}


}




/// @nodoc


class ChannelAccess_Waiting extends ChannelAccess {
  const ChannelAccess_Waiting({required this.wait}): super._();
  

/// What for.
 final  ChannelWait wait;

/// Create a copy of ChannelAccess
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ChannelAccess_WaitingCopyWith<ChannelAccess_Waiting> get copyWith => _$ChannelAccess_WaitingCopyWithImpl<ChannelAccess_Waiting>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ChannelAccess_Waiting&&(identical(other.wait, wait) || other.wait == wait));
}


@override
int get hashCode {
    return Object.hash(runtimeType,wait);
}

@override
String toString() {
    return 'ChannelAccess.waiting(wait: $wait)';
}


}

/// @nodoc
abstract mixin class $ChannelAccess_WaitingCopyWith<$Res> implements $ChannelAccessCopyWith<$Res> {
  factory $ChannelAccess_WaitingCopyWith(ChannelAccess_Waiting value, $Res Function(ChannelAccess_Waiting) _then) = _$ChannelAccess_WaitingCopyWithImpl;
@useResult
$Res call({
 ChannelWait wait
});


$ChannelWaitCopyWith<$Res> get wait;

}
/// @nodoc
class _$ChannelAccess_WaitingCopyWithImpl<$Res>
    implements $ChannelAccess_WaitingCopyWith<$Res> {
  _$ChannelAccess_WaitingCopyWithImpl(this._self, this._then);

  final ChannelAccess_Waiting _self;
  final $Res Function(ChannelAccess_Waiting) _then;

/// Create a copy of ChannelAccess
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? wait = null,}) {
  return _then(ChannelAccess_Waiting(
wait: null == wait ? _self.wait : wait // ignore: cast_nullable_to_non_nullable
as ChannelWait,
  ));
}

/// Create a copy of ChannelAccess
/// with the given fields replaced by the non-null parameter values.
@override
@pragma('vm:prefer-inline')
$ChannelWaitCopyWith<$Res> get wait {
  
  return $ChannelWaitCopyWith<$Res>(_self.wait, (value) {
    return _then(_self.copyWith(wait: value));
  });
}
}

/// @nodoc


class ChannelAccess_NotJoined extends ChannelAccess {
  const ChannelAccess_NotJoined(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ChannelAccess_NotJoined);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ChannelAccess.notJoined()';
}


}




/// @nodoc
mixin _$ChannelWait {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ChannelWait);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ChannelWait()';
}


}

/// @nodoc
class $ChannelWaitCopyWith<$Res>  {
$ChannelWaitCopyWith(ChannelWait _, $Res Function(ChannelWait) __);
}


/// Adds pattern-matching-related methods to [ChannelWait].
extension ChannelWaitPatterns on ChannelWait {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( ChannelWait_Chat value)?  chat,TResult Function( ChannelWait_ForAdmin value)?  forAdmin,required TResult orElse(),}){
final _that = this;
switch (_that) {
case ChannelWait_Chat() when chat != null:
return chat(_that);case ChannelWait_ForAdmin() when forAdmin != null:
return forAdmin(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( ChannelWait_Chat value)  chat,required TResult Function( ChannelWait_ForAdmin value)  forAdmin,}){
final _that = this;
switch (_that) {
case ChannelWait_Chat():
return chat(_that);case ChannelWait_ForAdmin():
return forAdmin(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( ChannelWait_Chat value)?  chat,TResult? Function( ChannelWait_ForAdmin value)?  forAdmin,}){
final _that = this;
switch (_that) {
case ChannelWait_Chat() when chat != null:
return chat(_that);case ChannelWait_ForAdmin() when forAdmin != null:
return forAdmin(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( PlatformInt64 fallbackAtMs)?  chat,TResult Function()?  forAdmin,required TResult orElse(),}) {final _that = this;
switch (_that) {
case ChannelWait_Chat() when chat != null:
return chat(_that.fallbackAtMs);case ChannelWait_ForAdmin() when forAdmin != null:
return forAdmin();case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( PlatformInt64 fallbackAtMs)  chat,required TResult Function()  forAdmin,}) {final _that = this;
switch (_that) {
case ChannelWait_Chat():
return chat(_that.fallbackAtMs);case ChannelWait_ForAdmin():
return forAdmin();}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( PlatformInt64 fallbackAtMs)?  chat,TResult? Function()?  forAdmin,}) {final _that = this;
switch (_that) {
case ChannelWait_Chat() when chat != null:
return chat(_that.fallbackAtMs);case ChannelWait_ForAdmin() when forAdmin != null:
return forAdmin();case _:
  return null;

}
}

}

/// @nodoc


class ChannelWait_Chat extends ChannelWait {
  const ChannelWait_Chat({required this.fallbackAtMs}): super._();
  

/// When the member's app joins without the earlier messages,
/// milliseconds since the Unix epoch.
 final  PlatformInt64 fallbackAtMs;

/// Create a copy of ChannelWait
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ChannelWait_ChatCopyWith<ChannelWait_Chat> get copyWith => _$ChannelWait_ChatCopyWithImpl<ChannelWait_Chat>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ChannelWait_Chat&&(identical(other.fallbackAtMs, fallbackAtMs) || other.fallbackAtMs == fallbackAtMs));
}


@override
int get hashCode {
    return Object.hash(runtimeType,fallbackAtMs);
}

@override
String toString() {
    return 'ChannelWait.chat(fallbackAtMs: $fallbackAtMs)';
}


}

/// @nodoc
abstract mixin class $ChannelWait_ChatCopyWith<$Res> implements $ChannelWaitCopyWith<$Res> {
  factory $ChannelWait_ChatCopyWith(ChannelWait_Chat value, $Res Function(ChannelWait_Chat) _then) = _$ChannelWait_ChatCopyWithImpl;
@useResult
$Res call({
 PlatformInt64 fallbackAtMs
});




}
/// @nodoc
class _$ChannelWait_ChatCopyWithImpl<$Res>
    implements $ChannelWait_ChatCopyWith<$Res> {
  _$ChannelWait_ChatCopyWithImpl(this._self, this._then);

  final ChannelWait_Chat _self;
  final $Res Function(ChannelWait_Chat) _then;

/// Create a copy of ChannelWait
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? fallbackAtMs = null,}) {
  return _then(ChannelWait_Chat(
fallbackAtMs: null == fallbackAtMs ? _self.fallbackAtMs : fallbackAtMs // ignore: cast_nullable_to_non_nullable
as PlatformInt64,
  ));
}


}

/// @nodoc


class ChannelWait_ForAdmin extends ChannelWait {
  const ChannelWait_ForAdmin(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ChannelWait_ForAdmin);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ChannelWait.forAdmin()';
}


}




/// @nodoc
mixin _$CommunityHint {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityHint);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'CommunityHint()';
}


}

/// @nodoc
class $CommunityHintCopyWith<$Res>  {
$CommunityHintCopyWith(CommunityHint _, $Res Function(CommunityHint) __);
}


/// Adds pattern-matching-related methods to [CommunityHint].
extension CommunityHintPatterns on CommunityHint {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( CommunityHint_ServerUnreachable value)?  serverUnreachable,TResult Function( CommunityHint_Retention value)?  retention,TResult Function( CommunityHint_Encryption value)?  encryption,TResult Function( CommunityHint_HistoryOffForNewMembers value)?  historyOffForNewMembers,TResult Function( CommunityHint_MutedAll value)?  mutedAll,TResult Function( CommunityHint_Muted value)?  muted,TResult Function( CommunityHint_MembersWaiting value)?  membersWaiting,TResult Function( CommunityHint_ChangeRejected value)?  changeRejected,TResult Function( CommunityHint_ServiceDevice value)?  serviceDevice,required TResult orElse(),}){
final _that = this;
switch (_that) {
case CommunityHint_ServerUnreachable() when serverUnreachable != null:
return serverUnreachable(_that);case CommunityHint_Retention() when retention != null:
return retention(_that);case CommunityHint_Encryption() when encryption != null:
return encryption(_that);case CommunityHint_HistoryOffForNewMembers() when historyOffForNewMembers != null:
return historyOffForNewMembers(_that);case CommunityHint_MutedAll() when mutedAll != null:
return mutedAll(_that);case CommunityHint_Muted() when muted != null:
return muted(_that);case CommunityHint_MembersWaiting() when membersWaiting != null:
return membersWaiting(_that);case CommunityHint_ChangeRejected() when changeRejected != null:
return changeRejected(_that);case CommunityHint_ServiceDevice() when serviceDevice != null:
return serviceDevice(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( CommunityHint_ServerUnreachable value)  serverUnreachable,required TResult Function( CommunityHint_Retention value)  retention,required TResult Function( CommunityHint_Encryption value)  encryption,required TResult Function( CommunityHint_HistoryOffForNewMembers value)  historyOffForNewMembers,required TResult Function( CommunityHint_MutedAll value)  mutedAll,required TResult Function( CommunityHint_Muted value)  muted,required TResult Function( CommunityHint_MembersWaiting value)  membersWaiting,required TResult Function( CommunityHint_ChangeRejected value)  changeRejected,required TResult Function( CommunityHint_ServiceDevice value)  serviceDevice,}){
final _that = this;
switch (_that) {
case CommunityHint_ServerUnreachable():
return serverUnreachable(_that);case CommunityHint_Retention():
return retention(_that);case CommunityHint_Encryption():
return encryption(_that);case CommunityHint_HistoryOffForNewMembers():
return historyOffForNewMembers(_that);case CommunityHint_MutedAll():
return mutedAll(_that);case CommunityHint_Muted():
return muted(_that);case CommunityHint_MembersWaiting():
return membersWaiting(_that);case CommunityHint_ChangeRejected():
return changeRejected(_that);case CommunityHint_ServiceDevice():
return serviceDevice(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( CommunityHint_ServerUnreachable value)?  serverUnreachable,TResult? Function( CommunityHint_Retention value)?  retention,TResult? Function( CommunityHint_Encryption value)?  encryption,TResult? Function( CommunityHint_HistoryOffForNewMembers value)?  historyOffForNewMembers,TResult? Function( CommunityHint_MutedAll value)?  mutedAll,TResult? Function( CommunityHint_Muted value)?  muted,TResult? Function( CommunityHint_MembersWaiting value)?  membersWaiting,TResult? Function( CommunityHint_ChangeRejected value)?  changeRejected,TResult? Function( CommunityHint_ServiceDevice value)?  serviceDevice,}){
final _that = this;
switch (_that) {
case CommunityHint_ServerUnreachable() when serverUnreachable != null:
return serverUnreachable(_that);case CommunityHint_Retention() when retention != null:
return retention(_that);case CommunityHint_Encryption() when encryption != null:
return encryption(_that);case CommunityHint_HistoryOffForNewMembers() when historyOffForNewMembers != null:
return historyOffForNewMembers(_that);case CommunityHint_MutedAll() when mutedAll != null:
return mutedAll(_that);case CommunityHint_Muted() when muted != null:
return muted(_that);case CommunityHint_MembersWaiting() when membersWaiting != null:
return membersWaiting(_that);case CommunityHint_ChangeRejected() when changeRejected != null:
return changeRejected(_that);case CommunityHint_ServiceDevice() when serviceDevice != null:
return serviceDevice(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  serverUnreachable,TResult Function( int days)?  retention,TResult Function( bool encrypted)?  encryption,TResult Function()?  historyOffForNewMembers,TResult Function()?  mutedAll,TResult Function( PlatformInt64 untilMs)?  muted,TResult Function( int count)?  membersWaiting,TResult Function( String eventType,  RejectReason reason)?  changeRejected,TResult Function()?  serviceDevice,required TResult orElse(),}) {final _that = this;
switch (_that) {
case CommunityHint_ServerUnreachable() when serverUnreachable != null:
return serverUnreachable();case CommunityHint_Retention() when retention != null:
return retention(_that.days);case CommunityHint_Encryption() when encryption != null:
return encryption(_that.encrypted);case CommunityHint_HistoryOffForNewMembers() when historyOffForNewMembers != null:
return historyOffForNewMembers();case CommunityHint_MutedAll() when mutedAll != null:
return mutedAll();case CommunityHint_Muted() when muted != null:
return muted(_that.untilMs);case CommunityHint_MembersWaiting() when membersWaiting != null:
return membersWaiting(_that.count);case CommunityHint_ChangeRejected() when changeRejected != null:
return changeRejected(_that.eventType,_that.reason);case CommunityHint_ServiceDevice() when serviceDevice != null:
return serviceDevice();case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  serverUnreachable,required TResult Function( int days)  retention,required TResult Function( bool encrypted)  encryption,required TResult Function()  historyOffForNewMembers,required TResult Function()  mutedAll,required TResult Function( PlatformInt64 untilMs)  muted,required TResult Function( int count)  membersWaiting,required TResult Function( String eventType,  RejectReason reason)  changeRejected,required TResult Function()  serviceDevice,}) {final _that = this;
switch (_that) {
case CommunityHint_ServerUnreachable():
return serverUnreachable();case CommunityHint_Retention():
return retention(_that.days);case CommunityHint_Encryption():
return encryption(_that.encrypted);case CommunityHint_HistoryOffForNewMembers():
return historyOffForNewMembers();case CommunityHint_MutedAll():
return mutedAll();case CommunityHint_Muted():
return muted(_that.untilMs);case CommunityHint_MembersWaiting():
return membersWaiting(_that.count);case CommunityHint_ChangeRejected():
return changeRejected(_that.eventType,_that.reason);case CommunityHint_ServiceDevice():
return serviceDevice();}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  serverUnreachable,TResult? Function( int days)?  retention,TResult? Function( bool encrypted)?  encryption,TResult? Function()?  historyOffForNewMembers,TResult? Function()?  mutedAll,TResult? Function( PlatformInt64 untilMs)?  muted,TResult? Function( int count)?  membersWaiting,TResult? Function( String eventType,  RejectReason reason)?  changeRejected,TResult? Function()?  serviceDevice,}) {final _that = this;
switch (_that) {
case CommunityHint_ServerUnreachable() when serverUnreachable != null:
return serverUnreachable();case CommunityHint_Retention() when retention != null:
return retention(_that.days);case CommunityHint_Encryption() when encryption != null:
return encryption(_that.encrypted);case CommunityHint_HistoryOffForNewMembers() when historyOffForNewMembers != null:
return historyOffForNewMembers();case CommunityHint_MutedAll() when mutedAll != null:
return mutedAll();case CommunityHint_Muted() when muted != null:
return muted(_that.untilMs);case CommunityHint_MembersWaiting() when membersWaiting != null:
return membersWaiting(_that.count);case CommunityHint_ChangeRejected() when changeRejected != null:
return changeRejected(_that.eventType,_that.reason);case CommunityHint_ServiceDevice() when serviceDevice != null:
return serviceDevice();case _:
  return null;

}
}

}

/// @nodoc


class CommunityHint_ServerUnreachable extends CommunityHint {
  const CommunityHint_ServerUnreachable(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityHint_ServerUnreachable);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'CommunityHint.serverUnreachable()';
}


}




/// @nodoc


class CommunityHint_Retention extends CommunityHint {
  const CommunityHint_Retention({required this.days}): super._();
  

/// Days.
 final  int days;

/// Create a copy of CommunityHint
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityHint_RetentionCopyWith<CommunityHint_Retention> get copyWith => _$CommunityHint_RetentionCopyWithImpl<CommunityHint_Retention>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityHint_Retention&&(identical(other.days, days) || other.days == days));
}


@override
int get hashCode {
    return Object.hash(runtimeType,days);
}

@override
String toString() {
    return 'CommunityHint.retention(days: $days)';
}


}

/// @nodoc
abstract mixin class $CommunityHint_RetentionCopyWith<$Res> implements $CommunityHintCopyWith<$Res> {
  factory $CommunityHint_RetentionCopyWith(CommunityHint_Retention value, $Res Function(CommunityHint_Retention) _then) = _$CommunityHint_RetentionCopyWithImpl;
@useResult
$Res call({
 int days
});




}
/// @nodoc
class _$CommunityHint_RetentionCopyWithImpl<$Res>
    implements $CommunityHint_RetentionCopyWith<$Res> {
  _$CommunityHint_RetentionCopyWithImpl(this._self, this._then);

  final CommunityHint_Retention _self;
  final $Res Function(CommunityHint_Retention) _then;

/// Create a copy of CommunityHint
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? days = null,}) {
  return _then(CommunityHint_Retention(
days: null == days ? _self.days : days // ignore: cast_nullable_to_non_nullable
as int,
  ));
}


}

/// @nodoc


class CommunityHint_Encryption extends CommunityHint {
  const CommunityHint_Encryption({required this.encrypted}): super._();
  

/// Encrypted.
 final  bool encrypted;

/// Create a copy of CommunityHint
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityHint_EncryptionCopyWith<CommunityHint_Encryption> get copyWith => _$CommunityHint_EncryptionCopyWithImpl<CommunityHint_Encryption>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityHint_Encryption&&(identical(other.encrypted, encrypted) || other.encrypted == encrypted));
}


@override
int get hashCode {
    return Object.hash(runtimeType,encrypted);
}

@override
String toString() {
    return 'CommunityHint.encryption(encrypted: $encrypted)';
}


}

/// @nodoc
abstract mixin class $CommunityHint_EncryptionCopyWith<$Res> implements $CommunityHintCopyWith<$Res> {
  factory $CommunityHint_EncryptionCopyWith(CommunityHint_Encryption value, $Res Function(CommunityHint_Encryption) _then) = _$CommunityHint_EncryptionCopyWithImpl;
@useResult
$Res call({
 bool encrypted
});




}
/// @nodoc
class _$CommunityHint_EncryptionCopyWithImpl<$Res>
    implements $CommunityHint_EncryptionCopyWith<$Res> {
  _$CommunityHint_EncryptionCopyWithImpl(this._self, this._then);

  final CommunityHint_Encryption _self;
  final $Res Function(CommunityHint_Encryption) _then;

/// Create a copy of CommunityHint
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? encrypted = null,}) {
  return _then(CommunityHint_Encryption(
encrypted: null == encrypted ? _self.encrypted : encrypted // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class CommunityHint_HistoryOffForNewMembers extends CommunityHint {
  const CommunityHint_HistoryOffForNewMembers(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityHint_HistoryOffForNewMembers);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'CommunityHint.historyOffForNewMembers()';
}


}




/// @nodoc


class CommunityHint_MutedAll extends CommunityHint {
  const CommunityHint_MutedAll(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityHint_MutedAll);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'CommunityHint.mutedAll()';
}


}




/// @nodoc


class CommunityHint_Muted extends CommunityHint {
  const CommunityHint_Muted({required this.untilMs}): super._();
  

/// Until when, milliseconds since the Unix epoch.
 final  PlatformInt64 untilMs;

/// Create a copy of CommunityHint
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityHint_MutedCopyWith<CommunityHint_Muted> get copyWith => _$CommunityHint_MutedCopyWithImpl<CommunityHint_Muted>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityHint_Muted&&(identical(other.untilMs, untilMs) || other.untilMs == untilMs));
}


@override
int get hashCode {
    return Object.hash(runtimeType,untilMs);
}

@override
String toString() {
    return 'CommunityHint.muted(untilMs: $untilMs)';
}


}

/// @nodoc
abstract mixin class $CommunityHint_MutedCopyWith<$Res> implements $CommunityHintCopyWith<$Res> {
  factory $CommunityHint_MutedCopyWith(CommunityHint_Muted value, $Res Function(CommunityHint_Muted) _then) = _$CommunityHint_MutedCopyWithImpl;
@useResult
$Res call({
 PlatformInt64 untilMs
});




}
/// @nodoc
class _$CommunityHint_MutedCopyWithImpl<$Res>
    implements $CommunityHint_MutedCopyWith<$Res> {
  _$CommunityHint_MutedCopyWithImpl(this._self, this._then);

  final CommunityHint_Muted _self;
  final $Res Function(CommunityHint_Muted) _then;

/// Create a copy of CommunityHint
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? untilMs = null,}) {
  return _then(CommunityHint_Muted(
untilMs: null == untilMs ? _self.untilMs : untilMs // ignore: cast_nullable_to_non_nullable
as PlatformInt64,
  ));
}


}

/// @nodoc


class CommunityHint_MembersWaiting extends CommunityHint {
  const CommunityHint_MembersWaiting({required this.count}): super._();
  

/// How many, also beyond the first 100 that the waiting list names.
 final  int count;

/// Create a copy of CommunityHint
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityHint_MembersWaitingCopyWith<CommunityHint_MembersWaiting> get copyWith => _$CommunityHint_MembersWaitingCopyWithImpl<CommunityHint_MembersWaiting>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityHint_MembersWaiting&&(identical(other.count, count) || other.count == count));
}


@override
int get hashCode {
    return Object.hash(runtimeType,count);
}

@override
String toString() {
    return 'CommunityHint.membersWaiting(count: $count)';
}


}

/// @nodoc
abstract mixin class $CommunityHint_MembersWaitingCopyWith<$Res> implements $CommunityHintCopyWith<$Res> {
  factory $CommunityHint_MembersWaitingCopyWith(CommunityHint_MembersWaiting value, $Res Function(CommunityHint_MembersWaiting) _then) = _$CommunityHint_MembersWaitingCopyWithImpl;
@useResult
$Res call({
 int count
});




}
/// @nodoc
class _$CommunityHint_MembersWaitingCopyWithImpl<$Res>
    implements $CommunityHint_MembersWaitingCopyWith<$Res> {
  _$CommunityHint_MembersWaitingCopyWithImpl(this._self, this._then);

  final CommunityHint_MembersWaiting _self;
  final $Res Function(CommunityHint_MembersWaiting) _then;

/// Create a copy of CommunityHint
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? count = null,}) {
  return _then(CommunityHint_MembersWaiting(
count: null == count ? _self.count : count // ignore: cast_nullable_to_non_nullable
as int,
  ));
}


}

/// @nodoc


class CommunityHint_ChangeRejected extends CommunityHint {
  const CommunityHint_ChangeRejected({required this.eventType, required this.reason}): super._();
  

/// The event type that was written.
 final  String eventType;
/// Why.
 final  RejectReason reason;

/// Create a copy of CommunityHint
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityHint_ChangeRejectedCopyWith<CommunityHint_ChangeRejected> get copyWith => _$CommunityHint_ChangeRejectedCopyWithImpl<CommunityHint_ChangeRejected>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityHint_ChangeRejected&&(identical(other.eventType, eventType) || other.eventType == eventType)&&(identical(other.reason, reason) || other.reason == reason));
}


@override
int get hashCode {
    return Object.hash(runtimeType,eventType,reason);
}

@override
String toString() {
    return 'CommunityHint.changeRejected(eventType: $eventType, reason: $reason)';
}


}

/// @nodoc
abstract mixin class $CommunityHint_ChangeRejectedCopyWith<$Res> implements $CommunityHintCopyWith<$Res> {
  factory $CommunityHint_ChangeRejectedCopyWith(CommunityHint_ChangeRejected value, $Res Function(CommunityHint_ChangeRejected) _then) = _$CommunityHint_ChangeRejectedCopyWithImpl;
@useResult
$Res call({
 String eventType, RejectReason reason
});




}
/// @nodoc
class _$CommunityHint_ChangeRejectedCopyWithImpl<$Res>
    implements $CommunityHint_ChangeRejectedCopyWith<$Res> {
  _$CommunityHint_ChangeRejectedCopyWithImpl(this._self, this._then);

  final CommunityHint_ChangeRejected _self;
  final $Res Function(CommunityHint_ChangeRejected) _then;

/// Create a copy of CommunityHint
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? eventType = null,Object? reason = null,}) {
  return _then(CommunityHint_ChangeRejected(
eventType: null == eventType ? _self.eventType : eventType // ignore: cast_nullable_to_non_nullable
as String,reason: null == reason ? _self.reason : reason // ignore: cast_nullable_to_non_nullable
as RejectReason,
  ));
}


}

/// @nodoc


class CommunityHint_ServiceDevice extends CommunityHint {
  const CommunityHint_ServiceDevice(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityHint_ServiceDevice);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'CommunityHint.serviceDevice()';
}


}




/// @nodoc
mixin _$CommunityState {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityState);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'CommunityState()';
}


}

/// @nodoc
class $CommunityStateCopyWith<$Res>  {
$CommunityStateCopyWith(CommunityState _, $Res Function(CommunityState) __);
}


/// Adds pattern-matching-related methods to [CommunityState].
extension CommunityStatePatterns on CommunityState {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( CommunityState_Member value)?  member,TResult Function( CommunityState_Invited value)?  invited,TResult Function( CommunityState_Applied value)?  applied,TResult Function( CommunityState_Rejected value)?  rejected,TResult Function( CommunityState_Left value)?  left,TResult Function( CommunityState_JoinUndone value)?  joinUndone,TResult Function( CommunityState_Removed value)?  removed,TResult Function( CommunityState_Banned value)?  banned,TResult Function( CommunityState_Dissolved value)?  dissolved,required TResult orElse(),}){
final _that = this;
switch (_that) {
case CommunityState_Member() when member != null:
return member(_that);case CommunityState_Invited() when invited != null:
return invited(_that);case CommunityState_Applied() when applied != null:
return applied(_that);case CommunityState_Rejected() when rejected != null:
return rejected(_that);case CommunityState_Left() when left != null:
return left(_that);case CommunityState_JoinUndone() when joinUndone != null:
return joinUndone(_that);case CommunityState_Removed() when removed != null:
return removed(_that);case CommunityState_Banned() when banned != null:
return banned(_that);case CommunityState_Dissolved() when dissolved != null:
return dissolved(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( CommunityState_Member value)  member,required TResult Function( CommunityState_Invited value)  invited,required TResult Function( CommunityState_Applied value)  applied,required TResult Function( CommunityState_Rejected value)  rejected,required TResult Function( CommunityState_Left value)  left,required TResult Function( CommunityState_JoinUndone value)  joinUndone,required TResult Function( CommunityState_Removed value)  removed,required TResult Function( CommunityState_Banned value)  banned,required TResult Function( CommunityState_Dissolved value)  dissolved,}){
final _that = this;
switch (_that) {
case CommunityState_Member():
return member(_that);case CommunityState_Invited():
return invited(_that);case CommunityState_Applied():
return applied(_that);case CommunityState_Rejected():
return rejected(_that);case CommunityState_Left():
return left(_that);case CommunityState_JoinUndone():
return joinUndone(_that);case CommunityState_Removed():
return removed(_that);case CommunityState_Banned():
return banned(_that);case CommunityState_Dissolved():
return dissolved(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( CommunityState_Member value)?  member,TResult? Function( CommunityState_Invited value)?  invited,TResult? Function( CommunityState_Applied value)?  applied,TResult? Function( CommunityState_Rejected value)?  rejected,TResult? Function( CommunityState_Left value)?  left,TResult? Function( CommunityState_JoinUndone value)?  joinUndone,TResult? Function( CommunityState_Removed value)?  removed,TResult? Function( CommunityState_Banned value)?  banned,TResult? Function( CommunityState_Dissolved value)?  dissolved,}){
final _that = this;
switch (_that) {
case CommunityState_Member() when member != null:
return member(_that);case CommunityState_Invited() when invited != null:
return invited(_that);case CommunityState_Applied() when applied != null:
return applied(_that);case CommunityState_Rejected() when rejected != null:
return rejected(_that);case CommunityState_Left() when left != null:
return left(_that);case CommunityState_JoinUndone() when joinUndone != null:
return joinUndone(_that);case CommunityState_Removed() when removed != null:
return removed(_that);case CommunityState_Banned() when banned != null:
return banned(_that);case CommunityState_Dissolved() when dissolved != null:
return dissolved(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  member,TResult Function()?  invited,TResult Function()?  applied,TResult Function()?  rejected,TResult Function()?  left,TResult Function( JoinLimit? limit,  int? max)?  joinUndone,TResult Function( bool byOperator)?  removed,TResult Function( bool byOperator)?  banned,TResult Function( PlatformInt64 atMs)?  dissolved,required TResult orElse(),}) {final _that = this;
switch (_that) {
case CommunityState_Member() when member != null:
return member();case CommunityState_Invited() when invited != null:
return invited();case CommunityState_Applied() when applied != null:
return applied();case CommunityState_Rejected() when rejected != null:
return rejected();case CommunityState_Left() when left != null:
return left();case CommunityState_JoinUndone() when joinUndone != null:
return joinUndone(_that.limit,_that.max);case CommunityState_Removed() when removed != null:
return removed(_that.byOperator);case CommunityState_Banned() when banned != null:
return banned(_that.byOperator);case CommunityState_Dissolved() when dissolved != null:
return dissolved(_that.atMs);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  member,required TResult Function()  invited,required TResult Function()  applied,required TResult Function()  rejected,required TResult Function()  left,required TResult Function( JoinLimit? limit,  int? max)  joinUndone,required TResult Function( bool byOperator)  removed,required TResult Function( bool byOperator)  banned,required TResult Function( PlatformInt64 atMs)  dissolved,}) {final _that = this;
switch (_that) {
case CommunityState_Member():
return member();case CommunityState_Invited():
return invited();case CommunityState_Applied():
return applied();case CommunityState_Rejected():
return rejected();case CommunityState_Left():
return left();case CommunityState_JoinUndone():
return joinUndone(_that.limit,_that.max);case CommunityState_Removed():
return removed(_that.byOperator);case CommunityState_Banned():
return banned(_that.byOperator);case CommunityState_Dissolved():
return dissolved(_that.atMs);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  member,TResult? Function()?  invited,TResult? Function()?  applied,TResult? Function()?  rejected,TResult? Function()?  left,TResult? Function( JoinLimit? limit,  int? max)?  joinUndone,TResult? Function( bool byOperator)?  removed,TResult? Function( bool byOperator)?  banned,TResult? Function( PlatformInt64 atMs)?  dissolved,}) {final _that = this;
switch (_that) {
case CommunityState_Member() when member != null:
return member();case CommunityState_Invited() when invited != null:
return invited();case CommunityState_Applied() when applied != null:
return applied();case CommunityState_Rejected() when rejected != null:
return rejected();case CommunityState_Left() when left != null:
return left();case CommunityState_JoinUndone() when joinUndone != null:
return joinUndone(_that.limit,_that.max);case CommunityState_Removed() when removed != null:
return removed(_that.byOperator);case CommunityState_Banned() when banned != null:
return banned(_that.byOperator);case CommunityState_Dissolved() when dissolved != null:
return dissolved(_that.atMs);case _:
  return null;

}
}

}

/// @nodoc


class CommunityState_Member extends CommunityState {
  const CommunityState_Member(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityState_Member);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'CommunityState.member()';
}


}




/// @nodoc


class CommunityState_Invited extends CommunityState {
  const CommunityState_Invited(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityState_Invited);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'CommunityState.invited()';
}


}




/// @nodoc


class CommunityState_Applied extends CommunityState {
  const CommunityState_Applied(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityState_Applied);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'CommunityState.applied()';
}


}




/// @nodoc


class CommunityState_Rejected extends CommunityState {
  const CommunityState_Rejected(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityState_Rejected);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'CommunityState.rejected()';
}


}




/// @nodoc


class CommunityState_Left extends CommunityState {
  const CommunityState_Left(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityState_Left);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'CommunityState.left()';
}


}




/// @nodoc


class CommunityState_JoinUndone extends CommunityState {
  const CommunityState_JoinUndone({this.limit, this.max}): super._();
  

/// Which limit; `None` for one this version does not know.
 final  JoinLimit? limit;
/// The most the server allows, if it said so.
 final  int? max;

/// Create a copy of CommunityState
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityState_JoinUndoneCopyWith<CommunityState_JoinUndone> get copyWith => _$CommunityState_JoinUndoneCopyWithImpl<CommunityState_JoinUndone>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityState_JoinUndone&&(identical(other.limit, limit) || other.limit == limit)&&(identical(other.max, max) || other.max == max));
}


@override
int get hashCode {
    return Object.hash(runtimeType,limit,max);
}

@override
String toString() {
    return 'CommunityState.joinUndone(limit: $limit, max: $max)';
}


}

/// @nodoc
abstract mixin class $CommunityState_JoinUndoneCopyWith<$Res> implements $CommunityStateCopyWith<$Res> {
  factory $CommunityState_JoinUndoneCopyWith(CommunityState_JoinUndone value, $Res Function(CommunityState_JoinUndone) _then) = _$CommunityState_JoinUndoneCopyWithImpl;
@useResult
$Res call({
 JoinLimit? limit, int? max
});




}
/// @nodoc
class _$CommunityState_JoinUndoneCopyWithImpl<$Res>
    implements $CommunityState_JoinUndoneCopyWith<$Res> {
  _$CommunityState_JoinUndoneCopyWithImpl(this._self, this._then);

  final CommunityState_JoinUndone _self;
  final $Res Function(CommunityState_JoinUndone) _then;

/// Create a copy of CommunityState
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? limit = freezed,Object? max = freezed,}) {
  return _then(CommunityState_JoinUndone(
limit: freezed == limit ? _self.limit : limit // ignore: cast_nullable_to_non_nullable
as JoinLimit?,max: freezed == max ? _self.max : max // ignore: cast_nullable_to_non_nullable
as int?,
  ));
}


}

/// @nodoc


class CommunityState_Removed extends CommunityState {
  const CommunityState_Removed({required this.byOperator}): super._();
  

/// Done by the server's operator, not by the owner or an admin.
 final  bool byOperator;

/// Create a copy of CommunityState
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityState_RemovedCopyWith<CommunityState_Removed> get copyWith => _$CommunityState_RemovedCopyWithImpl<CommunityState_Removed>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityState_Removed&&(identical(other.byOperator, byOperator) || other.byOperator == byOperator));
}


@override
int get hashCode {
    return Object.hash(runtimeType,byOperator);
}

@override
String toString() {
    return 'CommunityState.removed(byOperator: $byOperator)';
}


}

/// @nodoc
abstract mixin class $CommunityState_RemovedCopyWith<$Res> implements $CommunityStateCopyWith<$Res> {
  factory $CommunityState_RemovedCopyWith(CommunityState_Removed value, $Res Function(CommunityState_Removed) _then) = _$CommunityState_RemovedCopyWithImpl;
@useResult
$Res call({
 bool byOperator
});




}
/// @nodoc
class _$CommunityState_RemovedCopyWithImpl<$Res>
    implements $CommunityState_RemovedCopyWith<$Res> {
  _$CommunityState_RemovedCopyWithImpl(this._self, this._then);

  final CommunityState_Removed _self;
  final $Res Function(CommunityState_Removed) _then;

/// Create a copy of CommunityState
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? byOperator = null,}) {
  return _then(CommunityState_Removed(
byOperator: null == byOperator ? _self.byOperator : byOperator // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class CommunityState_Banned extends CommunityState {
  const CommunityState_Banned({required this.byOperator}): super._();
  

/// Done by the server's operator, not by the owner or an admin.
 final  bool byOperator;

/// Create a copy of CommunityState
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityState_BannedCopyWith<CommunityState_Banned> get copyWith => _$CommunityState_BannedCopyWithImpl<CommunityState_Banned>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityState_Banned&&(identical(other.byOperator, byOperator) || other.byOperator == byOperator));
}


@override
int get hashCode {
    return Object.hash(runtimeType,byOperator);
}

@override
String toString() {
    return 'CommunityState.banned(byOperator: $byOperator)';
}


}

/// @nodoc
abstract mixin class $CommunityState_BannedCopyWith<$Res> implements $CommunityStateCopyWith<$Res> {
  factory $CommunityState_BannedCopyWith(CommunityState_Banned value, $Res Function(CommunityState_Banned) _then) = _$CommunityState_BannedCopyWithImpl;
@useResult
$Res call({
 bool byOperator
});




}
/// @nodoc
class _$CommunityState_BannedCopyWithImpl<$Res>
    implements $CommunityState_BannedCopyWith<$Res> {
  _$CommunityState_BannedCopyWithImpl(this._self, this._then);

  final CommunityState_Banned _self;
  final $Res Function(CommunityState_Banned) _then;

/// Create a copy of CommunityState
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? byOperator = null,}) {
  return _then(CommunityState_Banned(
byOperator: null == byOperator ? _self.byOperator : byOperator // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class CommunityState_Dissolved extends CommunityState {
  const CommunityState_Dissolved({required this.atMs}): super._();
  

/// When, milliseconds since the Unix epoch.
 final  PlatformInt64 atMs;

/// Create a copy of CommunityState
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityState_DissolvedCopyWith<CommunityState_Dissolved> get copyWith => _$CommunityState_DissolvedCopyWithImpl<CommunityState_Dissolved>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityState_Dissolved&&(identical(other.atMs, atMs) || other.atMs == atMs));
}


@override
int get hashCode {
    return Object.hash(runtimeType,atMs);
}

@override
String toString() {
    return 'CommunityState.dissolved(atMs: $atMs)';
}


}

/// @nodoc
abstract mixin class $CommunityState_DissolvedCopyWith<$Res> implements $CommunityStateCopyWith<$Res> {
  factory $CommunityState_DissolvedCopyWith(CommunityState_Dissolved value, $Res Function(CommunityState_Dissolved) _then) = _$CommunityState_DissolvedCopyWithImpl;
@useResult
$Res call({
 PlatformInt64 atMs
});




}
/// @nodoc
class _$CommunityState_DissolvedCopyWithImpl<$Res>
    implements $CommunityState_DissolvedCopyWith<$Res> {
  _$CommunityState_DissolvedCopyWithImpl(this._self, this._then);

  final CommunityState_Dissolved _self;
  final $Res Function(CommunityState_Dissolved) _then;

/// Create a copy of CommunityState
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? atMs = null,}) {
  return _then(CommunityState_Dissolved(
atMs: null == atMs ? _self.atMs : atMs // ignore: cast_nullable_to_non_nullable
as PlatformInt64,
  ));
}


}

/// @nodoc
mixin _$HistoryAccess {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is HistoryAccess);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'HistoryAccess()';
}


}

/// @nodoc
class $HistoryAccessCopyWith<$Res>  {
$HistoryAccessCopyWith(HistoryAccess _, $Res Function(HistoryAccess) __);
}


/// Adds pattern-matching-related methods to [HistoryAccess].
extension HistoryAccessPatterns on HistoryAccess {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( HistoryAccess_Full value)?  full,TResult Function( HistoryAccess_SinceJoined value)?  sinceJoined,required TResult orElse(),}){
final _that = this;
switch (_that) {
case HistoryAccess_Full() when full != null:
return full(_that);case HistoryAccess_SinceJoined() when sinceJoined != null:
return sinceJoined(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( HistoryAccess_Full value)  full,required TResult Function( HistoryAccess_SinceJoined value)  sinceJoined,}){
final _that = this;
switch (_that) {
case HistoryAccess_Full():
return full(_that);case HistoryAccess_SinceJoined():
return sinceJoined(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( HistoryAccess_Full value)?  full,TResult? Function( HistoryAccess_SinceJoined value)?  sinceJoined,}){
final _that = this;
switch (_that) {
case HistoryAccess_Full() when full != null:
return full(_that);case HistoryAccess_SinceJoined() when sinceJoined != null:
return sinceJoined(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  full,TResult Function( PlatformInt64? joinedAtMs,  SinceJoinedReason reason)?  sinceJoined,required TResult orElse(),}) {final _that = this;
switch (_that) {
case HistoryAccess_Full() when full != null:
return full();case HistoryAccess_SinceJoined() when sinceJoined != null:
return sinceJoined(_that.joinedAtMs,_that.reason);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  full,required TResult Function( PlatformInt64? joinedAtMs,  SinceJoinedReason reason)  sinceJoined,}) {final _that = this;
switch (_that) {
case HistoryAccess_Full():
return full();case HistoryAccess_SinceJoined():
return sinceJoined(_that.joinedAtMs,_that.reason);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  full,TResult? Function( PlatformInt64? joinedAtMs,  SinceJoinedReason reason)?  sinceJoined,}) {final _that = this;
switch (_that) {
case HistoryAccess_Full() when full != null:
return full();case HistoryAccess_SinceJoined() when sinceJoined != null:
return sinceJoined(_that.joinedAtMs,_that.reason);case _:
  return null;

}
}

}

/// @nodoc


class HistoryAccess_Full extends HistoryAccess {
  const HistoryAccess_Full(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is HistoryAccess_Full);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'HistoryAccess.full()';
}


}




/// @nodoc


class HistoryAccess_SinceJoined extends HistoryAccess {
  const HistoryAccess_SinceJoined({this.joinedAtMs, required this.reason}): super._();
  

/// When the member joined, milliseconds since the Unix epoch.
 final  PlatformInt64? joinedAtMs;
/// Why.
 final  SinceJoinedReason reason;

/// Create a copy of HistoryAccess
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$HistoryAccess_SinceJoinedCopyWith<HistoryAccess_SinceJoined> get copyWith => _$HistoryAccess_SinceJoinedCopyWithImpl<HistoryAccess_SinceJoined>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is HistoryAccess_SinceJoined&&(identical(other.joinedAtMs, joinedAtMs) || other.joinedAtMs == joinedAtMs)&&(identical(other.reason, reason) || other.reason == reason));
}


@override
int get hashCode {
    return Object.hash(runtimeType,joinedAtMs,reason);
}

@override
String toString() {
    return 'HistoryAccess.sinceJoined(joinedAtMs: $joinedAtMs, reason: $reason)';
}


}

/// @nodoc
abstract mixin class $HistoryAccess_SinceJoinedCopyWith<$Res> implements $HistoryAccessCopyWith<$Res> {
  factory $HistoryAccess_SinceJoinedCopyWith(HistoryAccess_SinceJoined value, $Res Function(HistoryAccess_SinceJoined) _then) = _$HistoryAccess_SinceJoinedCopyWithImpl;
@useResult
$Res call({
 PlatformInt64? joinedAtMs, SinceJoinedReason reason
});




}
/// @nodoc
class _$HistoryAccess_SinceJoinedCopyWithImpl<$Res>
    implements $HistoryAccess_SinceJoinedCopyWith<$Res> {
  _$HistoryAccess_SinceJoinedCopyWithImpl(this._self, this._then);

  final HistoryAccess_SinceJoined _self;
  final $Res Function(HistoryAccess_SinceJoined) _then;

/// Create a copy of HistoryAccess
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? joinedAtMs = freezed,Object? reason = null,}) {
  return _then(HistoryAccess_SinceJoined(
joinedAtMs: freezed == joinedAtMs ? _self.joinedAtMs : joinedAtMs // ignore: cast_nullable_to_non_nullable
as PlatformInt64?,reason: null == reason ? _self.reason : reason // ignore: cast_nullable_to_non_nullable
as SinceJoinedReason,
  ));
}


}

/// @nodoc
mixin _$MemberListDiff {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MemberListDiff);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'MemberListDiff()';
}


}

/// @nodoc
class $MemberListDiffCopyWith<$Res>  {
$MemberListDiffCopyWith(MemberListDiff _, $Res Function(MemberListDiff) __);
}


/// Adds pattern-matching-related methods to [MemberListDiff].
extension MemberListDiffPatterns on MemberListDiff {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( MemberListDiff_Reset value)?  reset,TResult Function( MemberListDiff_Insert value)?  insert,TResult Function( MemberListDiff_Update value)?  update,TResult Function( MemberListDiff_Remove value)?  remove,required TResult orElse(),}){
final _that = this;
switch (_that) {
case MemberListDiff_Reset() when reset != null:
return reset(_that);case MemberListDiff_Insert() when insert != null:
return insert(_that);case MemberListDiff_Update() when update != null:
return update(_that);case MemberListDiff_Remove() when remove != null:
return remove(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( MemberListDiff_Reset value)  reset,required TResult Function( MemberListDiff_Insert value)  insert,required TResult Function( MemberListDiff_Update value)  update,required TResult Function( MemberListDiff_Remove value)  remove,}){
final _that = this;
switch (_that) {
case MemberListDiff_Reset():
return reset(_that);case MemberListDiff_Insert():
return insert(_that);case MemberListDiff_Update():
return update(_that);case MemberListDiff_Remove():
return remove(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( MemberListDiff_Reset value)?  reset,TResult? Function( MemberListDiff_Insert value)?  insert,TResult? Function( MemberListDiff_Update value)?  update,TResult? Function( MemberListDiff_Remove value)?  remove,}){
final _that = this;
switch (_that) {
case MemberListDiff_Reset() when reset != null:
return reset(_that);case MemberListDiff_Insert() when insert != null:
return insert(_that);case MemberListDiff_Update() when update != null:
return update(_that);case MemberListDiff_Remove() when remove != null:
return remove(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( List<MemberEntry> items)?  reset,TResult Function( int index,  MemberEntry item)?  insert,TResult Function( int index,  MemberEntry item)?  update,TResult Function( int index)?  remove,required TResult orElse(),}) {final _that = this;
switch (_that) {
case MemberListDiff_Reset() when reset != null:
return reset(_that.items);case MemberListDiff_Insert() when insert != null:
return insert(_that.index,_that.item);case MemberListDiff_Update() when update != null:
return update(_that.index,_that.item);case MemberListDiff_Remove() when remove != null:
return remove(_that.index);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( List<MemberEntry> items)  reset,required TResult Function( int index,  MemberEntry item)  insert,required TResult Function( int index,  MemberEntry item)  update,required TResult Function( int index)  remove,}) {final _that = this;
switch (_that) {
case MemberListDiff_Reset():
return reset(_that.items);case MemberListDiff_Insert():
return insert(_that.index,_that.item);case MemberListDiff_Update():
return update(_that.index,_that.item);case MemberListDiff_Remove():
return remove(_that.index);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( List<MemberEntry> items)?  reset,TResult? Function( int index,  MemberEntry item)?  insert,TResult? Function( int index,  MemberEntry item)?  update,TResult? Function( int index)?  remove,}) {final _that = this;
switch (_that) {
case MemberListDiff_Reset() when reset != null:
return reset(_that.items);case MemberListDiff_Insert() when insert != null:
return insert(_that.index,_that.item);case MemberListDiff_Update() when update != null:
return update(_that.index,_that.item);case MemberListDiff_Remove() when remove != null:
return remove(_that.index);case _:
  return null;

}
}

}

/// @nodoc


class MemberListDiff_Reset extends MemberListDiff {
  const MemberListDiff_Reset({required  List<MemberEntry> items}): _items = items,super._();
  

/// Every member, in order.
 final  List<MemberEntry> _items;
/// Every member, in order.
 List<MemberEntry> get items {
  if (_items is EqualUnmodifiableListView) return _items;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_items);
}


/// Create a copy of MemberListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MemberListDiff_ResetCopyWith<MemberListDiff_Reset> get copyWith => _$MemberListDiff_ResetCopyWithImpl<MemberListDiff_Reset>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MemberListDiff_Reset&&const DeepCollectionEquality().equals(other.items, _items));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_items));
}

@override
String toString() {
    return 'MemberListDiff.reset(items: $items)';
}


}

/// @nodoc
abstract mixin class $MemberListDiff_ResetCopyWith<$Res> implements $MemberListDiffCopyWith<$Res> {
  factory $MemberListDiff_ResetCopyWith(MemberListDiff_Reset value, $Res Function(MemberListDiff_Reset) _then) = _$MemberListDiff_ResetCopyWithImpl;
@useResult
$Res call({
 List<MemberEntry> items
});




}
/// @nodoc
class _$MemberListDiff_ResetCopyWithImpl<$Res>
    implements $MemberListDiff_ResetCopyWith<$Res> {
  _$MemberListDiff_ResetCopyWithImpl(this._self, this._then);

  final MemberListDiff_Reset _self;
  final $Res Function(MemberListDiff_Reset) _then;

/// Create a copy of MemberListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? items = null,}) {
  return _then(MemberListDiff_Reset(
items: null == items ? _self._items : items // ignore: cast_nullable_to_non_nullable
as List<MemberEntry>,
  ));
}


}

/// @nodoc


class MemberListDiff_Insert extends MemberListDiff {
  const MemberListDiff_Insert({required this.index, required this.item}): super._();
  

/// Position in the list as it is after the changes before this one.
 final  int index;
/// The new member.
 final  MemberEntry item;

/// Create a copy of MemberListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MemberListDiff_InsertCopyWith<MemberListDiff_Insert> get copyWith => _$MemberListDiff_InsertCopyWithImpl<MemberListDiff_Insert>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MemberListDiff_Insert&&(identical(other.index, index) || other.index == index)&&(identical(other.item, item) || other.item == item));
}


@override
int get hashCode {
    return Object.hash(runtimeType,index,item);
}

@override
String toString() {
    return 'MemberListDiff.insert(index: $index, item: $item)';
}


}

/// @nodoc
abstract mixin class $MemberListDiff_InsertCopyWith<$Res> implements $MemberListDiffCopyWith<$Res> {
  factory $MemberListDiff_InsertCopyWith(MemberListDiff_Insert value, $Res Function(MemberListDiff_Insert) _then) = _$MemberListDiff_InsertCopyWithImpl;
@useResult
$Res call({
 int index, MemberEntry item
});




}
/// @nodoc
class _$MemberListDiff_InsertCopyWithImpl<$Res>
    implements $MemberListDiff_InsertCopyWith<$Res> {
  _$MemberListDiff_InsertCopyWithImpl(this._self, this._then);

  final MemberListDiff_Insert _self;
  final $Res Function(MemberListDiff_Insert) _then;

/// Create a copy of MemberListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? index = null,Object? item = null,}) {
  return _then(MemberListDiff_Insert(
index: null == index ? _self.index : index // ignore: cast_nullable_to_non_nullable
as int,item: null == item ? _self.item : item // ignore: cast_nullable_to_non_nullable
as MemberEntry,
  ));
}


}

/// @nodoc


class MemberListDiff_Update extends MemberListDiff {
  const MemberListDiff_Update({required this.index, required this.item}): super._();
  

/// Position in the list as it is after the changes before this one.
 final  int index;
/// The member as it is now.
 final  MemberEntry item;

/// Create a copy of MemberListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MemberListDiff_UpdateCopyWith<MemberListDiff_Update> get copyWith => _$MemberListDiff_UpdateCopyWithImpl<MemberListDiff_Update>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MemberListDiff_Update&&(identical(other.index, index) || other.index == index)&&(identical(other.item, item) || other.item == item));
}


@override
int get hashCode {
    return Object.hash(runtimeType,index,item);
}

@override
String toString() {
    return 'MemberListDiff.update(index: $index, item: $item)';
}


}

/// @nodoc
abstract mixin class $MemberListDiff_UpdateCopyWith<$Res> implements $MemberListDiffCopyWith<$Res> {
  factory $MemberListDiff_UpdateCopyWith(MemberListDiff_Update value, $Res Function(MemberListDiff_Update) _then) = _$MemberListDiff_UpdateCopyWithImpl;
@useResult
$Res call({
 int index, MemberEntry item
});




}
/// @nodoc
class _$MemberListDiff_UpdateCopyWithImpl<$Res>
    implements $MemberListDiff_UpdateCopyWith<$Res> {
  _$MemberListDiff_UpdateCopyWithImpl(this._self, this._then);

  final MemberListDiff_Update _self;
  final $Res Function(MemberListDiff_Update) _then;

/// Create a copy of MemberListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? index = null,Object? item = null,}) {
  return _then(MemberListDiff_Update(
index: null == index ? _self.index : index // ignore: cast_nullable_to_non_nullable
as int,item: null == item ? _self.item : item // ignore: cast_nullable_to_non_nullable
as MemberEntry,
  ));
}


}

/// @nodoc


class MemberListDiff_Remove extends MemberListDiff {
  const MemberListDiff_Remove({required this.index}): super._();
  

/// Position in the list as it is after the changes before this one.
 final  int index;

/// Create a copy of MemberListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$MemberListDiff_RemoveCopyWith<MemberListDiff_Remove> get copyWith => _$MemberListDiff_RemoveCopyWithImpl<MemberListDiff_Remove>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is MemberListDiff_Remove&&(identical(other.index, index) || other.index == index));
}


@override
int get hashCode {
    return Object.hash(runtimeType,index);
}

@override
String toString() {
    return 'MemberListDiff.remove(index: $index)';
}


}

/// @nodoc
abstract mixin class $MemberListDiff_RemoveCopyWith<$Res> implements $MemberListDiffCopyWith<$Res> {
  factory $MemberListDiff_RemoveCopyWith(MemberListDiff_Remove value, $Res Function(MemberListDiff_Remove) _then) = _$MemberListDiff_RemoveCopyWithImpl;
@useResult
$Res call({
 int index
});




}
/// @nodoc
class _$MemberListDiff_RemoveCopyWithImpl<$Res>
    implements $MemberListDiff_RemoveCopyWith<$Res> {
  _$MemberListDiff_RemoveCopyWithImpl(this._self, this._then);

  final MemberListDiff_Remove _self;
  final $Res Function(MemberListDiff_Remove) _then;

/// Create a copy of MemberListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? index = null,}) {
  return _then(MemberListDiff_Remove(
index: null == index ? _self.index : index // ignore: cast_nullable_to_non_nullable
as int,
  ));
}


}

/// @nodoc
mixin _$WaitingListDiff {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is WaitingListDiff);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'WaitingListDiff()';
}


}

/// @nodoc
class $WaitingListDiffCopyWith<$Res>  {
$WaitingListDiffCopyWith(WaitingListDiff _, $Res Function(WaitingListDiff) __);
}


/// Adds pattern-matching-related methods to [WaitingListDiff].
extension WaitingListDiffPatterns on WaitingListDiff {
/// A variant of `map` that fallback to returning `orElse`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( WaitingListDiff_Reset value)?  reset,TResult Function( WaitingListDiff_Insert value)?  insert,TResult Function( WaitingListDiff_Update value)?  update,TResult Function( WaitingListDiff_Remove value)?  remove,required TResult orElse(),}){
final _that = this;
switch (_that) {
case WaitingListDiff_Reset() when reset != null:
return reset(_that);case WaitingListDiff_Insert() when insert != null:
return insert(_that);case WaitingListDiff_Update() when update != null:
return update(_that);case WaitingListDiff_Remove() when remove != null:
return remove(_that);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// Callbacks receives the raw object, upcasted.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case final Subclass2 value:
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( WaitingListDiff_Reset value)  reset,required TResult Function( WaitingListDiff_Insert value)  insert,required TResult Function( WaitingListDiff_Update value)  update,required TResult Function( WaitingListDiff_Remove value)  remove,}){
final _that = this;
switch (_that) {
case WaitingListDiff_Reset():
return reset(_that);case WaitingListDiff_Insert():
return insert(_that);case WaitingListDiff_Update():
return update(_that);case WaitingListDiff_Remove():
return remove(_that);}
}
/// A variant of `map` that fallback to returning `null`.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case final Subclass value:
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( WaitingListDiff_Reset value)?  reset,TResult? Function( WaitingListDiff_Insert value)?  insert,TResult? Function( WaitingListDiff_Update value)?  update,TResult? Function( WaitingListDiff_Remove value)?  remove,}){
final _that = this;
switch (_that) {
case WaitingListDiff_Reset() when reset != null:
return reset(_that);case WaitingListDiff_Insert() when insert != null:
return insert(_that);case WaitingListDiff_Update() when update != null:
return update(_that);case WaitingListDiff_Remove() when remove != null:
return remove(_that);case _:
  return null;

}
}
/// A variant of `when` that fallback to an `orElse` callback.
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return orElse();
/// }
/// ```

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( List<WaitingMember> items)?  reset,TResult Function( int index,  WaitingMember item)?  insert,TResult Function( int index,  WaitingMember item)?  update,TResult Function( int index)?  remove,required TResult orElse(),}) {final _that = this;
switch (_that) {
case WaitingListDiff_Reset() when reset != null:
return reset(_that.items);case WaitingListDiff_Insert() when insert != null:
return insert(_that.index,_that.item);case WaitingListDiff_Update() when update != null:
return update(_that.index,_that.item);case WaitingListDiff_Remove() when remove != null:
return remove(_that.index);case _:
  return orElse();

}
}
/// A `switch`-like method, using callbacks.
///
/// As opposed to `map`, this offers destructuring.
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case Subclass2(:final field2):
///     return ...;
/// }
/// ```

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( List<WaitingMember> items)  reset,required TResult Function( int index,  WaitingMember item)  insert,required TResult Function( int index,  WaitingMember item)  update,required TResult Function( int index)  remove,}) {final _that = this;
switch (_that) {
case WaitingListDiff_Reset():
return reset(_that.items);case WaitingListDiff_Insert():
return insert(_that.index,_that.item);case WaitingListDiff_Update():
return update(_that.index,_that.item);case WaitingListDiff_Remove():
return remove(_that.index);}
}
/// A variant of `when` that fallback to returning `null`
///
/// It is equivalent to doing:
/// ```dart
/// switch (sealedClass) {
///   case Subclass(:final field):
///     return ...;
///   case _:
///     return null;
/// }
/// ```

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( List<WaitingMember> items)?  reset,TResult? Function( int index,  WaitingMember item)?  insert,TResult? Function( int index,  WaitingMember item)?  update,TResult? Function( int index)?  remove,}) {final _that = this;
switch (_that) {
case WaitingListDiff_Reset() when reset != null:
return reset(_that.items);case WaitingListDiff_Insert() when insert != null:
return insert(_that.index,_that.item);case WaitingListDiff_Update() when update != null:
return update(_that.index,_that.item);case WaitingListDiff_Remove() when remove != null:
return remove(_that.index);case _:
  return null;

}
}

}

/// @nodoc


class WaitingListDiff_Reset extends WaitingListDiff {
  const WaitingListDiff_Reset({required  List<WaitingMember> items}): _items = items,super._();
  

/// Every waiting member, in order.
 final  List<WaitingMember> _items;
/// Every waiting member, in order.
 List<WaitingMember> get items {
  if (_items is EqualUnmodifiableListView) return _items;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_items);
}


/// Create a copy of WaitingListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$WaitingListDiff_ResetCopyWith<WaitingListDiff_Reset> get copyWith => _$WaitingListDiff_ResetCopyWithImpl<WaitingListDiff_Reset>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is WaitingListDiff_Reset&&const DeepCollectionEquality().equals(other.items, _items));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_items));
}

@override
String toString() {
    return 'WaitingListDiff.reset(items: $items)';
}


}

/// @nodoc
abstract mixin class $WaitingListDiff_ResetCopyWith<$Res> implements $WaitingListDiffCopyWith<$Res> {
  factory $WaitingListDiff_ResetCopyWith(WaitingListDiff_Reset value, $Res Function(WaitingListDiff_Reset) _then) = _$WaitingListDiff_ResetCopyWithImpl;
@useResult
$Res call({
 List<WaitingMember> items
});




}
/// @nodoc
class _$WaitingListDiff_ResetCopyWithImpl<$Res>
    implements $WaitingListDiff_ResetCopyWith<$Res> {
  _$WaitingListDiff_ResetCopyWithImpl(this._self, this._then);

  final WaitingListDiff_Reset _self;
  final $Res Function(WaitingListDiff_Reset) _then;

/// Create a copy of WaitingListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? items = null,}) {
  return _then(WaitingListDiff_Reset(
items: null == items ? _self._items : items // ignore: cast_nullable_to_non_nullable
as List<WaitingMember>,
  ));
}


}

/// @nodoc


class WaitingListDiff_Insert extends WaitingListDiff {
  const WaitingListDiff_Insert({required this.index, required this.item}): super._();
  

/// Position in the list as it is after the changes before this one.
 final  int index;
/// The new entry.
 final  WaitingMember item;

/// Create a copy of WaitingListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$WaitingListDiff_InsertCopyWith<WaitingListDiff_Insert> get copyWith => _$WaitingListDiff_InsertCopyWithImpl<WaitingListDiff_Insert>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is WaitingListDiff_Insert&&(identical(other.index, index) || other.index == index)&&(identical(other.item, item) || other.item == item));
}


@override
int get hashCode {
    return Object.hash(runtimeType,index,item);
}

@override
String toString() {
    return 'WaitingListDiff.insert(index: $index, item: $item)';
}


}

/// @nodoc
abstract mixin class $WaitingListDiff_InsertCopyWith<$Res> implements $WaitingListDiffCopyWith<$Res> {
  factory $WaitingListDiff_InsertCopyWith(WaitingListDiff_Insert value, $Res Function(WaitingListDiff_Insert) _then) = _$WaitingListDiff_InsertCopyWithImpl;
@useResult
$Res call({
 int index, WaitingMember item
});




}
/// @nodoc
class _$WaitingListDiff_InsertCopyWithImpl<$Res>
    implements $WaitingListDiff_InsertCopyWith<$Res> {
  _$WaitingListDiff_InsertCopyWithImpl(this._self, this._then);

  final WaitingListDiff_Insert _self;
  final $Res Function(WaitingListDiff_Insert) _then;

/// Create a copy of WaitingListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? index = null,Object? item = null,}) {
  return _then(WaitingListDiff_Insert(
index: null == index ? _self.index : index // ignore: cast_nullable_to_non_nullable
as int,item: null == item ? _self.item : item // ignore: cast_nullable_to_non_nullable
as WaitingMember,
  ));
}


}

/// @nodoc


class WaitingListDiff_Update extends WaitingListDiff {
  const WaitingListDiff_Update({required this.index, required this.item}): super._();
  

/// Position in the list as it is after the changes before this one.
 final  int index;
/// The entry as it is now.
 final  WaitingMember item;

/// Create a copy of WaitingListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$WaitingListDiff_UpdateCopyWith<WaitingListDiff_Update> get copyWith => _$WaitingListDiff_UpdateCopyWithImpl<WaitingListDiff_Update>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is WaitingListDiff_Update&&(identical(other.index, index) || other.index == index)&&(identical(other.item, item) || other.item == item));
}


@override
int get hashCode {
    return Object.hash(runtimeType,index,item);
}

@override
String toString() {
    return 'WaitingListDiff.update(index: $index, item: $item)';
}


}

/// @nodoc
abstract mixin class $WaitingListDiff_UpdateCopyWith<$Res> implements $WaitingListDiffCopyWith<$Res> {
  factory $WaitingListDiff_UpdateCopyWith(WaitingListDiff_Update value, $Res Function(WaitingListDiff_Update) _then) = _$WaitingListDiff_UpdateCopyWithImpl;
@useResult
$Res call({
 int index, WaitingMember item
});




}
/// @nodoc
class _$WaitingListDiff_UpdateCopyWithImpl<$Res>
    implements $WaitingListDiff_UpdateCopyWith<$Res> {
  _$WaitingListDiff_UpdateCopyWithImpl(this._self, this._then);

  final WaitingListDiff_Update _self;
  final $Res Function(WaitingListDiff_Update) _then;

/// Create a copy of WaitingListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? index = null,Object? item = null,}) {
  return _then(WaitingListDiff_Update(
index: null == index ? _self.index : index // ignore: cast_nullable_to_non_nullable
as int,item: null == item ? _self.item : item // ignore: cast_nullable_to_non_nullable
as WaitingMember,
  ));
}


}

/// @nodoc


class WaitingListDiff_Remove extends WaitingListDiff {
  const WaitingListDiff_Remove({required this.index}): super._();
  

/// Position in the list as it is after the changes before this one.
 final  int index;

/// Create a copy of WaitingListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$WaitingListDiff_RemoveCopyWith<WaitingListDiff_Remove> get copyWith => _$WaitingListDiff_RemoveCopyWithImpl<WaitingListDiff_Remove>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is WaitingListDiff_Remove&&(identical(other.index, index) || other.index == index));
}


@override
int get hashCode {
    return Object.hash(runtimeType,index);
}

@override
String toString() {
    return 'WaitingListDiff.remove(index: $index)';
}


}

/// @nodoc
abstract mixin class $WaitingListDiff_RemoveCopyWith<$Res> implements $WaitingListDiffCopyWith<$Res> {
  factory $WaitingListDiff_RemoveCopyWith(WaitingListDiff_Remove value, $Res Function(WaitingListDiff_Remove) _then) = _$WaitingListDiff_RemoveCopyWithImpl;
@useResult
$Res call({
 int index
});




}
/// @nodoc
class _$WaitingListDiff_RemoveCopyWithImpl<$Res>
    implements $WaitingListDiff_RemoveCopyWith<$Res> {
  _$WaitingListDiff_RemoveCopyWithImpl(this._self, this._then);

  final WaitingListDiff_Remove _self;
  final $Res Function(WaitingListDiff_Remove) _then;

/// Create a copy of WaitingListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? index = null,}) {
  return _then(WaitingListDiff_Remove(
index: null == index ? _self.index : index // ignore: cast_nullable_to_non_nullable
as int,
  ));
}


}

// dart format on
