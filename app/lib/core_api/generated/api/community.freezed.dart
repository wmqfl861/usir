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
mixin _$BannedListDiff {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is BannedListDiff);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'BannedListDiff()';
}


}

/// @nodoc
class $BannedListDiffCopyWith<$Res>  {
$BannedListDiffCopyWith(BannedListDiff _, $Res Function(BannedListDiff) __);
}


/// Adds pattern-matching-related methods to [BannedListDiff].
extension BannedListDiffPatterns on BannedListDiff {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( BannedListDiff_Reset value)?  reset,TResult Function( BannedListDiff_Insert value)?  insert,TResult Function( BannedListDiff_Update value)?  update,TResult Function( BannedListDiff_Remove value)?  remove,required TResult orElse(),}){
final _that = this;
switch (_that) {
case BannedListDiff_Reset() when reset != null:
return reset(_that);case BannedListDiff_Insert() when insert != null:
return insert(_that);case BannedListDiff_Update() when update != null:
return update(_that);case BannedListDiff_Remove() when remove != null:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( BannedListDiff_Reset value)  reset,required TResult Function( BannedListDiff_Insert value)  insert,required TResult Function( BannedListDiff_Update value)  update,required TResult Function( BannedListDiff_Remove value)  remove,}){
final _that = this;
switch (_that) {
case BannedListDiff_Reset():
return reset(_that);case BannedListDiff_Insert():
return insert(_that);case BannedListDiff_Update():
return update(_that);case BannedListDiff_Remove():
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( BannedListDiff_Reset value)?  reset,TResult? Function( BannedListDiff_Insert value)?  insert,TResult? Function( BannedListDiff_Update value)?  update,TResult? Function( BannedListDiff_Remove value)?  remove,}){
final _that = this;
switch (_that) {
case BannedListDiff_Reset() when reset != null:
return reset(_that);case BannedListDiff_Insert() when insert != null:
return insert(_that);case BannedListDiff_Update() when update != null:
return update(_that);case BannedListDiff_Remove() when remove != null:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( List<BannedAccount> items)?  reset,TResult Function( int index,  BannedAccount item)?  insert,TResult Function( int index,  BannedAccount item)?  update,TResult Function( int index)?  remove,required TResult orElse(),}) {final _that = this;
switch (_that) {
case BannedListDiff_Reset() when reset != null:
return reset(_that.items);case BannedListDiff_Insert() when insert != null:
return insert(_that.index,_that.item);case BannedListDiff_Update() when update != null:
return update(_that.index,_that.item);case BannedListDiff_Remove() when remove != null:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( List<BannedAccount> items)  reset,required TResult Function( int index,  BannedAccount item)  insert,required TResult Function( int index,  BannedAccount item)  update,required TResult Function( int index)  remove,}) {final _that = this;
switch (_that) {
case BannedListDiff_Reset():
return reset(_that.items);case BannedListDiff_Insert():
return insert(_that.index,_that.item);case BannedListDiff_Update():
return update(_that.index,_that.item);case BannedListDiff_Remove():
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( List<BannedAccount> items)?  reset,TResult? Function( int index,  BannedAccount item)?  insert,TResult? Function( int index,  BannedAccount item)?  update,TResult? Function( int index)?  remove,}) {final _that = this;
switch (_that) {
case BannedListDiff_Reset() when reset != null:
return reset(_that.items);case BannedListDiff_Insert() when insert != null:
return insert(_that.index,_that.item);case BannedListDiff_Update() when update != null:
return update(_that.index,_that.item);case BannedListDiff_Remove() when remove != null:
return remove(_that.index);case _:
  return null;

}
}

}

/// @nodoc


class BannedListDiff_Reset extends BannedListDiff {
  const BannedListDiff_Reset({required  List<BannedAccount> items}): _items = items,super._();
  

/// Every banned account, in order.
 final  List<BannedAccount> _items;
/// Every banned account, in order.
 List<BannedAccount> get items {
  if (_items is EqualUnmodifiableListView) return _items;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_items);
}


/// Create a copy of BannedListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$BannedListDiff_ResetCopyWith<BannedListDiff_Reset> get copyWith => _$BannedListDiff_ResetCopyWithImpl<BannedListDiff_Reset>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is BannedListDiff_Reset&&const DeepCollectionEquality().equals(other.items, _items));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_items));
}

@override
String toString() {
    return 'BannedListDiff.reset(items: $items)';
}


}

/// @nodoc
abstract mixin class $BannedListDiff_ResetCopyWith<$Res> implements $BannedListDiffCopyWith<$Res> {
  factory $BannedListDiff_ResetCopyWith(BannedListDiff_Reset value, $Res Function(BannedListDiff_Reset) _then) = _$BannedListDiff_ResetCopyWithImpl;
@useResult
$Res call({
 List<BannedAccount> items
});




}
/// @nodoc
class _$BannedListDiff_ResetCopyWithImpl<$Res>
    implements $BannedListDiff_ResetCopyWith<$Res> {
  _$BannedListDiff_ResetCopyWithImpl(this._self, this._then);

  final BannedListDiff_Reset _self;
  final $Res Function(BannedListDiff_Reset) _then;

/// Create a copy of BannedListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? items = null,}) {
  return _then(BannedListDiff_Reset(
items: null == items ? _self._items : items // ignore: cast_nullable_to_non_nullable
as List<BannedAccount>,
  ));
}


}

/// @nodoc


class BannedListDiff_Insert extends BannedListDiff {
  const BannedListDiff_Insert({required this.index, required this.item}): super._();
  

/// Position in the list as it is after the changes before this one.
 final  int index;
/// The account now banned.
 final  BannedAccount item;

/// Create a copy of BannedListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$BannedListDiff_InsertCopyWith<BannedListDiff_Insert> get copyWith => _$BannedListDiff_InsertCopyWithImpl<BannedListDiff_Insert>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is BannedListDiff_Insert&&(identical(other.index, index) || other.index == index)&&(identical(other.item, item) || other.item == item));
}


@override
int get hashCode {
    return Object.hash(runtimeType,index,item);
}

@override
String toString() {
    return 'BannedListDiff.insert(index: $index, item: $item)';
}


}

/// @nodoc
abstract mixin class $BannedListDiff_InsertCopyWith<$Res> implements $BannedListDiffCopyWith<$Res> {
  factory $BannedListDiff_InsertCopyWith(BannedListDiff_Insert value, $Res Function(BannedListDiff_Insert) _then) = _$BannedListDiff_InsertCopyWithImpl;
@useResult
$Res call({
 int index, BannedAccount item
});




}
/// @nodoc
class _$BannedListDiff_InsertCopyWithImpl<$Res>
    implements $BannedListDiff_InsertCopyWith<$Res> {
  _$BannedListDiff_InsertCopyWithImpl(this._self, this._then);

  final BannedListDiff_Insert _self;
  final $Res Function(BannedListDiff_Insert) _then;

/// Create a copy of BannedListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? index = null,Object? item = null,}) {
  return _then(BannedListDiff_Insert(
index: null == index ? _self.index : index // ignore: cast_nullable_to_non_nullable
as int,item: null == item ? _self.item : item // ignore: cast_nullable_to_non_nullable
as BannedAccount,
  ));
}


}

/// @nodoc


class BannedListDiff_Update extends BannedListDiff {
  const BannedListDiff_Update({required this.index, required this.item}): super._();
  

/// Position in the list as it is after the changes before this one.
 final  int index;
/// The entry as it is now.
 final  BannedAccount item;

/// Create a copy of BannedListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$BannedListDiff_UpdateCopyWith<BannedListDiff_Update> get copyWith => _$BannedListDiff_UpdateCopyWithImpl<BannedListDiff_Update>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is BannedListDiff_Update&&(identical(other.index, index) || other.index == index)&&(identical(other.item, item) || other.item == item));
}


@override
int get hashCode {
    return Object.hash(runtimeType,index,item);
}

@override
String toString() {
    return 'BannedListDiff.update(index: $index, item: $item)';
}


}

/// @nodoc
abstract mixin class $BannedListDiff_UpdateCopyWith<$Res> implements $BannedListDiffCopyWith<$Res> {
  factory $BannedListDiff_UpdateCopyWith(BannedListDiff_Update value, $Res Function(BannedListDiff_Update) _then) = _$BannedListDiff_UpdateCopyWithImpl;
@useResult
$Res call({
 int index, BannedAccount item
});




}
/// @nodoc
class _$BannedListDiff_UpdateCopyWithImpl<$Res>
    implements $BannedListDiff_UpdateCopyWith<$Res> {
  _$BannedListDiff_UpdateCopyWithImpl(this._self, this._then);

  final BannedListDiff_Update _self;
  final $Res Function(BannedListDiff_Update) _then;

/// Create a copy of BannedListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? index = null,Object? item = null,}) {
  return _then(BannedListDiff_Update(
index: null == index ? _self.index : index // ignore: cast_nullable_to_non_nullable
as int,item: null == item ? _self.item : item // ignore: cast_nullable_to_non_nullable
as BannedAccount,
  ));
}


}

/// @nodoc


class BannedListDiff_Remove extends BannedListDiff {
  const BannedListDiff_Remove({required this.index}): super._();
  

/// Position in the list as it is after the changes before this one.
 final  int index;

/// Create a copy of BannedListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$BannedListDiff_RemoveCopyWith<BannedListDiff_Remove> get copyWith => _$BannedListDiff_RemoveCopyWithImpl<BannedListDiff_Remove>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is BannedListDiff_Remove&&(identical(other.index, index) || other.index == index));
}


@override
int get hashCode {
    return Object.hash(runtimeType,index);
}

@override
String toString() {
    return 'BannedListDiff.remove(index: $index)';
}


}

/// @nodoc
abstract mixin class $BannedListDiff_RemoveCopyWith<$Res> implements $BannedListDiffCopyWith<$Res> {
  factory $BannedListDiff_RemoveCopyWith(BannedListDiff_Remove value, $Res Function(BannedListDiff_Remove) _then) = _$BannedListDiff_RemoveCopyWithImpl;
@useResult
$Res call({
 int index
});




}
/// @nodoc
class _$BannedListDiff_RemoveCopyWithImpl<$Res>
    implements $BannedListDiff_RemoveCopyWith<$Res> {
  _$BannedListDiff_RemoveCopyWithImpl(this._self, this._then);

  final BannedListDiff_Remove _self;
  final $Res Function(BannedListDiff_Remove) _then;

/// Create a copy of BannedListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? index = null,}) {
  return _then(BannedListDiff_Remove(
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
mixin _$CommunityChange {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityChange);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'CommunityChange()';
}


}

/// @nodoc
class $CommunityChangeCopyWith<$Res>  {
$CommunityChangeCopyWith(CommunityChange _, $Res Function(CommunityChange) __);
}


/// Adds pattern-matching-related methods to [CommunityChange].
extension CommunityChangePatterns on CommunityChange {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( CommunityChange_Name value)?  name,TResult Function( CommunityChange_Description value)?  description,TResult Function( CommunityChange_Picture value)?  picture,TResult Function( CommunityChange_JoinMode value)?  joinMode,TResult Function( CommunityChange_Retention value)?  retention,TResult Function( CommunityChange_HistoryVisible value)?  historyVisible,TResult Function( CommunityChange_FileUploaders value)?  fileUploaders,TResult Function( CommunityChange_AddChannel value)?  addChannel,TResult Function( CommunityChange_RenameChannel value)?  renameChannel,TResult Function( CommunityChange_MoveChannel value)?  moveChannel,TResult Function( CommunityChange_RemoveChannel value)?  removeChannel,TResult Function( CommunityChange_MakeAdmin value)?  makeAdmin,TResult Function( CommunityChange_RevokeAdmin value)?  revokeAdmin,TResult Function( CommunityChange_TransferTo value)?  transferTo,TResult Function( CommunityChange_Mute value)?  mute,TResult Function( CommunityChange_Unmute value)?  unmute,TResult Function( CommunityChange_MuteAll value)?  muteAll,TResult Function( CommunityChange_List value)?  list,TResult Function( CommunityChange_Unlist value)?  unlist,TResult Function( CommunityChange_JoinQuestion value)?  joinQuestion,TResult Function( CommunityChange_Dissolve value)?  dissolve,required TResult orElse(),}){
final _that = this;
switch (_that) {
case CommunityChange_Name() when name != null:
return name(_that);case CommunityChange_Description() when description != null:
return description(_that);case CommunityChange_Picture() when picture != null:
return picture(_that);case CommunityChange_JoinMode() when joinMode != null:
return joinMode(_that);case CommunityChange_Retention() when retention != null:
return retention(_that);case CommunityChange_HistoryVisible() when historyVisible != null:
return historyVisible(_that);case CommunityChange_FileUploaders() when fileUploaders != null:
return fileUploaders(_that);case CommunityChange_AddChannel() when addChannel != null:
return addChannel(_that);case CommunityChange_RenameChannel() when renameChannel != null:
return renameChannel(_that);case CommunityChange_MoveChannel() when moveChannel != null:
return moveChannel(_that);case CommunityChange_RemoveChannel() when removeChannel != null:
return removeChannel(_that);case CommunityChange_MakeAdmin() when makeAdmin != null:
return makeAdmin(_that);case CommunityChange_RevokeAdmin() when revokeAdmin != null:
return revokeAdmin(_that);case CommunityChange_TransferTo() when transferTo != null:
return transferTo(_that);case CommunityChange_Mute() when mute != null:
return mute(_that);case CommunityChange_Unmute() when unmute != null:
return unmute(_that);case CommunityChange_MuteAll() when muteAll != null:
return muteAll(_that);case CommunityChange_List() when list != null:
return list(_that);case CommunityChange_Unlist() when unlist != null:
return unlist(_that);case CommunityChange_JoinQuestion() when joinQuestion != null:
return joinQuestion(_that);case CommunityChange_Dissolve() when dissolve != null:
return dissolve(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( CommunityChange_Name value)  name,required TResult Function( CommunityChange_Description value)  description,required TResult Function( CommunityChange_Picture value)  picture,required TResult Function( CommunityChange_JoinMode value)  joinMode,required TResult Function( CommunityChange_Retention value)  retention,required TResult Function( CommunityChange_HistoryVisible value)  historyVisible,required TResult Function( CommunityChange_FileUploaders value)  fileUploaders,required TResult Function( CommunityChange_AddChannel value)  addChannel,required TResult Function( CommunityChange_RenameChannel value)  renameChannel,required TResult Function( CommunityChange_MoveChannel value)  moveChannel,required TResult Function( CommunityChange_RemoveChannel value)  removeChannel,required TResult Function( CommunityChange_MakeAdmin value)  makeAdmin,required TResult Function( CommunityChange_RevokeAdmin value)  revokeAdmin,required TResult Function( CommunityChange_TransferTo value)  transferTo,required TResult Function( CommunityChange_Mute value)  mute,required TResult Function( CommunityChange_Unmute value)  unmute,required TResult Function( CommunityChange_MuteAll value)  muteAll,required TResult Function( CommunityChange_List value)  list,required TResult Function( CommunityChange_Unlist value)  unlist,required TResult Function( CommunityChange_JoinQuestion value)  joinQuestion,required TResult Function( CommunityChange_Dissolve value)  dissolve,}){
final _that = this;
switch (_that) {
case CommunityChange_Name():
return name(_that);case CommunityChange_Description():
return description(_that);case CommunityChange_Picture():
return picture(_that);case CommunityChange_JoinMode():
return joinMode(_that);case CommunityChange_Retention():
return retention(_that);case CommunityChange_HistoryVisible():
return historyVisible(_that);case CommunityChange_FileUploaders():
return fileUploaders(_that);case CommunityChange_AddChannel():
return addChannel(_that);case CommunityChange_RenameChannel():
return renameChannel(_that);case CommunityChange_MoveChannel():
return moveChannel(_that);case CommunityChange_RemoveChannel():
return removeChannel(_that);case CommunityChange_MakeAdmin():
return makeAdmin(_that);case CommunityChange_RevokeAdmin():
return revokeAdmin(_that);case CommunityChange_TransferTo():
return transferTo(_that);case CommunityChange_Mute():
return mute(_that);case CommunityChange_Unmute():
return unmute(_that);case CommunityChange_MuteAll():
return muteAll(_that);case CommunityChange_List():
return list(_that);case CommunityChange_Unlist():
return unlist(_that);case CommunityChange_JoinQuestion():
return joinQuestion(_that);case CommunityChange_Dissolve():
return dissolve(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( CommunityChange_Name value)?  name,TResult? Function( CommunityChange_Description value)?  description,TResult? Function( CommunityChange_Picture value)?  picture,TResult? Function( CommunityChange_JoinMode value)?  joinMode,TResult? Function( CommunityChange_Retention value)?  retention,TResult? Function( CommunityChange_HistoryVisible value)?  historyVisible,TResult? Function( CommunityChange_FileUploaders value)?  fileUploaders,TResult? Function( CommunityChange_AddChannel value)?  addChannel,TResult? Function( CommunityChange_RenameChannel value)?  renameChannel,TResult? Function( CommunityChange_MoveChannel value)?  moveChannel,TResult? Function( CommunityChange_RemoveChannel value)?  removeChannel,TResult? Function( CommunityChange_MakeAdmin value)?  makeAdmin,TResult? Function( CommunityChange_RevokeAdmin value)?  revokeAdmin,TResult? Function( CommunityChange_TransferTo value)?  transferTo,TResult? Function( CommunityChange_Mute value)?  mute,TResult? Function( CommunityChange_Unmute value)?  unmute,TResult? Function( CommunityChange_MuteAll value)?  muteAll,TResult? Function( CommunityChange_List value)?  list,TResult? Function( CommunityChange_Unlist value)?  unlist,TResult? Function( CommunityChange_JoinQuestion value)?  joinQuestion,TResult? Function( CommunityChange_Dissolve value)?  dissolve,}){
final _that = this;
switch (_that) {
case CommunityChange_Name() when name != null:
return name(_that);case CommunityChange_Description() when description != null:
return description(_that);case CommunityChange_Picture() when picture != null:
return picture(_that);case CommunityChange_JoinMode() when joinMode != null:
return joinMode(_that);case CommunityChange_Retention() when retention != null:
return retention(_that);case CommunityChange_HistoryVisible() when historyVisible != null:
return historyVisible(_that);case CommunityChange_FileUploaders() when fileUploaders != null:
return fileUploaders(_that);case CommunityChange_AddChannel() when addChannel != null:
return addChannel(_that);case CommunityChange_RenameChannel() when renameChannel != null:
return renameChannel(_that);case CommunityChange_MoveChannel() when moveChannel != null:
return moveChannel(_that);case CommunityChange_RemoveChannel() when removeChannel != null:
return removeChannel(_that);case CommunityChange_MakeAdmin() when makeAdmin != null:
return makeAdmin(_that);case CommunityChange_RevokeAdmin() when revokeAdmin != null:
return revokeAdmin(_that);case CommunityChange_TransferTo() when transferTo != null:
return transferTo(_that);case CommunityChange_Mute() when mute != null:
return mute(_that);case CommunityChange_Unmute() when unmute != null:
return unmute(_that);case CommunityChange_MuteAll() when muteAll != null:
return muteAll(_that);case CommunityChange_List() when list != null:
return list(_that);case CommunityChange_Unlist() when unlist != null:
return unlist(_that);case CommunityChange_JoinQuestion() when joinQuestion != null:
return joinQuestion(_that);case CommunityChange_Dissolve() when dissolve != null:
return dissolve(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( String name)?  name,TResult Function( String? description)?  description,TResult Function( String? path)?  picture,TResult Function( JoinMode joinMode)?  joinMode,TResult Function( int days)?  retention,TResult Function( bool visible)?  historyVisible,TResult Function( FileUploaders uploaders)?  fileUploaders,TResult Function( String name)?  addChannel,TResult Function( String key,  String name)?  renameChannel,TResult Function( String key,  int position)?  moveChannel,TResult Function( String key)?  removeChannel,TResult Function( String userId)?  makeAdmin,TResult Function( String userId)?  revokeAdmin,TResult Function( String userId)?  transferTo,TResult Function( String userId,  PlatformInt64 untilMs)?  mute,TResult Function( String userId)?  unmute,TResult Function( bool muted)?  muteAll,TResult Function( String category,  List<String> tags,  String lang)?  list,TResult Function()?  unlist,TResult Function( String? question)?  joinQuestion,TResult Function()?  dissolve,required TResult orElse(),}) {final _that = this;
switch (_that) {
case CommunityChange_Name() when name != null:
return name(_that.name);case CommunityChange_Description() when description != null:
return description(_that.description);case CommunityChange_Picture() when picture != null:
return picture(_that.path);case CommunityChange_JoinMode() when joinMode != null:
return joinMode(_that.joinMode);case CommunityChange_Retention() when retention != null:
return retention(_that.days);case CommunityChange_HistoryVisible() when historyVisible != null:
return historyVisible(_that.visible);case CommunityChange_FileUploaders() when fileUploaders != null:
return fileUploaders(_that.uploaders);case CommunityChange_AddChannel() when addChannel != null:
return addChannel(_that.name);case CommunityChange_RenameChannel() when renameChannel != null:
return renameChannel(_that.key,_that.name);case CommunityChange_MoveChannel() when moveChannel != null:
return moveChannel(_that.key,_that.position);case CommunityChange_RemoveChannel() when removeChannel != null:
return removeChannel(_that.key);case CommunityChange_MakeAdmin() when makeAdmin != null:
return makeAdmin(_that.userId);case CommunityChange_RevokeAdmin() when revokeAdmin != null:
return revokeAdmin(_that.userId);case CommunityChange_TransferTo() when transferTo != null:
return transferTo(_that.userId);case CommunityChange_Mute() when mute != null:
return mute(_that.userId,_that.untilMs);case CommunityChange_Unmute() when unmute != null:
return unmute(_that.userId);case CommunityChange_MuteAll() when muteAll != null:
return muteAll(_that.muted);case CommunityChange_List() when list != null:
return list(_that.category,_that.tags,_that.lang);case CommunityChange_Unlist() when unlist != null:
return unlist();case CommunityChange_JoinQuestion() when joinQuestion != null:
return joinQuestion(_that.question);case CommunityChange_Dissolve() when dissolve != null:
return dissolve();case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( String name)  name,required TResult Function( String? description)  description,required TResult Function( String? path)  picture,required TResult Function( JoinMode joinMode)  joinMode,required TResult Function( int days)  retention,required TResult Function( bool visible)  historyVisible,required TResult Function( FileUploaders uploaders)  fileUploaders,required TResult Function( String name)  addChannel,required TResult Function( String key,  String name)  renameChannel,required TResult Function( String key,  int position)  moveChannel,required TResult Function( String key)  removeChannel,required TResult Function( String userId)  makeAdmin,required TResult Function( String userId)  revokeAdmin,required TResult Function( String userId)  transferTo,required TResult Function( String userId,  PlatformInt64 untilMs)  mute,required TResult Function( String userId)  unmute,required TResult Function( bool muted)  muteAll,required TResult Function( String category,  List<String> tags,  String lang)  list,required TResult Function()  unlist,required TResult Function( String? question)  joinQuestion,required TResult Function()  dissolve,}) {final _that = this;
switch (_that) {
case CommunityChange_Name():
return name(_that.name);case CommunityChange_Description():
return description(_that.description);case CommunityChange_Picture():
return picture(_that.path);case CommunityChange_JoinMode():
return joinMode(_that.joinMode);case CommunityChange_Retention():
return retention(_that.days);case CommunityChange_HistoryVisible():
return historyVisible(_that.visible);case CommunityChange_FileUploaders():
return fileUploaders(_that.uploaders);case CommunityChange_AddChannel():
return addChannel(_that.name);case CommunityChange_RenameChannel():
return renameChannel(_that.key,_that.name);case CommunityChange_MoveChannel():
return moveChannel(_that.key,_that.position);case CommunityChange_RemoveChannel():
return removeChannel(_that.key);case CommunityChange_MakeAdmin():
return makeAdmin(_that.userId);case CommunityChange_RevokeAdmin():
return revokeAdmin(_that.userId);case CommunityChange_TransferTo():
return transferTo(_that.userId);case CommunityChange_Mute():
return mute(_that.userId,_that.untilMs);case CommunityChange_Unmute():
return unmute(_that.userId);case CommunityChange_MuteAll():
return muteAll(_that.muted);case CommunityChange_List():
return list(_that.category,_that.tags,_that.lang);case CommunityChange_Unlist():
return unlist();case CommunityChange_JoinQuestion():
return joinQuestion(_that.question);case CommunityChange_Dissolve():
return dissolve();}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( String name)?  name,TResult? Function( String? description)?  description,TResult? Function( String? path)?  picture,TResult? Function( JoinMode joinMode)?  joinMode,TResult? Function( int days)?  retention,TResult? Function( bool visible)?  historyVisible,TResult? Function( FileUploaders uploaders)?  fileUploaders,TResult? Function( String name)?  addChannel,TResult? Function( String key,  String name)?  renameChannel,TResult? Function( String key,  int position)?  moveChannel,TResult? Function( String key)?  removeChannel,TResult? Function( String userId)?  makeAdmin,TResult? Function( String userId)?  revokeAdmin,TResult? Function( String userId)?  transferTo,TResult? Function( String userId,  PlatformInt64 untilMs)?  mute,TResult? Function( String userId)?  unmute,TResult? Function( bool muted)?  muteAll,TResult? Function( String category,  List<String> tags,  String lang)?  list,TResult? Function()?  unlist,TResult? Function( String? question)?  joinQuestion,TResult? Function()?  dissolve,}) {final _that = this;
switch (_that) {
case CommunityChange_Name() when name != null:
return name(_that.name);case CommunityChange_Description() when description != null:
return description(_that.description);case CommunityChange_Picture() when picture != null:
return picture(_that.path);case CommunityChange_JoinMode() when joinMode != null:
return joinMode(_that.joinMode);case CommunityChange_Retention() when retention != null:
return retention(_that.days);case CommunityChange_HistoryVisible() when historyVisible != null:
return historyVisible(_that.visible);case CommunityChange_FileUploaders() when fileUploaders != null:
return fileUploaders(_that.uploaders);case CommunityChange_AddChannel() when addChannel != null:
return addChannel(_that.name);case CommunityChange_RenameChannel() when renameChannel != null:
return renameChannel(_that.key,_that.name);case CommunityChange_MoveChannel() when moveChannel != null:
return moveChannel(_that.key,_that.position);case CommunityChange_RemoveChannel() when removeChannel != null:
return removeChannel(_that.key);case CommunityChange_MakeAdmin() when makeAdmin != null:
return makeAdmin(_that.userId);case CommunityChange_RevokeAdmin() when revokeAdmin != null:
return revokeAdmin(_that.userId);case CommunityChange_TransferTo() when transferTo != null:
return transferTo(_that.userId);case CommunityChange_Mute() when mute != null:
return mute(_that.userId,_that.untilMs);case CommunityChange_Unmute() when unmute != null:
return unmute(_that.userId);case CommunityChange_MuteAll() when muteAll != null:
return muteAll(_that.muted);case CommunityChange_List() when list != null:
return list(_that.category,_that.tags,_that.lang);case CommunityChange_Unlist() when unlist != null:
return unlist();case CommunityChange_JoinQuestion() when joinQuestion != null:
return joinQuestion(_that.question);case CommunityChange_Dissolve() when dissolve != null:
return dissolve();case _:
  return null;

}
}

}

/// @nodoc


class CommunityChange_Name extends CommunityChange {
  const CommunityChange_Name({required this.name}): super._();
  

/// 1 to 64 characters.
 final  String name;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityChange_NameCopyWith<CommunityChange_Name> get copyWith => _$CommunityChange_NameCopyWithImpl<CommunityChange_Name>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityChange_Name&&(identical(other.name, name) || other.name == name));
}


@override
int get hashCode {
    return Object.hash(runtimeType,name);
}

@override
String toString() {
    return 'CommunityChange.name(name: $name)';
}


}

/// @nodoc
abstract mixin class $CommunityChange_NameCopyWith<$Res> implements $CommunityChangeCopyWith<$Res> {
  factory $CommunityChange_NameCopyWith(CommunityChange_Name value, $Res Function(CommunityChange_Name) _then) = _$CommunityChange_NameCopyWithImpl;
@useResult
$Res call({
 String name
});




}
/// @nodoc
class _$CommunityChange_NameCopyWithImpl<$Res>
    implements $CommunityChange_NameCopyWith<$Res> {
  _$CommunityChange_NameCopyWithImpl(this._self, this._then);

  final CommunityChange_Name _self;
  final $Res Function(CommunityChange_Name) _then;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? name = null,}) {
  return _then(CommunityChange_Name(
name: null == name ? _self.name : name // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CommunityChange_Description extends CommunityChange {
  const CommunityChange_Description({this.description}): super._();
  

/// At most 1000 characters; `None` takes it away.
 final  String? description;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityChange_DescriptionCopyWith<CommunityChange_Description> get copyWith => _$CommunityChange_DescriptionCopyWithImpl<CommunityChange_Description>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityChange_Description&&(identical(other.description, description) || other.description == description));
}


@override
int get hashCode {
    return Object.hash(runtimeType,description);
}

@override
String toString() {
    return 'CommunityChange.description(description: $description)';
}


}

/// @nodoc
abstract mixin class $CommunityChange_DescriptionCopyWith<$Res> implements $CommunityChangeCopyWith<$Res> {
  factory $CommunityChange_DescriptionCopyWith(CommunityChange_Description value, $Res Function(CommunityChange_Description) _then) = _$CommunityChange_DescriptionCopyWithImpl;
@useResult
$Res call({
 String? description
});




}
/// @nodoc
class _$CommunityChange_DescriptionCopyWithImpl<$Res>
    implements $CommunityChange_DescriptionCopyWith<$Res> {
  _$CommunityChange_DescriptionCopyWithImpl(this._self, this._then);

  final CommunityChange_Description _self;
  final $Res Function(CommunityChange_Description) _then;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? description = freezed,}) {
  return _then(CommunityChange_Description(
description: freezed == description ? _self.description : description // ignore: cast_nullable_to_non_nullable
as String?,
  ));
}


}

/// @nodoc


class CommunityChange_Picture extends CommunityChange {
  const CommunityChange_Picture({this.path}): super._();
  

/// The image file; `None` takes the picture away.
 final  String? path;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityChange_PictureCopyWith<CommunityChange_Picture> get copyWith => _$CommunityChange_PictureCopyWithImpl<CommunityChange_Picture>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityChange_Picture&&(identical(other.path, path) || other.path == path));
}


@override
int get hashCode {
    return Object.hash(runtimeType,path);
}

@override
String toString() {
    return 'CommunityChange.picture(path: $path)';
}


}

/// @nodoc
abstract mixin class $CommunityChange_PictureCopyWith<$Res> implements $CommunityChangeCopyWith<$Res> {
  factory $CommunityChange_PictureCopyWith(CommunityChange_Picture value, $Res Function(CommunityChange_Picture) _then) = _$CommunityChange_PictureCopyWithImpl;
@useResult
$Res call({
 String? path
});




}
/// @nodoc
class _$CommunityChange_PictureCopyWithImpl<$Res>
    implements $CommunityChange_PictureCopyWith<$Res> {
  _$CommunityChange_PictureCopyWithImpl(this._self, this._then);

  final CommunityChange_Picture _self;
  final $Res Function(CommunityChange_Picture) _then;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? path = freezed,}) {
  return _then(CommunityChange_Picture(
path: freezed == path ? _self.path : path // ignore: cast_nullable_to_non_nullable
as String?,
  ));
}


}

/// @nodoc


class CommunityChange_JoinMode extends CommunityChange {
  const CommunityChange_JoinMode({required this.joinMode}): super._();
  

/// How people join from then on.
 final  JoinMode joinMode;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityChange_JoinModeCopyWith<CommunityChange_JoinMode> get copyWith => _$CommunityChange_JoinModeCopyWithImpl<CommunityChange_JoinMode>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityChange_JoinMode&&(identical(other.joinMode, joinMode) || other.joinMode == joinMode));
}


@override
int get hashCode {
    return Object.hash(runtimeType,joinMode);
}

@override
String toString() {
    return 'CommunityChange.joinMode(joinMode: $joinMode)';
}


}

/// @nodoc
abstract mixin class $CommunityChange_JoinModeCopyWith<$Res> implements $CommunityChangeCopyWith<$Res> {
  factory $CommunityChange_JoinModeCopyWith(CommunityChange_JoinMode value, $Res Function(CommunityChange_JoinMode) _then) = _$CommunityChange_JoinModeCopyWithImpl;
@useResult
$Res call({
 JoinMode joinMode
});




}
/// @nodoc
class _$CommunityChange_JoinModeCopyWithImpl<$Res>
    implements $CommunityChange_JoinModeCopyWith<$Res> {
  _$CommunityChange_JoinModeCopyWithImpl(this._self, this._then);

  final CommunityChange_JoinMode _self;
  final $Res Function(CommunityChange_JoinMode) _then;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? joinMode = null,}) {
  return _then(CommunityChange_JoinMode(
joinMode: null == joinMode ? _self.joinMode : joinMode // ignore: cast_nullable_to_non_nullable
as JoinMode,
  ));
}


}

/// @nodoc


class CommunityChange_Retention extends CommunityChange {
  const CommunityChange_Retention({required this.days}): super._();
  

/// Days, within the range that server allows.
 final  int days;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityChange_RetentionCopyWith<CommunityChange_Retention> get copyWith => _$CommunityChange_RetentionCopyWithImpl<CommunityChange_Retention>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityChange_Retention&&(identical(other.days, days) || other.days == days));
}


@override
int get hashCode {
    return Object.hash(runtimeType,days);
}

@override
String toString() {
    return 'CommunityChange.retention(days: $days)';
}


}

/// @nodoc
abstract mixin class $CommunityChange_RetentionCopyWith<$Res> implements $CommunityChangeCopyWith<$Res> {
  factory $CommunityChange_RetentionCopyWith(CommunityChange_Retention value, $Res Function(CommunityChange_Retention) _then) = _$CommunityChange_RetentionCopyWithImpl;
@useResult
$Res call({
 int days
});




}
/// @nodoc
class _$CommunityChange_RetentionCopyWithImpl<$Res>
    implements $CommunityChange_RetentionCopyWith<$Res> {
  _$CommunityChange_RetentionCopyWithImpl(this._self, this._then);

  final CommunityChange_Retention _self;
  final $Res Function(CommunityChange_Retention) _then;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? days = null,}) {
  return _then(CommunityChange_Retention(
days: null == days ? _self.days : days // ignore: cast_nullable_to_non_nullable
as int,
  ));
}


}

/// @nodoc


class CommunityChange_HistoryVisible extends CommunityChange {
  const CommunityChange_HistoryVisible({required this.visible}): super._();
  

/// Whether they do.
 final  bool visible;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityChange_HistoryVisibleCopyWith<CommunityChange_HistoryVisible> get copyWith => _$CommunityChange_HistoryVisibleCopyWithImpl<CommunityChange_HistoryVisible>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityChange_HistoryVisible&&(identical(other.visible, visible) || other.visible == visible));
}


@override
int get hashCode {
    return Object.hash(runtimeType,visible);
}

@override
String toString() {
    return 'CommunityChange.historyVisible(visible: $visible)';
}


}

/// @nodoc
abstract mixin class $CommunityChange_HistoryVisibleCopyWith<$Res> implements $CommunityChangeCopyWith<$Res> {
  factory $CommunityChange_HistoryVisibleCopyWith(CommunityChange_HistoryVisible value, $Res Function(CommunityChange_HistoryVisible) _then) = _$CommunityChange_HistoryVisibleCopyWithImpl;
@useResult
$Res call({
 bool visible
});




}
/// @nodoc
class _$CommunityChange_HistoryVisibleCopyWithImpl<$Res>
    implements $CommunityChange_HistoryVisibleCopyWith<$Res> {
  _$CommunityChange_HistoryVisibleCopyWithImpl(this._self, this._then);

  final CommunityChange_HistoryVisible _self;
  final $Res Function(CommunityChange_HistoryVisible) _then;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? visible = null,}) {
  return _then(CommunityChange_HistoryVisible(
visible: null == visible ? _self.visible : visible // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class CommunityChange_FileUploaders extends CommunityChange {
  const CommunityChange_FileUploaders({required this.uploaders}): super._();
  

/// Who may from then on.
 final  FileUploaders uploaders;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityChange_FileUploadersCopyWith<CommunityChange_FileUploaders> get copyWith => _$CommunityChange_FileUploadersCopyWithImpl<CommunityChange_FileUploaders>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityChange_FileUploaders&&(identical(other.uploaders, uploaders) || other.uploaders == uploaders));
}


@override
int get hashCode {
    return Object.hash(runtimeType,uploaders);
}

@override
String toString() {
    return 'CommunityChange.fileUploaders(uploaders: $uploaders)';
}


}

/// @nodoc
abstract mixin class $CommunityChange_FileUploadersCopyWith<$Res> implements $CommunityChangeCopyWith<$Res> {
  factory $CommunityChange_FileUploadersCopyWith(CommunityChange_FileUploaders value, $Res Function(CommunityChange_FileUploaders) _then) = _$CommunityChange_FileUploadersCopyWithImpl;
@useResult
$Res call({
 FileUploaders uploaders
});




}
/// @nodoc
class _$CommunityChange_FileUploadersCopyWithImpl<$Res>
    implements $CommunityChange_FileUploadersCopyWith<$Res> {
  _$CommunityChange_FileUploadersCopyWithImpl(this._self, this._then);

  final CommunityChange_FileUploaders _self;
  final $Res Function(CommunityChange_FileUploaders) _then;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? uploaders = null,}) {
  return _then(CommunityChange_FileUploaders(
uploaders: null == uploaders ? _self.uploaders : uploaders // ignore: cast_nullable_to_non_nullable
as FileUploaders,
  ));
}


}

/// @nodoc


class CommunityChange_AddChannel extends CommunityChange {
  const CommunityChange_AddChannel({required this.name}): super._();
  

/// Its name, 1 to 64 characters.
 final  String name;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityChange_AddChannelCopyWith<CommunityChange_AddChannel> get copyWith => _$CommunityChange_AddChannelCopyWithImpl<CommunityChange_AddChannel>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityChange_AddChannel&&(identical(other.name, name) || other.name == name));
}


@override
int get hashCode {
    return Object.hash(runtimeType,name);
}

@override
String toString() {
    return 'CommunityChange.addChannel(name: $name)';
}


}

/// @nodoc
abstract mixin class $CommunityChange_AddChannelCopyWith<$Res> implements $CommunityChangeCopyWith<$Res> {
  factory $CommunityChange_AddChannelCopyWith(CommunityChange_AddChannel value, $Res Function(CommunityChange_AddChannel) _then) = _$CommunityChange_AddChannelCopyWithImpl;
@useResult
$Res call({
 String name
});




}
/// @nodoc
class _$CommunityChange_AddChannelCopyWithImpl<$Res>
    implements $CommunityChange_AddChannelCopyWith<$Res> {
  _$CommunityChange_AddChannelCopyWithImpl(this._self, this._then);

  final CommunityChange_AddChannel _self;
  final $Res Function(CommunityChange_AddChannel) _then;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? name = null,}) {
  return _then(CommunityChange_AddChannel(
name: null == name ? _self.name : name // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CommunityChange_RenameChannel extends CommunityChange {
  const CommunityChange_RenameChannel({required this.key, required this.name}): super._();
  

/// The channel's key.
 final  String key;
/// The new name, 1 to 64 characters.
 final  String name;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityChange_RenameChannelCopyWith<CommunityChange_RenameChannel> get copyWith => _$CommunityChange_RenameChannelCopyWithImpl<CommunityChange_RenameChannel>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityChange_RenameChannel&&(identical(other.key, key) || other.key == key)&&(identical(other.name, name) || other.name == name));
}


@override
int get hashCode {
    return Object.hash(runtimeType,key,name);
}

@override
String toString() {
    return 'CommunityChange.renameChannel(key: $key, name: $name)';
}


}

/// @nodoc
abstract mixin class $CommunityChange_RenameChannelCopyWith<$Res> implements $CommunityChangeCopyWith<$Res> {
  factory $CommunityChange_RenameChannelCopyWith(CommunityChange_RenameChannel value, $Res Function(CommunityChange_RenameChannel) _then) = _$CommunityChange_RenameChannelCopyWithImpl;
@useResult
$Res call({
 String key, String name
});




}
/// @nodoc
class _$CommunityChange_RenameChannelCopyWithImpl<$Res>
    implements $CommunityChange_RenameChannelCopyWith<$Res> {
  _$CommunityChange_RenameChannelCopyWithImpl(this._self, this._then);

  final CommunityChange_RenameChannel _self;
  final $Res Function(CommunityChange_RenameChannel) _then;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? key = null,Object? name = null,}) {
  return _then(CommunityChange_RenameChannel(
key: null == key ? _self.key : key // ignore: cast_nullable_to_non_nullable
as String,name: null == name ? _self.name : name // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CommunityChange_MoveChannel extends CommunityChange {
  const CommunityChange_MoveChannel({required this.key, required this.position}): super._();
  

/// The channel's key.
 final  String key;
/// Its position in [`CommunityView::channels`] afterwards; beyond
/// the end: the last.
 final  int position;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityChange_MoveChannelCopyWith<CommunityChange_MoveChannel> get copyWith => _$CommunityChange_MoveChannelCopyWithImpl<CommunityChange_MoveChannel>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityChange_MoveChannel&&(identical(other.key, key) || other.key == key)&&(identical(other.position, position) || other.position == position));
}


@override
int get hashCode {
    return Object.hash(runtimeType,key,position);
}

@override
String toString() {
    return 'CommunityChange.moveChannel(key: $key, position: $position)';
}


}

/// @nodoc
abstract mixin class $CommunityChange_MoveChannelCopyWith<$Res> implements $CommunityChangeCopyWith<$Res> {
  factory $CommunityChange_MoveChannelCopyWith(CommunityChange_MoveChannel value, $Res Function(CommunityChange_MoveChannel) _then) = _$CommunityChange_MoveChannelCopyWithImpl;
@useResult
$Res call({
 String key, int position
});




}
/// @nodoc
class _$CommunityChange_MoveChannelCopyWithImpl<$Res>
    implements $CommunityChange_MoveChannelCopyWith<$Res> {
  _$CommunityChange_MoveChannelCopyWithImpl(this._self, this._then);

  final CommunityChange_MoveChannel _self;
  final $Res Function(CommunityChange_MoveChannel) _then;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? key = null,Object? position = null,}) {
  return _then(CommunityChange_MoveChannel(
key: null == key ? _self.key : key // ignore: cast_nullable_to_non_nullable
as String,position: null == position ? _self.position : position // ignore: cast_nullable_to_non_nullable
as int,
  ));
}


}

/// @nodoc


class CommunityChange_RemoveChannel extends CommunityChange {
  const CommunityChange_RemoveChannel({required this.key}): super._();
  

/// The channel's key.
 final  String key;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityChange_RemoveChannelCopyWith<CommunityChange_RemoveChannel> get copyWith => _$CommunityChange_RemoveChannelCopyWithImpl<CommunityChange_RemoveChannel>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityChange_RemoveChannel&&(identical(other.key, key) || other.key == key));
}


@override
int get hashCode {
    return Object.hash(runtimeType,key);
}

@override
String toString() {
    return 'CommunityChange.removeChannel(key: $key)';
}


}

/// @nodoc
abstract mixin class $CommunityChange_RemoveChannelCopyWith<$Res> implements $CommunityChangeCopyWith<$Res> {
  factory $CommunityChange_RemoveChannelCopyWith(CommunityChange_RemoveChannel value, $Res Function(CommunityChange_RemoveChannel) _then) = _$CommunityChange_RemoveChannelCopyWithImpl;
@useResult
$Res call({
 String key
});




}
/// @nodoc
class _$CommunityChange_RemoveChannelCopyWithImpl<$Res>
    implements $CommunityChange_RemoveChannelCopyWith<$Res> {
  _$CommunityChange_RemoveChannelCopyWithImpl(this._self, this._then);

  final CommunityChange_RemoveChannel _self;
  final $Res Function(CommunityChange_RemoveChannel) _then;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? key = null,}) {
  return _then(CommunityChange_RemoveChannel(
key: null == key ? _self.key : key // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CommunityChange_MakeAdmin extends CommunityChange {
  const CommunityChange_MakeAdmin({required this.userId}): super._();
  

/// The member's account.
 final  String userId;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityChange_MakeAdminCopyWith<CommunityChange_MakeAdmin> get copyWith => _$CommunityChange_MakeAdminCopyWithImpl<CommunityChange_MakeAdmin>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityChange_MakeAdmin&&(identical(other.userId, userId) || other.userId == userId));
}


@override
int get hashCode {
    return Object.hash(runtimeType,userId);
}

@override
String toString() {
    return 'CommunityChange.makeAdmin(userId: $userId)';
}


}

/// @nodoc
abstract mixin class $CommunityChange_MakeAdminCopyWith<$Res> implements $CommunityChangeCopyWith<$Res> {
  factory $CommunityChange_MakeAdminCopyWith(CommunityChange_MakeAdmin value, $Res Function(CommunityChange_MakeAdmin) _then) = _$CommunityChange_MakeAdminCopyWithImpl;
@useResult
$Res call({
 String userId
});




}
/// @nodoc
class _$CommunityChange_MakeAdminCopyWithImpl<$Res>
    implements $CommunityChange_MakeAdminCopyWith<$Res> {
  _$CommunityChange_MakeAdminCopyWithImpl(this._self, this._then);

  final CommunityChange_MakeAdmin _self;
  final $Res Function(CommunityChange_MakeAdmin) _then;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? userId = null,}) {
  return _then(CommunityChange_MakeAdmin(
userId: null == userId ? _self.userId : userId // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CommunityChange_RevokeAdmin extends CommunityChange {
  const CommunityChange_RevokeAdmin({required this.userId}): super._();
  

/// The admin's account.
 final  String userId;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityChange_RevokeAdminCopyWith<CommunityChange_RevokeAdmin> get copyWith => _$CommunityChange_RevokeAdminCopyWithImpl<CommunityChange_RevokeAdmin>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityChange_RevokeAdmin&&(identical(other.userId, userId) || other.userId == userId));
}


@override
int get hashCode {
    return Object.hash(runtimeType,userId);
}

@override
String toString() {
    return 'CommunityChange.revokeAdmin(userId: $userId)';
}


}

/// @nodoc
abstract mixin class $CommunityChange_RevokeAdminCopyWith<$Res> implements $CommunityChangeCopyWith<$Res> {
  factory $CommunityChange_RevokeAdminCopyWith(CommunityChange_RevokeAdmin value, $Res Function(CommunityChange_RevokeAdmin) _then) = _$CommunityChange_RevokeAdminCopyWithImpl;
@useResult
$Res call({
 String userId
});




}
/// @nodoc
class _$CommunityChange_RevokeAdminCopyWithImpl<$Res>
    implements $CommunityChange_RevokeAdminCopyWith<$Res> {
  _$CommunityChange_RevokeAdminCopyWithImpl(this._self, this._then);

  final CommunityChange_RevokeAdmin _self;
  final $Res Function(CommunityChange_RevokeAdmin) _then;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? userId = null,}) {
  return _then(CommunityChange_RevokeAdmin(
userId: null == userId ? _self.userId : userId // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CommunityChange_TransferTo extends CommunityChange {
  const CommunityChange_TransferTo({required this.userId}): super._();
  

/// The new owner's account.
 final  String userId;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityChange_TransferToCopyWith<CommunityChange_TransferTo> get copyWith => _$CommunityChange_TransferToCopyWithImpl<CommunityChange_TransferTo>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityChange_TransferTo&&(identical(other.userId, userId) || other.userId == userId));
}


@override
int get hashCode {
    return Object.hash(runtimeType,userId);
}

@override
String toString() {
    return 'CommunityChange.transferTo(userId: $userId)';
}


}

/// @nodoc
abstract mixin class $CommunityChange_TransferToCopyWith<$Res> implements $CommunityChangeCopyWith<$Res> {
  factory $CommunityChange_TransferToCopyWith(CommunityChange_TransferTo value, $Res Function(CommunityChange_TransferTo) _then) = _$CommunityChange_TransferToCopyWithImpl;
@useResult
$Res call({
 String userId
});




}
/// @nodoc
class _$CommunityChange_TransferToCopyWithImpl<$Res>
    implements $CommunityChange_TransferToCopyWith<$Res> {
  _$CommunityChange_TransferToCopyWithImpl(this._self, this._then);

  final CommunityChange_TransferTo _self;
  final $Res Function(CommunityChange_TransferTo) _then;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? userId = null,}) {
  return _then(CommunityChange_TransferTo(
userId: null == userId ? _self.userId : userId // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CommunityChange_Mute extends CommunityChange {
  const CommunityChange_Mute({required this.userId, required this.untilMs}): super._();
  

/// The member's account.
 final  String userId;
/// When the mute ends, milliseconds since the Unix epoch.
 final  PlatformInt64 untilMs;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityChange_MuteCopyWith<CommunityChange_Mute> get copyWith => _$CommunityChange_MuteCopyWithImpl<CommunityChange_Mute>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityChange_Mute&&(identical(other.userId, userId) || other.userId == userId)&&(identical(other.untilMs, untilMs) || other.untilMs == untilMs));
}


@override
int get hashCode {
    return Object.hash(runtimeType,userId,untilMs);
}

@override
String toString() {
    return 'CommunityChange.mute(userId: $userId, untilMs: $untilMs)';
}


}

/// @nodoc
abstract mixin class $CommunityChange_MuteCopyWith<$Res> implements $CommunityChangeCopyWith<$Res> {
  factory $CommunityChange_MuteCopyWith(CommunityChange_Mute value, $Res Function(CommunityChange_Mute) _then) = _$CommunityChange_MuteCopyWithImpl;
@useResult
$Res call({
 String userId, PlatformInt64 untilMs
});




}
/// @nodoc
class _$CommunityChange_MuteCopyWithImpl<$Res>
    implements $CommunityChange_MuteCopyWith<$Res> {
  _$CommunityChange_MuteCopyWithImpl(this._self, this._then);

  final CommunityChange_Mute _self;
  final $Res Function(CommunityChange_Mute) _then;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? userId = null,Object? untilMs = null,}) {
  return _then(CommunityChange_Mute(
userId: null == userId ? _self.userId : userId // ignore: cast_nullable_to_non_nullable
as String,untilMs: null == untilMs ? _self.untilMs : untilMs // ignore: cast_nullable_to_non_nullable
as PlatformInt64,
  ));
}


}

/// @nodoc


class CommunityChange_Unmute extends CommunityChange {
  const CommunityChange_Unmute({required this.userId}): super._();
  

/// The member's account.
 final  String userId;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityChange_UnmuteCopyWith<CommunityChange_Unmute> get copyWith => _$CommunityChange_UnmuteCopyWithImpl<CommunityChange_Unmute>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityChange_Unmute&&(identical(other.userId, userId) || other.userId == userId));
}


@override
int get hashCode {
    return Object.hash(runtimeType,userId);
}

@override
String toString() {
    return 'CommunityChange.unmute(userId: $userId)';
}


}

/// @nodoc
abstract mixin class $CommunityChange_UnmuteCopyWith<$Res> implements $CommunityChangeCopyWith<$Res> {
  factory $CommunityChange_UnmuteCopyWith(CommunityChange_Unmute value, $Res Function(CommunityChange_Unmute) _then) = _$CommunityChange_UnmuteCopyWithImpl;
@useResult
$Res call({
 String userId
});




}
/// @nodoc
class _$CommunityChange_UnmuteCopyWithImpl<$Res>
    implements $CommunityChange_UnmuteCopyWith<$Res> {
  _$CommunityChange_UnmuteCopyWithImpl(this._self, this._then);

  final CommunityChange_Unmute _self;
  final $Res Function(CommunityChange_Unmute) _then;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? userId = null,}) {
  return _then(CommunityChange_Unmute(
userId: null == userId ? _self.userId : userId // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CommunityChange_MuteAll extends CommunityChange {
  const CommunityChange_MuteAll({required this.muted}): super._();
  

/// Whether everyone is muted from then on.
 final  bool muted;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityChange_MuteAllCopyWith<CommunityChange_MuteAll> get copyWith => _$CommunityChange_MuteAllCopyWithImpl<CommunityChange_MuteAll>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityChange_MuteAll&&(identical(other.muted, muted) || other.muted == muted));
}


@override
int get hashCode {
    return Object.hash(runtimeType,muted);
}

@override
String toString() {
    return 'CommunityChange.muteAll(muted: $muted)';
}


}

/// @nodoc
abstract mixin class $CommunityChange_MuteAllCopyWith<$Res> implements $CommunityChangeCopyWith<$Res> {
  factory $CommunityChange_MuteAllCopyWith(CommunityChange_MuteAll value, $Res Function(CommunityChange_MuteAll) _then) = _$CommunityChange_MuteAllCopyWithImpl;
@useResult
$Res call({
 bool muted
});




}
/// @nodoc
class _$CommunityChange_MuteAllCopyWithImpl<$Res>
    implements $CommunityChange_MuteAllCopyWith<$Res> {
  _$CommunityChange_MuteAllCopyWithImpl(this._self, this._then);

  final CommunityChange_MuteAll _self;
  final $Res Function(CommunityChange_MuteAll) _then;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? muted = null,}) {
  return _then(CommunityChange_MuteAll(
muted: null == muted ? _self.muted : muted // ignore: cast_nullable_to_non_nullable
as bool,
  ));
}


}

/// @nodoc


class CommunityChange_List extends CommunityChange {
  const CommunityChange_List({required this.category, required  List<String> tags, required this.lang}): _tags = tags,super._();
  

/// The key of an interest category
/// ([`crate::api::directory::DirectoryApi::categories`]).
 final  String category;
/// 1 to 5 different tags of 1 to 32 characters each.
 final  List<String> _tags;
/// 1 to 5 different tags of 1 to 32 characters each.
 List<String> get tags {
  if (_tags is EqualUnmodifiableListView) return _tags;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_tags);
}

/// The language, a BCP 47 tag such as `zh-Hans`.
 final  String lang;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityChange_ListCopyWith<CommunityChange_List> get copyWith => _$CommunityChange_ListCopyWithImpl<CommunityChange_List>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityChange_List&&(identical(other.category, category) || other.category == category)&&const DeepCollectionEquality().equals(other.tags, _tags)&&(identical(other.lang, lang) || other.lang == lang));
}


@override
int get hashCode {
    return Object.hash(runtimeType,category,const DeepCollectionEquality().hash(_tags),lang);
}

@override
String toString() {
    return 'CommunityChange.list(category: $category, tags: $tags, lang: $lang)';
}


}

/// @nodoc
abstract mixin class $CommunityChange_ListCopyWith<$Res> implements $CommunityChangeCopyWith<$Res> {
  factory $CommunityChange_ListCopyWith(CommunityChange_List value, $Res Function(CommunityChange_List) _then) = _$CommunityChange_ListCopyWithImpl;
@useResult
$Res call({
 String category, List<String> tags, String lang
});




}
/// @nodoc
class _$CommunityChange_ListCopyWithImpl<$Res>
    implements $CommunityChange_ListCopyWith<$Res> {
  _$CommunityChange_ListCopyWithImpl(this._self, this._then);

  final CommunityChange_List _self;
  final $Res Function(CommunityChange_List) _then;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? category = null,Object? tags = null,Object? lang = null,}) {
  return _then(CommunityChange_List(
category: null == category ? _self.category : category // ignore: cast_nullable_to_non_nullable
as String,tags: null == tags ? _self._tags : tags // ignore: cast_nullable_to_non_nullable
as List<String>,lang: null == lang ? _self.lang : lang // ignore: cast_nullable_to_non_nullable
as String,
  ));
}


}

/// @nodoc


class CommunityChange_Unlist extends CommunityChange {
  const CommunityChange_Unlist(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityChange_Unlist);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'CommunityChange.unlist()';
}


}




/// @nodoc


class CommunityChange_JoinQuestion extends CommunityChange {
  const CommunityChange_JoinQuestion({this.question}): super._();
  

/// 1 to 500 characters; `None`: no question.
 final  String? question;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityChange_JoinQuestionCopyWith<CommunityChange_JoinQuestion> get copyWith => _$CommunityChange_JoinQuestionCopyWithImpl<CommunityChange_JoinQuestion>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityChange_JoinQuestion&&(identical(other.question, question) || other.question == question));
}


@override
int get hashCode {
    return Object.hash(runtimeType,question);
}

@override
String toString() {
    return 'CommunityChange.joinQuestion(question: $question)';
}


}

/// @nodoc
abstract mixin class $CommunityChange_JoinQuestionCopyWith<$Res> implements $CommunityChangeCopyWith<$Res> {
  factory $CommunityChange_JoinQuestionCopyWith(CommunityChange_JoinQuestion value, $Res Function(CommunityChange_JoinQuestion) _then) = _$CommunityChange_JoinQuestionCopyWithImpl;
@useResult
$Res call({
 String? question
});




}
/// @nodoc
class _$CommunityChange_JoinQuestionCopyWithImpl<$Res>
    implements $CommunityChange_JoinQuestionCopyWith<$Res> {
  _$CommunityChange_JoinQuestionCopyWithImpl(this._self, this._then);

  final CommunityChange_JoinQuestion _self;
  final $Res Function(CommunityChange_JoinQuestion) _then;

/// Create a copy of CommunityChange
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? question = freezed,}) {
  return _then(CommunityChange_JoinQuestion(
question: freezed == question ? _self.question : question // ignore: cast_nullable_to_non_nullable
as String?,
  ));
}


}

/// @nodoc


class CommunityChange_Dissolve extends CommunityChange {
  const CommunityChange_Dissolve(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityChange_Dissolve);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'CommunityChange.dissolve()';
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( CommunityHint_ServerUnreachable value)?  serverUnreachable,TResult Function( CommunityHint_Retention value)?  retention,TResult Function( CommunityHint_Encryption value)?  encryption,TResult Function( CommunityHint_HistoryOffForNewMembers value)?  historyOffForNewMembers,TResult Function( CommunityHint_MutedAll value)?  mutedAll,TResult Function( CommunityHint_Muted value)?  muted,TResult Function( CommunityHint_MembersWaiting value)?  membersWaiting,TResult Function( CommunityHint_ChangeRejected value)?  changeRejected,TResult Function( CommunityHint_ServiceDevice value)?  serviceDevice,TResult Function( CommunityHint_Outsiders value)?  outsiders,required TResult orElse(),}){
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
return serviceDevice(_that);case CommunityHint_Outsiders() when outsiders != null:
return outsiders(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( CommunityHint_ServerUnreachable value)  serverUnreachable,required TResult Function( CommunityHint_Retention value)  retention,required TResult Function( CommunityHint_Encryption value)  encryption,required TResult Function( CommunityHint_HistoryOffForNewMembers value)  historyOffForNewMembers,required TResult Function( CommunityHint_MutedAll value)  mutedAll,required TResult Function( CommunityHint_Muted value)  muted,required TResult Function( CommunityHint_MembersWaiting value)  membersWaiting,required TResult Function( CommunityHint_ChangeRejected value)  changeRejected,required TResult Function( CommunityHint_ServiceDevice value)  serviceDevice,required TResult Function( CommunityHint_Outsiders value)  outsiders,}){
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
return serviceDevice(_that);case CommunityHint_Outsiders():
return outsiders(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( CommunityHint_ServerUnreachable value)?  serverUnreachable,TResult? Function( CommunityHint_Retention value)?  retention,TResult? Function( CommunityHint_Encryption value)?  encryption,TResult? Function( CommunityHint_HistoryOffForNewMembers value)?  historyOffForNewMembers,TResult? Function( CommunityHint_MutedAll value)?  mutedAll,TResult? Function( CommunityHint_Muted value)?  muted,TResult? Function( CommunityHint_MembersWaiting value)?  membersWaiting,TResult? Function( CommunityHint_ChangeRejected value)?  changeRejected,TResult? Function( CommunityHint_ServiceDevice value)?  serviceDevice,TResult? Function( CommunityHint_Outsiders value)?  outsiders,}){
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
return serviceDevice(_that);case CommunityHint_Outsiders() when outsiders != null:
return outsiders(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  serverUnreachable,TResult Function( int days)?  retention,TResult Function( bool encrypted)?  encryption,TResult Function()?  historyOffForNewMembers,TResult Function()?  mutedAll,TResult Function( PlatformInt64 untilMs)?  muted,TResult Function( int count)?  membersWaiting,TResult Function( CommunityPart about,  RejectReason reason)?  changeRejected,TResult Function()?  serviceDevice,TResult Function( List<String> userIds)?  outsiders,required TResult orElse(),}) {final _that = this;
switch (_that) {
case CommunityHint_ServerUnreachable() when serverUnreachable != null:
return serverUnreachable();case CommunityHint_Retention() when retention != null:
return retention(_that.days);case CommunityHint_Encryption() when encryption != null:
return encryption(_that.encrypted);case CommunityHint_HistoryOffForNewMembers() when historyOffForNewMembers != null:
return historyOffForNewMembers();case CommunityHint_MutedAll() when mutedAll != null:
return mutedAll();case CommunityHint_Muted() when muted != null:
return muted(_that.untilMs);case CommunityHint_MembersWaiting() when membersWaiting != null:
return membersWaiting(_that.count);case CommunityHint_ChangeRejected() when changeRejected != null:
return changeRejected(_that.about,_that.reason);case CommunityHint_ServiceDevice() when serviceDevice != null:
return serviceDevice();case CommunityHint_Outsiders() when outsiders != null:
return outsiders(_that.userIds);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  serverUnreachable,required TResult Function( int days)  retention,required TResult Function( bool encrypted)  encryption,required TResult Function()  historyOffForNewMembers,required TResult Function()  mutedAll,required TResult Function( PlatformInt64 untilMs)  muted,required TResult Function( int count)  membersWaiting,required TResult Function( CommunityPart about,  RejectReason reason)  changeRejected,required TResult Function()  serviceDevice,required TResult Function( List<String> userIds)  outsiders,}) {final _that = this;
switch (_that) {
case CommunityHint_ServerUnreachable():
return serverUnreachable();case CommunityHint_Retention():
return retention(_that.days);case CommunityHint_Encryption():
return encryption(_that.encrypted);case CommunityHint_HistoryOffForNewMembers():
return historyOffForNewMembers();case CommunityHint_MutedAll():
return mutedAll();case CommunityHint_Muted():
return muted(_that.untilMs);case CommunityHint_MembersWaiting():
return membersWaiting(_that.count);case CommunityHint_ChangeRejected():
return changeRejected(_that.about,_that.reason);case CommunityHint_ServiceDevice():
return serviceDevice();case CommunityHint_Outsiders():
return outsiders(_that.userIds);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  serverUnreachable,TResult? Function( int days)?  retention,TResult? Function( bool encrypted)?  encryption,TResult? Function()?  historyOffForNewMembers,TResult? Function()?  mutedAll,TResult? Function( PlatformInt64 untilMs)?  muted,TResult? Function( int count)?  membersWaiting,TResult? Function( CommunityPart about,  RejectReason reason)?  changeRejected,TResult? Function()?  serviceDevice,TResult? Function( List<String> userIds)?  outsiders,}) {final _that = this;
switch (_that) {
case CommunityHint_ServerUnreachable() when serverUnreachable != null:
return serverUnreachable();case CommunityHint_Retention() when retention != null:
return retention(_that.days);case CommunityHint_Encryption() when encryption != null:
return encryption(_that.encrypted);case CommunityHint_HistoryOffForNewMembers() when historyOffForNewMembers != null:
return historyOffForNewMembers();case CommunityHint_MutedAll() when mutedAll != null:
return mutedAll();case CommunityHint_Muted() when muted != null:
return muted(_that.untilMs);case CommunityHint_MembersWaiting() when membersWaiting != null:
return membersWaiting(_that.count);case CommunityHint_ChangeRejected() when changeRejected != null:
return changeRejected(_that.about,_that.reason);case CommunityHint_ServiceDevice() when serviceDevice != null:
return serviceDevice();case CommunityHint_Outsiders() when outsiders != null:
return outsiders(_that.userIds);case _:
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
  const CommunityHint_ChangeRejected({required this.about, required this.reason}): super._();
  

/// What the change was about.
 final  CommunityPart about;
/// Why.
 final  RejectReason reason;

/// Create a copy of CommunityHint
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityHint_ChangeRejectedCopyWith<CommunityHint_ChangeRejected> get copyWith => _$CommunityHint_ChangeRejectedCopyWithImpl<CommunityHint_ChangeRejected>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityHint_ChangeRejected&&(identical(other.about, about) || other.about == about)&&(identical(other.reason, reason) || other.reason == reason));
}


@override
int get hashCode {
    return Object.hash(runtimeType,about,reason);
}

@override
String toString() {
    return 'CommunityHint.changeRejected(about: $about, reason: $reason)';
}


}

/// @nodoc
abstract mixin class $CommunityHint_ChangeRejectedCopyWith<$Res> implements $CommunityHintCopyWith<$Res> {
  factory $CommunityHint_ChangeRejectedCopyWith(CommunityHint_ChangeRejected value, $Res Function(CommunityHint_ChangeRejected) _then) = _$CommunityHint_ChangeRejectedCopyWithImpl;
@useResult
$Res call({
 CommunityPart about, RejectReason reason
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
@pragma('vm:prefer-inline') $Res call({Object? about = null,Object? reason = null,}) {
  return _then(CommunityHint_ChangeRejected(
about: null == about ? _self.about : about // ignore: cast_nullable_to_non_nullable
as CommunityPart,reason: null == reason ? _self.reason : reason // ignore: cast_nullable_to_non_nullable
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


class CommunityHint_Outsiders extends CommunityHint {
  const CommunityHint_Outsiders({required  List<String> userIds}): _userIds = userIds,super._();
  

/// Their accounts, for the owner and admins; empty for the others,
/// who see no account IDs.
 final  List<String> _userIds;
/// Their accounts, for the owner and admins; empty for the others,
/// who see no account IDs.
 List<String> get userIds {
  if (_userIds is EqualUnmodifiableListView) return _userIds;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_userIds);
}


/// Create a copy of CommunityHint
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityHint_OutsidersCopyWith<CommunityHint_Outsiders> get copyWith => _$CommunityHint_OutsidersCopyWithImpl<CommunityHint_Outsiders>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityHint_Outsiders&&const DeepCollectionEquality().equals(other.userIds, _userIds));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_userIds));
}

@override
String toString() {
    return 'CommunityHint.outsiders(userIds: $userIds)';
}


}

/// @nodoc
abstract mixin class $CommunityHint_OutsidersCopyWith<$Res> implements $CommunityHintCopyWith<$Res> {
  factory $CommunityHint_OutsidersCopyWith(CommunityHint_Outsiders value, $Res Function(CommunityHint_Outsiders) _then) = _$CommunityHint_OutsidersCopyWithImpl;
@useResult
$Res call({
 List<String> userIds
});




}
/// @nodoc
class _$CommunityHint_OutsidersCopyWithImpl<$Res>
    implements $CommunityHint_OutsidersCopyWith<$Res> {
  _$CommunityHint_OutsidersCopyWithImpl(this._self, this._then);

  final CommunityHint_Outsiders _self;
  final $Res Function(CommunityHint_Outsiders) _then;

/// Create a copy of CommunityHint
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? userIds = null,}) {
  return _then(CommunityHint_Outsiders(
userIds: null == userIds ? _self._userIds : userIds // ignore: cast_nullable_to_non_nullable
as List<String>,
  ));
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( CommunityState_Member value)?  member,TResult Function( CommunityState_Invited value)?  invited,TResult Function( CommunityState_Applied value)?  applied,TResult Function( CommunityState_Rejected value)?  rejected,TResult Function( CommunityState_Left value)?  left,TResult Function( CommunityState_JoinUndone value)?  joinUndone,TResult Function( CommunityState_Removed value)?  removed,TResult Function( CommunityState_Banned value)?  banned,TResult Function( CommunityState_Blocked value)?  blocked,TResult Function( CommunityState_Dissolved value)?  dissolved,required TResult orElse(),}){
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
return banned(_that);case CommunityState_Blocked() when blocked != null:
return blocked(_that);case CommunityState_Dissolved() when dissolved != null:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( CommunityState_Member value)  member,required TResult Function( CommunityState_Invited value)  invited,required TResult Function( CommunityState_Applied value)  applied,required TResult Function( CommunityState_Rejected value)  rejected,required TResult Function( CommunityState_Left value)  left,required TResult Function( CommunityState_JoinUndone value)  joinUndone,required TResult Function( CommunityState_Removed value)  removed,required TResult Function( CommunityState_Banned value)  banned,required TResult Function( CommunityState_Blocked value)  blocked,required TResult Function( CommunityState_Dissolved value)  dissolved,}){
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
return banned(_that);case CommunityState_Blocked():
return blocked(_that);case CommunityState_Dissolved():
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( CommunityState_Member value)?  member,TResult? Function( CommunityState_Invited value)?  invited,TResult? Function( CommunityState_Applied value)?  applied,TResult? Function( CommunityState_Rejected value)?  rejected,TResult? Function( CommunityState_Left value)?  left,TResult? Function( CommunityState_JoinUndone value)?  joinUndone,TResult? Function( CommunityState_Removed value)?  removed,TResult? Function( CommunityState_Banned value)?  banned,TResult? Function( CommunityState_Blocked value)?  blocked,TResult? Function( CommunityState_Dissolved value)?  dissolved,}){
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
return banned(_that);case CommunityState_Blocked() when blocked != null:
return blocked(_that);case CommunityState_Dissolved() when dissolved != null:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  member,TResult Function()?  invited,TResult Function()?  applied,TResult Function()?  rejected,TResult Function()?  left,TResult Function( JoinLimit? limit,  int? max)?  joinUndone,TResult Function( bool byOperator)?  removed,TResult Function( bool byOperator)?  banned,TResult Function( CommunityBlock block)?  blocked,TResult Function( PlatformInt64? atMs)?  dissolved,required TResult orElse(),}) {final _that = this;
switch (_that) {
case CommunityState_Member() when member != null:
return member();case CommunityState_Invited() when invited != null:
return invited();case CommunityState_Applied() when applied != null:
return applied();case CommunityState_Rejected() when rejected != null:
return rejected();case CommunityState_Left() when left != null:
return left();case CommunityState_JoinUndone() when joinUndone != null:
return joinUndone(_that.limit,_that.max);case CommunityState_Removed() when removed != null:
return removed(_that.byOperator);case CommunityState_Banned() when banned != null:
return banned(_that.byOperator);case CommunityState_Blocked() when blocked != null:
return blocked(_that.block);case CommunityState_Dissolved() when dissolved != null:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  member,required TResult Function()  invited,required TResult Function()  applied,required TResult Function()  rejected,required TResult Function()  left,required TResult Function( JoinLimit? limit,  int? max)  joinUndone,required TResult Function( bool byOperator)  removed,required TResult Function( bool byOperator)  banned,required TResult Function( CommunityBlock block)  blocked,required TResult Function( PlatformInt64? atMs)  dissolved,}) {final _that = this;
switch (_that) {
case CommunityState_Member():
return member();case CommunityState_Invited():
return invited();case CommunityState_Applied():
return applied();case CommunityState_Rejected():
return rejected();case CommunityState_Left():
return left();case CommunityState_JoinUndone():
return joinUndone(_that.limit,_that.max);case CommunityState_Removed():
return removed(_that.byOperator);case CommunityState_Banned():
return banned(_that.byOperator);case CommunityState_Blocked():
return blocked(_that.block);case CommunityState_Dissolved():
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  member,TResult? Function()?  invited,TResult? Function()?  applied,TResult? Function()?  rejected,TResult? Function()?  left,TResult? Function( JoinLimit? limit,  int? max)?  joinUndone,TResult? Function( bool byOperator)?  removed,TResult? Function( bool byOperator)?  banned,TResult? Function( CommunityBlock block)?  blocked,TResult? Function( PlatformInt64? atMs)?  dissolved,}) {final _that = this;
switch (_that) {
case CommunityState_Member() when member != null:
return member();case CommunityState_Invited() when invited != null:
return invited();case CommunityState_Applied() when applied != null:
return applied();case CommunityState_Rejected() when rejected != null:
return rejected();case CommunityState_Left() when left != null:
return left();case CommunityState_JoinUndone() when joinUndone != null:
return joinUndone(_that.limit,_that.max);case CommunityState_Removed() when removed != null:
return removed(_that.byOperator);case CommunityState_Banned() when banned != null:
return banned(_that.byOperator);case CommunityState_Blocked() when blocked != null:
return blocked(_that.block);case CommunityState_Dissolved() when dissolved != null:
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


class CommunityState_Blocked extends CommunityState {
  const CommunityState_Blocked({required this.block}): super._();
  

/// Whose decision, and what about.
 final  CommunityBlock block;

/// Create a copy of CommunityState
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$CommunityState_BlockedCopyWith<CommunityState_Blocked> get copyWith => _$CommunityState_BlockedCopyWithImpl<CommunityState_Blocked>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is CommunityState_Blocked&&(identical(other.block, block) || other.block == block));
}


@override
int get hashCode {
    return Object.hash(runtimeType,block);
}

@override
String toString() {
    return 'CommunityState.blocked(block: $block)';
}


}

/// @nodoc
abstract mixin class $CommunityState_BlockedCopyWith<$Res> implements $CommunityStateCopyWith<$Res> {
  factory $CommunityState_BlockedCopyWith(CommunityState_Blocked value, $Res Function(CommunityState_Blocked) _then) = _$CommunityState_BlockedCopyWithImpl;
@useResult
$Res call({
 CommunityBlock block
});




}
/// @nodoc
class _$CommunityState_BlockedCopyWithImpl<$Res>
    implements $CommunityState_BlockedCopyWith<$Res> {
  _$CommunityState_BlockedCopyWithImpl(this._self, this._then);

  final CommunityState_Blocked _self;
  final $Res Function(CommunityState_Blocked) _then;

/// Create a copy of CommunityState
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? block = null,}) {
  return _then(CommunityState_Blocked(
block: null == block ? _self.block : block // ignore: cast_nullable_to_non_nullable
as CommunityBlock,
  ));
}


}

/// @nodoc


class CommunityState_Dissolved extends CommunityState {
  const CommunityState_Dissolved({this.atMs}): super._();
  

/// When, milliseconds since the Unix epoch; `None` if the phone was
/// off for so long that the servers had deleted the community when
/// it came on again.
 final  PlatformInt64? atMs;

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
 PlatformInt64? atMs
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
@pragma('vm:prefer-inline') $Res call({Object? atMs = freezed,}) {
  return _then(CommunityState_Dissolved(
atMs: freezed == atMs ? _self.atMs : atMs // ignore: cast_nullable_to_non_nullable
as PlatformInt64?,
  ));
}


}

/// @nodoc
mixin _$GroupFileListDiff {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is GroupFileListDiff);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'GroupFileListDiff()';
}


}

/// @nodoc
class $GroupFileListDiffCopyWith<$Res>  {
$GroupFileListDiffCopyWith(GroupFileListDiff _, $Res Function(GroupFileListDiff) __);
}


/// Adds pattern-matching-related methods to [GroupFileListDiff].
extension GroupFileListDiffPatterns on GroupFileListDiff {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( GroupFileListDiff_Reset value)?  reset,TResult Function( GroupFileListDiff_Insert value)?  insert,TResult Function( GroupFileListDiff_Update value)?  update,TResult Function( GroupFileListDiff_Remove value)?  remove,required TResult orElse(),}){
final _that = this;
switch (_that) {
case GroupFileListDiff_Reset() when reset != null:
return reset(_that);case GroupFileListDiff_Insert() when insert != null:
return insert(_that);case GroupFileListDiff_Update() when update != null:
return update(_that);case GroupFileListDiff_Remove() when remove != null:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( GroupFileListDiff_Reset value)  reset,required TResult Function( GroupFileListDiff_Insert value)  insert,required TResult Function( GroupFileListDiff_Update value)  update,required TResult Function( GroupFileListDiff_Remove value)  remove,}){
final _that = this;
switch (_that) {
case GroupFileListDiff_Reset():
return reset(_that);case GroupFileListDiff_Insert():
return insert(_that);case GroupFileListDiff_Update():
return update(_that);case GroupFileListDiff_Remove():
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( GroupFileListDiff_Reset value)?  reset,TResult? Function( GroupFileListDiff_Insert value)?  insert,TResult? Function( GroupFileListDiff_Update value)?  update,TResult? Function( GroupFileListDiff_Remove value)?  remove,}){
final _that = this;
switch (_that) {
case GroupFileListDiff_Reset() when reset != null:
return reset(_that);case GroupFileListDiff_Insert() when insert != null:
return insert(_that);case GroupFileListDiff_Update() when update != null:
return update(_that);case GroupFileListDiff_Remove() when remove != null:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function( List<MessageView> items)?  reset,TResult Function( int index,  MessageView item)?  insert,TResult Function( int index,  MessageView item)?  update,TResult Function( int index)?  remove,required TResult orElse(),}) {final _that = this;
switch (_that) {
case GroupFileListDiff_Reset() when reset != null:
return reset(_that.items);case GroupFileListDiff_Insert() when insert != null:
return insert(_that.index,_that.item);case GroupFileListDiff_Update() when update != null:
return update(_that.index,_that.item);case GroupFileListDiff_Remove() when remove != null:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function( List<MessageView> items)  reset,required TResult Function( int index,  MessageView item)  insert,required TResult Function( int index,  MessageView item)  update,required TResult Function( int index)  remove,}) {final _that = this;
switch (_that) {
case GroupFileListDiff_Reset():
return reset(_that.items);case GroupFileListDiff_Insert():
return insert(_that.index,_that.item);case GroupFileListDiff_Update():
return update(_that.index,_that.item);case GroupFileListDiff_Remove():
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function( List<MessageView> items)?  reset,TResult? Function( int index,  MessageView item)?  insert,TResult? Function( int index,  MessageView item)?  update,TResult? Function( int index)?  remove,}) {final _that = this;
switch (_that) {
case GroupFileListDiff_Reset() when reset != null:
return reset(_that.items);case GroupFileListDiff_Insert() when insert != null:
return insert(_that.index,_that.item);case GroupFileListDiff_Update() when update != null:
return update(_that.index,_that.item);case GroupFileListDiff_Remove() when remove != null:
return remove(_that.index);case _:
  return null;

}
}

}

/// @nodoc


class GroupFileListDiff_Reset extends GroupFileListDiff {
  const GroupFileListDiff_Reset({required  List<MessageView> items}): _items = items,super._();
  

/// Every file, in order.
 final  List<MessageView> _items;
/// Every file, in order.
 List<MessageView> get items {
  if (_items is EqualUnmodifiableListView) return _items;
  // ignore: implicit_dynamic_type
  return EqualUnmodifiableListView(_items);
}


/// Create a copy of GroupFileListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$GroupFileListDiff_ResetCopyWith<GroupFileListDiff_Reset> get copyWith => _$GroupFileListDiff_ResetCopyWithImpl<GroupFileListDiff_Reset>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is GroupFileListDiff_Reset&&const DeepCollectionEquality().equals(other.items, _items));
}


@override
int get hashCode {
    return Object.hash(runtimeType,const DeepCollectionEquality().hash(_items));
}

@override
String toString() {
    return 'GroupFileListDiff.reset(items: $items)';
}


}

/// @nodoc
abstract mixin class $GroupFileListDiff_ResetCopyWith<$Res> implements $GroupFileListDiffCopyWith<$Res> {
  factory $GroupFileListDiff_ResetCopyWith(GroupFileListDiff_Reset value, $Res Function(GroupFileListDiff_Reset) _then) = _$GroupFileListDiff_ResetCopyWithImpl;
@useResult
$Res call({
 List<MessageView> items
});




}
/// @nodoc
class _$GroupFileListDiff_ResetCopyWithImpl<$Res>
    implements $GroupFileListDiff_ResetCopyWith<$Res> {
  _$GroupFileListDiff_ResetCopyWithImpl(this._self, this._then);

  final GroupFileListDiff_Reset _self;
  final $Res Function(GroupFileListDiff_Reset) _then;

/// Create a copy of GroupFileListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? items = null,}) {
  return _then(GroupFileListDiff_Reset(
items: null == items ? _self._items : items // ignore: cast_nullable_to_non_nullable
as List<MessageView>,
  ));
}


}

/// @nodoc


class GroupFileListDiff_Insert extends GroupFileListDiff {
  const GroupFileListDiff_Insert({required this.index, required this.item}): super._();
  

/// Position in the list as it is after the changes before this one.
 final  int index;
/// The new file.
 final  MessageView item;

/// Create a copy of GroupFileListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$GroupFileListDiff_InsertCopyWith<GroupFileListDiff_Insert> get copyWith => _$GroupFileListDiff_InsertCopyWithImpl<GroupFileListDiff_Insert>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is GroupFileListDiff_Insert&&(identical(other.index, index) || other.index == index)&&(identical(other.item, item) || other.item == item));
}


@override
int get hashCode {
    return Object.hash(runtimeType,index,item);
}

@override
String toString() {
    return 'GroupFileListDiff.insert(index: $index, item: $item)';
}


}

/// @nodoc
abstract mixin class $GroupFileListDiff_InsertCopyWith<$Res> implements $GroupFileListDiffCopyWith<$Res> {
  factory $GroupFileListDiff_InsertCopyWith(GroupFileListDiff_Insert value, $Res Function(GroupFileListDiff_Insert) _then) = _$GroupFileListDiff_InsertCopyWithImpl;
@useResult
$Res call({
 int index, MessageView item
});




}
/// @nodoc
class _$GroupFileListDiff_InsertCopyWithImpl<$Res>
    implements $GroupFileListDiff_InsertCopyWith<$Res> {
  _$GroupFileListDiff_InsertCopyWithImpl(this._self, this._then);

  final GroupFileListDiff_Insert _self;
  final $Res Function(GroupFileListDiff_Insert) _then;

/// Create a copy of GroupFileListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? index = null,Object? item = null,}) {
  return _then(GroupFileListDiff_Insert(
index: null == index ? _self.index : index // ignore: cast_nullable_to_non_nullable
as int,item: null == item ? _self.item : item // ignore: cast_nullable_to_non_nullable
as MessageView,
  ));
}


}

/// @nodoc


class GroupFileListDiff_Update extends GroupFileListDiff {
  const GroupFileListDiff_Update({required this.index, required this.item}): super._();
  

/// Position in the list as it is after the changes before this one.
 final  int index;
/// The file as it is now.
 final  MessageView item;

/// Create a copy of GroupFileListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$GroupFileListDiff_UpdateCopyWith<GroupFileListDiff_Update> get copyWith => _$GroupFileListDiff_UpdateCopyWithImpl<GroupFileListDiff_Update>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is GroupFileListDiff_Update&&(identical(other.index, index) || other.index == index)&&(identical(other.item, item) || other.item == item));
}


@override
int get hashCode {
    return Object.hash(runtimeType,index,item);
}

@override
String toString() {
    return 'GroupFileListDiff.update(index: $index, item: $item)';
}


}

/// @nodoc
abstract mixin class $GroupFileListDiff_UpdateCopyWith<$Res> implements $GroupFileListDiffCopyWith<$Res> {
  factory $GroupFileListDiff_UpdateCopyWith(GroupFileListDiff_Update value, $Res Function(GroupFileListDiff_Update) _then) = _$GroupFileListDiff_UpdateCopyWithImpl;
@useResult
$Res call({
 int index, MessageView item
});




}
/// @nodoc
class _$GroupFileListDiff_UpdateCopyWithImpl<$Res>
    implements $GroupFileListDiff_UpdateCopyWith<$Res> {
  _$GroupFileListDiff_UpdateCopyWithImpl(this._self, this._then);

  final GroupFileListDiff_Update _self;
  final $Res Function(GroupFileListDiff_Update) _then;

/// Create a copy of GroupFileListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? index = null,Object? item = null,}) {
  return _then(GroupFileListDiff_Update(
index: null == index ? _self.index : index // ignore: cast_nullable_to_non_nullable
as int,item: null == item ? _self.item : item // ignore: cast_nullable_to_non_nullable
as MessageView,
  ));
}


}

/// @nodoc


class GroupFileListDiff_Remove extends GroupFileListDiff {
  const GroupFileListDiff_Remove({required this.index}): super._();
  

/// Position in the list as it is after the changes before this one.
 final  int index;

/// Create a copy of GroupFileListDiff
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$GroupFileListDiff_RemoveCopyWith<GroupFileListDiff_Remove> get copyWith => _$GroupFileListDiff_RemoveCopyWithImpl<GroupFileListDiff_Remove>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is GroupFileListDiff_Remove&&(identical(other.index, index) || other.index == index));
}


@override
int get hashCode {
    return Object.hash(runtimeType,index);
}

@override
String toString() {
    return 'GroupFileListDiff.remove(index: $index)';
}


}

/// @nodoc
abstract mixin class $GroupFileListDiff_RemoveCopyWith<$Res> implements $GroupFileListDiffCopyWith<$Res> {
  factory $GroupFileListDiff_RemoveCopyWith(GroupFileListDiff_Remove value, $Res Function(GroupFileListDiff_Remove) _then) = _$GroupFileListDiff_RemoveCopyWithImpl;
@useResult
$Res call({
 int index
});




}
/// @nodoc
class _$GroupFileListDiff_RemoveCopyWithImpl<$Res>
    implements $GroupFileListDiff_RemoveCopyWith<$Res> {
  _$GroupFileListDiff_RemoveCopyWithImpl(this._self, this._then);

  final GroupFileListDiff_Remove _self;
  final $Res Function(GroupFileListDiff_Remove) _then;

/// Create a copy of GroupFileListDiff
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? index = null,}) {
  return _then(GroupFileListDiff_Remove(
index: null == index ? _self.index : index // ignore: cast_nullable_to_non_nullable
as int,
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
mixin _$ListingState {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ListingState);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ListingState()';
}


}

/// @nodoc
class $ListingStateCopyWith<$Res>  {
$ListingStateCopyWith(ListingState _, $Res Function(ListingState) __);
}


/// Adds pattern-matching-related methods to [ListingState].
extension ListingStatePatterns on ListingState {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( ListingState_NotListed value)?  notListed,TResult Function( ListingState_Waiting value)?  waiting,TResult Function( ListingState_NoAnswer value)?  noAnswer,TResult Function( ListingState_Taken value)?  taken,TResult Function( ListingState_Unreachable value)?  unreachable,TResult Function( ListingState_Refused value)?  refused,required TResult orElse(),}){
final _that = this;
switch (_that) {
case ListingState_NotListed() when notListed != null:
return notListed(_that);case ListingState_Waiting() when waiting != null:
return waiting(_that);case ListingState_NoAnswer() when noAnswer != null:
return noAnswer(_that);case ListingState_Taken() when taken != null:
return taken(_that);case ListingState_Unreachable() when unreachable != null:
return unreachable(_that);case ListingState_Refused() when refused != null:
return refused(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( ListingState_NotListed value)  notListed,required TResult Function( ListingState_Waiting value)  waiting,required TResult Function( ListingState_NoAnswer value)  noAnswer,required TResult Function( ListingState_Taken value)  taken,required TResult Function( ListingState_Unreachable value)  unreachable,required TResult Function( ListingState_Refused value)  refused,}){
final _that = this;
switch (_that) {
case ListingState_NotListed():
return notListed(_that);case ListingState_Waiting():
return waiting(_that);case ListingState_NoAnswer():
return noAnswer(_that);case ListingState_Taken():
return taken(_that);case ListingState_Unreachable():
return unreachable(_that);case ListingState_Refused():
return refused(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( ListingState_NotListed value)?  notListed,TResult? Function( ListingState_Waiting value)?  waiting,TResult? Function( ListingState_NoAnswer value)?  noAnswer,TResult? Function( ListingState_Taken value)?  taken,TResult? Function( ListingState_Unreachable value)?  unreachable,TResult? Function( ListingState_Refused value)?  refused,}){
final _that = this;
switch (_that) {
case ListingState_NotListed() when notListed != null:
return notListed(_that);case ListingState_Waiting() when waiting != null:
return waiting(_that);case ListingState_NoAnswer() when noAnswer != null:
return noAnswer(_that);case ListingState_Taken() when taken != null:
return taken(_that);case ListingState_Unreachable() when unreachable != null:
return unreachable(_that);case ListingState_Refused() when refused != null:
return refused(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  notListed,TResult Function()?  waiting,TResult Function()?  noAnswer,TResult Function()?  taken,TResult Function()?  unreachable,TResult Function( ListingRefusal reason)?  refused,required TResult orElse(),}) {final _that = this;
switch (_that) {
case ListingState_NotListed() when notListed != null:
return notListed();case ListingState_Waiting() when waiting != null:
return waiting();case ListingState_NoAnswer() when noAnswer != null:
return noAnswer();case ListingState_Taken() when taken != null:
return taken();case ListingState_Unreachable() when unreachable != null:
return unreachable();case ListingState_Refused() when refused != null:
return refused(_that.reason);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  notListed,required TResult Function()  waiting,required TResult Function()  noAnswer,required TResult Function()  taken,required TResult Function()  unreachable,required TResult Function( ListingRefusal reason)  refused,}) {final _that = this;
switch (_that) {
case ListingState_NotListed():
return notListed();case ListingState_Waiting():
return waiting();case ListingState_NoAnswer():
return noAnswer();case ListingState_Taken():
return taken();case ListingState_Unreachable():
return unreachable();case ListingState_Refused():
return refused(_that.reason);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  notListed,TResult? Function()?  waiting,TResult? Function()?  noAnswer,TResult? Function()?  taken,TResult? Function()?  unreachable,TResult? Function( ListingRefusal reason)?  refused,}) {final _that = this;
switch (_that) {
case ListingState_NotListed() when notListed != null:
return notListed();case ListingState_Waiting() when waiting != null:
return waiting();case ListingState_NoAnswer() when noAnswer != null:
return noAnswer();case ListingState_Taken() when taken != null:
return taken();case ListingState_Unreachable() when unreachable != null:
return unreachable();case ListingState_Refused() when refused != null:
return refused(_that.reason);case _:
  return null;

}
}

}

/// @nodoc


class ListingState_NotListed extends ListingState {
  const ListingState_NotListed(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ListingState_NotListed);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ListingState.notListed()';
}


}




/// @nodoc


class ListingState_Waiting extends ListingState {
  const ListingState_Waiting(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ListingState_Waiting);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ListingState.waiting()';
}


}




/// @nodoc


class ListingState_NoAnswer extends ListingState {
  const ListingState_NoAnswer(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ListingState_NoAnswer);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ListingState.noAnswer()';
}


}




/// @nodoc


class ListingState_Taken extends ListingState {
  const ListingState_Taken(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ListingState_Taken);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ListingState.taken()';
}


}




/// @nodoc


class ListingState_Unreachable extends ListingState {
  const ListingState_Unreachable(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ListingState_Unreachable);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'ListingState.unreachable()';
}


}




/// @nodoc


class ListingState_Refused extends ListingState {
  const ListingState_Refused({required this.reason}): super._();
  

/// Why.
 final  ListingRefusal reason;

/// Create a copy of ListingState
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$ListingState_RefusedCopyWith<ListingState_Refused> get copyWith => _$ListingState_RefusedCopyWithImpl<ListingState_Refused>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is ListingState_Refused&&(identical(other.reason, reason) || other.reason == reason));
}


@override
int get hashCode {
    return Object.hash(runtimeType,reason);
}

@override
String toString() {
    return 'ListingState.refused(reason: $reason)';
}


}

/// @nodoc
abstract mixin class $ListingState_RefusedCopyWith<$Res> implements $ListingStateCopyWith<$Res> {
  factory $ListingState_RefusedCopyWith(ListingState_Refused value, $Res Function(ListingState_Refused) _then) = _$ListingState_RefusedCopyWithImpl;
@useResult
$Res call({
 ListingRefusal reason
});




}
/// @nodoc
class _$ListingState_RefusedCopyWithImpl<$Res>
    implements $ListingState_RefusedCopyWith<$Res> {
  _$ListingState_RefusedCopyWithImpl(this._self, this._then);

  final ListingState_Refused _self;
  final $Res Function(ListingState_Refused) _then;

/// Create a copy of ListingState
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? reason = null,}) {
  return _then(ListingState_Refused(
reason: null == reason ? _self.reason : reason // ignore: cast_nullable_to_non_nullable
as ListingRefusal,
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
mixin _$OlderFiles {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is OlderFiles);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'OlderFiles()';
}


}

/// @nodoc
class $OlderFilesCopyWith<$Res>  {
$OlderFilesCopyWith(OlderFiles _, $Res Function(OlderFiles) __);
}


/// Adds pattern-matching-related methods to [OlderFiles].
extension OlderFilesPatterns on OlderFiles {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( OlderFiles_Complete value)?  complete,TResult Function( OlderFiles_Loading value)?  loading,TResult Function( OlderFiles_Failed value)?  failed,required TResult orElse(),}){
final _that = this;
switch (_that) {
case OlderFiles_Complete() when complete != null:
return complete(_that);case OlderFiles_Loading() when loading != null:
return loading(_that);case OlderFiles_Failed() when failed != null:
return failed(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( OlderFiles_Complete value)  complete,required TResult Function( OlderFiles_Loading value)  loading,required TResult Function( OlderFiles_Failed value)  failed,}){
final _that = this;
switch (_that) {
case OlderFiles_Complete():
return complete(_that);case OlderFiles_Loading():
return loading(_that);case OlderFiles_Failed():
return failed(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( OlderFiles_Complete value)?  complete,TResult? Function( OlderFiles_Loading value)?  loading,TResult? Function( OlderFiles_Failed value)?  failed,}){
final _that = this;
switch (_that) {
case OlderFiles_Complete() when complete != null:
return complete(_that);case OlderFiles_Loading() when loading != null:
return loading(_that);case OlderFiles_Failed() when failed != null:
return failed(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  complete,TResult Function()?  loading,TResult Function( UsirError error)?  failed,required TResult orElse(),}) {final _that = this;
switch (_that) {
case OlderFiles_Complete() when complete != null:
return complete();case OlderFiles_Loading() when loading != null:
return loading();case OlderFiles_Failed() when failed != null:
return failed(_that.error);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  complete,required TResult Function()  loading,required TResult Function( UsirError error)  failed,}) {final _that = this;
switch (_that) {
case OlderFiles_Complete():
return complete();case OlderFiles_Loading():
return loading();case OlderFiles_Failed():
return failed(_that.error);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  complete,TResult? Function()?  loading,TResult? Function( UsirError error)?  failed,}) {final _that = this;
switch (_that) {
case OlderFiles_Complete() when complete != null:
return complete();case OlderFiles_Loading() when loading != null:
return loading();case OlderFiles_Failed() when failed != null:
return failed(_that.error);case _:
  return null;

}
}

}

/// @nodoc


class OlderFiles_Complete extends OlderFiles {
  const OlderFiles_Complete(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is OlderFiles_Complete);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'OlderFiles.complete()';
}


}




/// @nodoc


class OlderFiles_Loading extends OlderFiles {
  const OlderFiles_Loading(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is OlderFiles_Loading);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'OlderFiles.loading()';
}


}




/// @nodoc


class OlderFiles_Failed extends OlderFiles {
  const OlderFiles_Failed({required this.error}): super._();
  

/// Why.
 final  UsirError error;

/// Create a copy of OlderFiles
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$OlderFiles_FailedCopyWith<OlderFiles_Failed> get copyWith => _$OlderFiles_FailedCopyWithImpl<OlderFiles_Failed>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is OlderFiles_Failed&&(identical(other.error, error) || other.error == error));
}


@override
int get hashCode {
    return Object.hash(runtimeType,error);
}

@override
String toString() {
    return 'OlderFiles.failed(error: $error)';
}


}

/// @nodoc
abstract mixin class $OlderFiles_FailedCopyWith<$Res> implements $OlderFilesCopyWith<$Res> {
  factory $OlderFiles_FailedCopyWith(OlderFiles_Failed value, $Res Function(OlderFiles_Failed) _then) = _$OlderFiles_FailedCopyWithImpl;
@useResult
$Res call({
 UsirError error
});




}
/// @nodoc
class _$OlderFiles_FailedCopyWithImpl<$Res>
    implements $OlderFiles_FailedCopyWith<$Res> {
  _$OlderFiles_FailedCopyWithImpl(this._self, this._then);

  final OlderFiles_Failed _self;
  final $Res Function(OlderFiles_Failed) _then;

/// Create a copy of OlderFiles
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? error = null,}) {
  return _then(OlderFiles_Failed(
error: null == error ? _self.error : error // ignore: cast_nullable_to_non_nullable
as UsirError,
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
