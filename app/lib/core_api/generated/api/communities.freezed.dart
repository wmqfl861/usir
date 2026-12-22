// SPDX-License-Identifier: AGPL-3.0-only

// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint, type=warning, deprecated_member_use, deprecated_member_use_from_same_package
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'communities.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$CommunityListDiff {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityListDiff);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'CommunityListDiff()';
}


}

/// @nodoc
class $CommunityListDiffCopyWith<$Res>  {
$CommunityListDiffCopyWith(CommunityListDiff _, $Res Function(CommunityListDiff) __);
}


/// Adds pattern-matching-related methods to [CommunityListDiff].
extension CommunityListDiffPatterns on CommunityListDiff {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( CommunityListDiff_Reset value)?  reset,TResult Function( CommunityListDiff_Insert value)?  insert,TResult Function( CommunityListDiff_Update value)?  update,TResult Function( CommunityListDiff_Remove value)?  remove,required TResult orElse(),}){
final _that = this;
switch (_that) {
case CommunityListDiff_Reset() when reset != null:
return reset(_that);case CommunityListDiff_Insert() when insert != null:
return insert(_that);case CommunityListDiff_Update() when update != null:
return update(_that);case CommunityListDiff_Remove() when remove != null:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( CommunityListDiff_Reset value)  reset,required TResult Function( CommunityListDiff_Insert value)  insert,required TResult Function( CommunityListDiff_Update value)  update,required TResult Function( CommunityListDiff_Remove value)  remove,}){
final _that = this;
switch (_that) {
case CommunityListDiff_Reset():
return reset(_that);case CommunityListDiff_Insert():
return insert(_that);case CommunityListDiff_Update():
return update(_that);case CommunityListDiff_Remove():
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( CommunityListDiff_Reset value)?  reset,TResult? Function( CommunityListDiff_Insert value)?  insert,TResult? Function( CommunityListDiff_Update value)?  update,TResult? Function( CommunityListDiff_Remove value)?  remove,}){
final _that = this;
switch (_that) {
case CommunityListDiff_Reset() when reset != null:
return reset(_that);case CommunityListDiff_Insert() when insert != null:
return insert(_that);case CommunityListDiff_Update() when update != null:
return update(_that);case CommunityListDiff_Remove() when remove != null:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( List<CommunityView> items)?  reset,TResult Function( int index,  CommunityView item)?  insert,TResult Function( int index,  CommunityView item)?  update,TResult Function( int index)?  remove,required TResult orElse(),}) {final _that = this;
switch (_that) {
case CommunityListDiff_Reset() when reset != null:
return reset(_that.items);case CommunityListDiff_Insert() when insert != null:
return insert(_that.index,_that.item);case CommunityListDiff_Update() when update != null:
return update(_that.index,_that.item);case CommunityListDiff_Remove() when remove != null:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( List<CommunityView> items)  reset,required TResult Function( int index,  CommunityView item)  insert,required TResult Function( int index,  CommunityView item)  update,required TResult Function( int index)  remove,}) {final _that = this;
switch (_that) {
case CommunityListDiff_Reset():
return reset(_that.items);case CommunityListDiff_Insert():
return insert(_that.index,_that.item);case CommunityListDiff_Update():
return update(_that.index,_that.item);case CommunityListDiff_Remove():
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( List<CommunityView> items)?  reset,TResult? Function( int index,  CommunityView item)?  insert,TResult? Function( int index,  CommunityView item)?  update,TResult? Function( int index)?  remove,}) {final _that = this;
switch (_that) {
case CommunityListDiff_Reset() when reset != null:
return reset(_that.items);case CommunityListDiff_Insert() when insert != null:
return insert(_that.index,_that.item);case CommunityListDiff_Update() when update != null:
return update(_that.index,_that.item);case CommunityListDiff_Remove() when remove != null:
return remove(_that.index);case _:
  return null;

}
}

}

/// @nodoc


class CommunityListDiff_Reset extends CommunityListDiff {
  const CommunityListDiff_Reset({required  List<CommunityView> items}): _items = items,super._();
  

/// Every community, in order.
 final  List<CommunityView> _items;
/// Every community, in order.
 List<CommunityView> get items {
  if (_items is EqualUnmodifiableListView) return _items;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_items);
}


/// Create a copy of CommunityListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityListDiff_ResetCopyWith<CommunityListDiff_Reset> get copyWith => _$CommunityListDiff_ResetCopyWithImpl<CommunityListDiff_Reset>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityListDiff_Reset&&const DeepCollectionEquality().equals(other.items, _items));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_items));
}

@override
String toString() {
    return 'CommunityListDiff.reset(items: $items)';
}


}

/// @nodoc
abstract mixin class $CommunityListDiff_ResetCopyWith<$Res> implements $CommunityListDiffCopyWith<$Res> {
  factory $CommunityListDiff_ResetCopyWith(CommunityListDiff_Reset value, $Res Function(CommunityListDiff_Reset) _then) = _$CommunityListDiff_ResetCopyWithImpl;
@useResult
$Res call({
 List<CommunityView> items
});




}
/// @nodoc
class _$CommunityListDiff_ResetCopyWithImpl<$Res>
    implements $CommunityListDiff_ResetCopyWith<$Res> {
  _$CommunityListDiff_ResetCopyWithImpl(this._self, this._then);

  final CommunityListDiff_Reset _self;
  final $Res Function(CommunityListDiff_Reset) _then;

/// Create a copy of CommunityListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? items = null,}) {
  return _then(CommunityListDiff_Reset(
items: null == items ? _self._items : items // ignore: cast_nullable_to_non_nullable
as List<CommunityView>,
  ));
}


}

/// @nodoc


class CommunityListDiff_Insert extends CommunityListDiff {
  const CommunityListDiff_Insert({required this.index, required this.item}): super._();
  

/// Position in the list as it is after the changes before this one.
 final  int index;
/// The new community.
 final  CommunityView item;

/// Create a copy of CommunityListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityListDiff_InsertCopyWith<CommunityListDiff_Insert> get copyWith => _$CommunityListDiff_InsertCopyWithImpl<CommunityListDiff_Insert>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityListDiff_Insert&&(identical(other.index, index) || other.index == index)&&(identical(other.item, item) || other.item == item));
}


@override
int get hashCode {
    return Object.hash(runtimeType,index,item);
}

@override
String toString() {
    return 'CommunityListDiff.insert(index: $index, item: $item)';
}


}

/// @nodoc
abstract mixin class $CommunityListDiff_InsertCopyWith<$Res> implements $CommunityListDiffCopyWith<$Res> {
  factory $CommunityListDiff_InsertCopyWith(CommunityListDiff_Insert value, $Res Function(CommunityListDiff_Insert) _then) = _$CommunityListDiff_InsertCopyWithImpl;
@useResult
$Res call({
 int index, CommunityView item
});




}
/// @nodoc
class _$CommunityListDiff_InsertCopyWithImpl<$Res>
    implements $CommunityListDiff_InsertCopyWith<$Res> {
  _$CommunityListDiff_InsertCopyWithImpl(this._self, this._then);

  final CommunityListDiff_Insert _self;
  final $Res Function(CommunityListDiff_Insert) _then;

/// Create a copy of CommunityListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? index = null,Object? item = null,}) {
  return _then(CommunityListDiff_Insert(
index: null == index ? _self.index : index // ignore: cast_nullable_to_non_nullable
as int,item: null == item ? _self.item : item // ignore: cast_nullable_to_non_nullable
as CommunityView,
  ));
}


}

/// @nodoc


class CommunityListDiff_Update extends CommunityListDiff {
  const CommunityListDiff_Update({required this.index, required this.item}): super._();
  

/// Position in the list as it is after the changes before this one.
 final  int index;
/// The community as it is now.
 final  CommunityView item;

/// Create a copy of CommunityListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityListDiff_UpdateCopyWith<CommunityListDiff_Update> get copyWith => _$CommunityListDiff_UpdateCopyWithImpl<CommunityListDiff_Update>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityListDiff_Update&&(identical(other.index, index) || other.index == index)&&(identical(other.item, item) || other.item == item));
}


@override
int get hashCode {
    return Object.hash(runtimeType,index,item);
}

@override
String toString() {
    return 'CommunityListDiff.update(index: $index, item: $item)';
}


}

/// @nodoc
abstract mixin class $CommunityListDiff_UpdateCopyWith<$Res> implements $CommunityListDiffCopyWith<$Res> {
  factory $CommunityListDiff_UpdateCopyWith(CommunityListDiff_Update value, $Res Function(CommunityListDiff_Update) _then) = _$CommunityListDiff_UpdateCopyWithImpl;
@useResult
$Res call({
 int index, CommunityView item
});




}
/// @nodoc
class _$CommunityListDiff_UpdateCopyWithImpl<$Res>
    implements $CommunityListDiff_UpdateCopyWith<$Res> {
  _$CommunityListDiff_UpdateCopyWithImpl(this._self, this._then);

  final CommunityListDiff_Update _self;
  final $Res Function(CommunityListDiff_Update) _then;

/// Create a copy of CommunityListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? index = null,Object? item = null,}) {
  return _then(CommunityListDiff_Update(
index: null == index ? _self.index : index // ignore: cast_nullable_to_non_nullable
as int,item: null == item ? _self.item : item // ignore: cast_nullable_to_non_nullable
as CommunityView,
  ));
}


}

/// @nodoc


class CommunityListDiff_Remove extends CommunityListDiff {
  const CommunityListDiff_Remove({required this.index}): super._();
  

/// Position in the list as it is after the changes before this one.
 final  int index;

/// Create a copy of CommunityListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityListDiff_RemoveCopyWith<CommunityListDiff_Remove> get copyWith => _$CommunityListDiff_RemoveCopyWithImpl<CommunityListDiff_Remove>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityListDiff_Remove&&(identical(other.index, index) || other.index == index));
}


@override
int get hashCode {
    return Object.hash(runtimeType,index);
}

@override
String toString() {
    return 'CommunityListDiff.remove(index: $index)';
}


}

/// @nodoc
abstract mixin class $CommunityListDiff_RemoveCopyWith<$Res> implements $CommunityListDiffCopyWith<$Res> {
  factory $CommunityListDiff_RemoveCopyWith(CommunityListDiff_Remove value, $Res Function(CommunityListDiff_Remove) _then) = _$CommunityListDiff_RemoveCopyWithImpl;
@useResult
$Res call({
 int index
});




}
/// @nodoc
class _$CommunityListDiff_RemoveCopyWithImpl<$Res>
    implements $CommunityListDiff_RemoveCopyWith<$Res> {
  _$CommunityListDiff_RemoveCopyWithImpl(this._self, this._then);

  final CommunityListDiff_Remove _self;
  final $Res Function(CommunityListDiff_Remove) _then;

/// Create a copy of CommunityListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? index = null,}) {
  return _then(CommunityListDiff_Remove(
index: null == index ? _self.index : index // ignore: cast_nullable_to_non_nullable
as int,
  ));
}


}

// dart format on
