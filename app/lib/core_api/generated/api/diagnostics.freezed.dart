// SPDX-License-Identifier: AGPL-3.0-only

// GENERATED CODE - DO NOT MODIFY BY HAND
// coverage:ignore-file
// ignore_for_file: type=lint, type=warning, deprecated_member_use, deprecated_member_use_from_same_package
// ignore_for_file: unused_element, deprecated_member_use, deprecated_member_use_from_same_package, use_function_type_syntax_for_parameters, unnecessary_const, avoid_init_to_null, invalid_override_different_default_values_named, prefer_expression_function_bodies, annotate_overrides, invalid_annotation_target, unnecessary_question_mark

part of 'diagnostics.dart';

// **************************************************************************
// FreezedGenerator
// **************************************************************************

// GENERATED CODE - DO NOT MODIFY BY HAND
// dart format off
T _$identity<T>(T value) => value;
/// @nodoc
mixin _$NoticeTest {





@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is NoticeTest);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'NoticeTest()';
}


}

/// @nodoc
class $NoticeTestCopyWith<$Res>  {
$NoticeTestCopyWith(NoticeTest _, $Res Function(NoticeTest) __);
}


/// Adds pattern-matching-related methods to [NoticeTest].
extension NoticeTestPatterns on NoticeTest {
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

@optionalTypeArgs TResult maybeMap<TResult extends Object?>({TResult Function( NoticeTest_None value)?  none,TResult Function( NoticeTest_Prepared value)?  prepared,TResult Function( NoticeTest_Started value)?  started,required TResult orElse(),}){
final _that = this;
switch (_that) {
case NoticeTest_None() when none != null:
return none(_that);case NoticeTest_Prepared() when prepared != null:
return prepared(_that);case NoticeTest_Started() when started != null:
return started(_that);case _:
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

@optionalTypeArgs TResult map<TResult extends Object?>({required TResult Function( NoticeTest_None value)  none,required TResult Function( NoticeTest_Prepared value)  prepared,required TResult Function( NoticeTest_Started value)  started,}){
final _that = this;
switch (_that) {
case NoticeTest_None():
return none(_that);case NoticeTest_Prepared():
return prepared(_that);case NoticeTest_Started():
return started(_that);}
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

@optionalTypeArgs TResult? mapOrNull<TResult extends Object?>({TResult? Function( NoticeTest_None value)?  none,TResult? Function( NoticeTest_Prepared value)?  prepared,TResult? Function( NoticeTest_Started value)?  started,}){
final _that = this;
switch (_that) {
case NoticeTest_None() when none != null:
return none(_that);case NoticeTest_Prepared() when prepared != null:
return prepared(_that);case NoticeTest_Started() when started != null:
return started(_that);case _:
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

@optionalTypeArgs TResult maybeWhen<TResult extends Object?>({TResult Function()?  none,TResult Function()?  prepared,TResult Function( NoticeTestWay way,  int messages,  PlatformInt64 untilMs)?  started,required TResult orElse(),}) {final _that = this;
switch (_that) {
case NoticeTest_None() when none != null:
return none();case NoticeTest_Prepared() when prepared != null:
return prepared();case NoticeTest_Started() when started != null:
return started(_that.way,_that.messages,_that.untilMs);case _:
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

@optionalTypeArgs TResult when<TResult extends Object?>({required TResult Function()  none,required TResult Function()  prepared,required TResult Function( NoticeTestWay way,  int messages,  PlatformInt64 untilMs)  started,}) {final _that = this;
switch (_that) {
case NoticeTest_None():
return none();case NoticeTest_Prepared():
return prepared();case NoticeTest_Started():
return started(_that.way,_that.messages,_that.untilMs);}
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

@optionalTypeArgs TResult? whenOrNull<TResult extends Object?>({TResult? Function()?  none,TResult? Function()?  prepared,TResult? Function( NoticeTestWay way,  int messages,  PlatformInt64 untilMs)?  started,}) {final _that = this;
switch (_that) {
case NoticeTest_None() when none != null:
return none();case NoticeTest_Prepared() when prepared != null:
return prepared();case NoticeTest_Started() when started != null:
return started(_that.way,_that.messages,_that.untilMs);case _:
  return null;

}
}

}

/// @nodoc


class NoticeTest_None extends NoticeTest {
  const NoticeTest_None(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is NoticeTest_None);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'NoticeTest.none()';
}


}




/// @nodoc


class NoticeTest_Prepared extends NoticeTest {
  const NoticeTest_Prepared(): super._();
  






@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is NoticeTest_Prepared);
}


@override
int get hashCode => runtimeType.hashCode;

@override
String toString() {
    return 'NoticeTest.prepared()';
}


}




/// @nodoc


class NoticeTest_Started extends NoticeTest {
  const NoticeTest_Started({required this.way, required this.messages, required this.untilMs}): super._();
  

/// How the phone hears of the messages.
 final  NoticeTestWay way;
/// How many there will be.
 final  int messages;
/// When it is over, milliseconds since the Unix epoch: the last one
/// has come by then, or counts as lost.
 final  PlatformInt64 untilMs;

/// Create a copy of NoticeTest
/// with the given fields replaced by the non-null parameter values.
@JsonKey(includeFromJson: false, includeToJson: false)
@pragma('vm:prefer-inline')
$NoticeTest_StartedCopyWith<NoticeTest_Started> get copyWith => _$NoticeTest_StartedCopyWithImpl<NoticeTest_Started>(this, _$identity);



@override
bool operator ==(Object other) {
    return identical(this, other) || (other.runtimeType == runtimeType&&other is NoticeTest_Started&&(identical(other.way, way) || other.way == way)&&(identical(other.messages, messages) || other.messages == messages)&&(identical(other.untilMs, untilMs) || other.untilMs == untilMs));
}


@override
int get hashCode {
    return Object.hash(runtimeType,way,messages,untilMs);
}

@override
String toString() {
    return 'NoticeTest.started(way: $way, messages: $messages, untilMs: $untilMs)';
}


}

/// @nodoc
abstract mixin class $NoticeTest_StartedCopyWith<$Res> implements $NoticeTestCopyWith<$Res> {
  factory $NoticeTest_StartedCopyWith(NoticeTest_Started value, $Res Function(NoticeTest_Started) _then) = _$NoticeTest_StartedCopyWithImpl;
@useResult
$Res call({
 NoticeTestWay way, int messages, PlatformInt64 untilMs
});




}
/// @nodoc
class _$NoticeTest_StartedCopyWithImpl<$Res>
    implements $NoticeTest_StartedCopyWith<$Res> {
  _$NoticeTest_StartedCopyWithImpl(this._self, this._then);

  final NoticeTest_Started _self;
  final $Res Function(NoticeTest_Started) _then;

/// Create a copy of NoticeTest
/// with the given fields replaced by the non-null parameter values.
@pragma('vm:prefer-inline') $Res call({Object? way = null,Object? messages = null,Object? untilMs = null,}) {
  return _then(NoticeTest_Started(
way: null == way ? _self.way : way // ignore: cast_nullable_to_non_nullable
as NoticeTestWay,messages: null == messages ? _self.messages : messages // ignore: cast_nullable_to_non_nullable
as int,untilMs: null == untilMs ? _self.untilMs : untilMs // ignore: cast_nullable_to_non_nullable
as PlatformInt64,
  ));
}


}

// dart format on
