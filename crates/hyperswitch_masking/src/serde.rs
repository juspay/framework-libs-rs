//! Serde-related.

use std::cell::RefCell;

pub use erased_serde::Serialize as ErasedSerialize;
pub use serde::{Deserialize, Serialize, Serializer, de};
use serde_json::{Value, value::Serializer as JsonValueSerializer};

use crate::{Secret, Strategy, StrongSecret, ZeroizableSecret};

/// Marker trait for secret types which can be [`Serialize`]-d by [`serde`].
///
/// When the `serde` feature of this crate is enabled and types are marked with
/// this trait, they receive a [`Serialize` impl] for `Secret<T>`.
/// (NOTE: all types which impl `DeserializeOwned` receive a [`Deserialize`]
/// impl)
///
/// This is done deliberately to prevent accidental exfiltration of secrets
/// via `serde` serialization.
pub trait SerializableSecret: Serialize {}

impl SerializableSecret for Value {}
impl SerializableSecret for u8 {}
impl SerializableSecret for u16 {}
impl SerializableSecret for i8 {}
impl SerializableSecret for i32 {}
impl SerializableSecret for i64 {}
impl SerializableSecret for url::Url {}

#[cfg(feature = "time")]
impl SerializableSecret for time::Date {}

impl<T: SerializableSecret> SerializableSecret for &T {}

impl<'de, T, I> Deserialize<'de> for Secret<T, I>
where
    T: Clone + de::DeserializeOwned + Sized,
    I: Strategy<T>,
{
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: de::Deserializer<'de>,
    {
        T::deserialize(deserializer).map(Self::new)
    }
}

impl<T, I> Serialize for Secret<T, I>
where
    T: SerializableSecret + Serialize + Sized,
    I: Strategy<T>,
{
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        pii_serializer::pii_serialize(self, std::any::type_name::<I>(), serializer)
    }
}

impl<'de, T, I> Deserialize<'de> for StrongSecret<T, I>
where
    T: Clone + de::DeserializeOwned + Sized + ZeroizableSecret,
    I: Strategy<T>,
{
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        T::deserialize(deserializer).map(Self::new)
    }
}

impl<T, I> Serialize for StrongSecret<T, I>
where
    T: SerializableSecret + Serialize + ZeroizableSecret + Sized,
    I: Strategy<T>,
{
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        pii_serializer::pii_serialize(self, std::any::type_name::<I>(), serializer)
    }
}

/// Masked serialization.
///
/// the default behaviour for secrets is to serialize in exposed format since the common use cases
/// for storing the secret to database or sending it over the network requires the secret to be exposed
/// This method allows to serialize the secret in masked format if needed for logs or other insecure exposures
pub fn masked_serialize<T: Serialize>(value: &T) -> Result<Value, serde_json::Error> {
    serialize_secrets_with(value, |secret| {
        Ok(Value::String(secret.masked().to_owned()))
    })
}

/// Serialization with a caller-chosen value in place of each secret.
///
/// Serializes `value` to a [`Value`] the way [`masked_serialize`] does, except that `write` is
/// called for each [`Secret`] and [`StrongSecret`] met, and what it returns is written in place
/// of that secret. [`masked_serialize`] is this function with a `write` that returns
/// [`SecretField::masked`].
///
/// `write` is told the secret's masking strategy, so secrets can be handled by kind: replacing
/// some with tokens, redacting others differently, or listing which secrets a payload holds.
///
/// `write` can read the real value of every secret through [`SecretField::peek_value`], just as
/// [`PeekInterface::peek`](crate::PeekInterface::peek) does, and should be reviewed with the
/// same care.
///
/// This function reaches the same secrets as [`masked_serialize`]. A secret held inside another
/// secret's value is not passed to `write` separately.
///
/// # Errors
///
/// Returns the first error from serializing `value` or from `write`.
///
/// # Example
///
/// ```
/// use std::fmt;
///
/// use hyperswitch_masking::{Secret, Strategy, serialize_secrets_with};
/// use serde::Serialize;
/// use serde_json::{Value, json};
///
/// enum CardNumber {}
///
/// impl Strategy<String> for CardNumber {
///     fn fmt(_: &String, f: &mut fmt::Formatter<'_>) -> fmt::Result {
///         f.write_str("**** **** **** ****")
///     }
/// }
///
/// #[derive(Serialize)]
/// struct Payment {
///     amount: u32,
///     card_number: Secret<String, CardNumber>,
///     email: Secret<String>,
/// }
///
/// let payment = Payment {
///     amount: 100,
///     card_number: Secret::new("4242424242424242".to_string()),
///     email: Secret::new("john@example.com".to_string()),
/// };
///
/// let mut strategies = Vec::new();
/// let redacted = serialize_secrets_with(&payment, |secret| {
///     strategies.push(secret.strategy());
///     if secret.strategy() == std::any::type_name::<CardNumber>() {
///         // Keep the last four digits of the real card number.
///         let number = secret.peek_value()?;
///         let digits = number.as_str().unwrap_or_default();
///         let last_four = digits.get(digits.len().saturating_sub(4)..).unwrap_or_default();
///         Ok(json!(format!("card ending {last_four}")))
///     } else {
///         Ok(Value::String(secret.masked().to_string()))
///     }
/// })?;
///
/// assert_eq!(
///     redacted,
///     json!({
///         "amount": 100,
///         "card_number": "card ending 4242",
///         "email": "*** alloc::string::String ***",
///     })
/// );
/// assert_eq!(strategies.len(), 2);
/// # Ok::<(), serde_json::Error>(())
/// ```
pub fn serialize_secrets_with<T, F>(value: &T, write: F) -> Result<Value, serde_json::Error>
where
    T: Serialize + ?Sized,
    F: FnMut(SecretField<'_>) -> Result<Value, serde_json::Error>,
{
    let write = RefCell::new(write);
    value.serialize(PIISerializer {
        inner: JsonValueSerializer,
        write: &write,
    })
}

/// Masked serialization.
///
/// Trait object for supporting serialization to [`Value`] while accounting for masking.
/// The usual `serde` [`Serialize`] trait cannot be used as trait objects
/// like `&dyn Serialize` or boxed trait objects like `Box<dyn Serialize>` because of Rust's "object safety" rules.
/// In particular, the trait contains generic methods which cannot be made into a trait object.
/// In this case we remove the generic for assuming the serialization to be of 2 types only raw JSON or masked JSON.
pub trait ErasedMaskSerialize: ErasedSerialize {
    /// Masked serialization.
    fn masked_serialize(&self) -> Result<Value, serde_json::Error>;
}

impl<T: Serialize + ErasedSerialize> ErasedMaskSerialize for T {
    fn masked_serialize(&self) -> Result<Value, serde_json::Error> {
        masked_serialize(self)
    }
}

impl Serialize for dyn ErasedMaskSerialize + '_ {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        erased_serde::serialize(self, serializer)
    }
}

impl Serialize for dyn ErasedMaskSerialize + '_ + Send {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        erased_serde::serialize(self, serializer)
    }
}

use pii_serializer::PIISerializer;
pub use pii_serializer::SecretField;

mod pii_serializer {
    use std::{
        cell::RefCell,
        fmt::{self, Display},
    };

    pub(super) fn pii_serialize<V: Serialize, T: fmt::Debug + PeekInterface<V>, S: Serializer>(
        value: &T,
        strategy: &'static str,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        // Hand the secret over if the serializer is of type PIISerializer
        if is_pii_serializer::<S>() {
            let parts = SecretParts {
                masked: value,
                value: value.peek(),
            };
            serializer.serialize_newtype_variant(SECRET, 0, strategy, &parts)
        } else {
            value.peek().serialize(serializer)
        }
    }

    fn is_pii_serializer<S>() -> bool {
        std::any::type_name::<S>() == std::any::type_name::<PIISerializer<'_>>()
    }

    use serde::{Serialize, Serializer};
    use serde_json::{Map, Value, value::Serializer as JsonValueSerializer};

    use crate::PeekInterface;

    /// Enum name marking a secret on its way to a [`PIISerializer`].
    const SECRET: &str = "$hyperswitch_masking::private::Secret";

    /// A secret on its way to a [`PIISerializer`].
    struct SecretParts<'a, V> {
        masked: &'a dyn fmt::Debug,
        value: &'a V,
    }

    impl<V: Serialize> Serialize for SecretParts<'_, V> {
        // Writes the mask to a PIISerializer and the real value to any other serializer.
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            if is_pii_serializer::<S>() {
                serializer.collect_str(&format_args!("{:?}", self.masked))
            } else {
                self.value.serialize(serializer)
            }
        }
    }

    /// A secret met during [`serialize_secrets_with`](super::serialize_secrets_with).
    ///
    /// Its [`Debug`](fmt::Debug) output holds the mask and never the real value.
    ///
    /// # Example
    ///
    /// ```
    /// use hyperswitch_masking::{Secret, SecretField, serialize_secrets_with};
    /// use serde_json::Value;
    ///
    /// fn describe(secret: SecretField<'_>) -> Result<Value, serde_json::Error> {
    ///     let length = secret.peek_value()?.as_str().map_or(0, str::len);
    ///     Ok(format!("{} of {length} bytes", secret.masked()).into())
    /// }
    ///
    /// let token: Secret<String> = Secret::new("tok_123".to_string());
    /// assert_eq!(
    ///     serialize_secrets_with(&token, describe)?,
    ///     "*** alloc::string::String *** of 7 bytes"
    /// );
    /// # Ok::<(), serde_json::Error>(())
    /// ```
    #[derive(Clone, Copy)]
    pub struct SecretField<'a> {
        strategy: &'static str,
        masked: &'a str,
        value: &'a dyn Fn() -> Result<Value, serde_json::Error>,
    }

    impl SecretField<'_> {
        /// Name of the secret's masking strategy type, as [`std::any::type_name`] gives it.
        ///
        /// Tells apart secrets whose strategies write the same mask. The exact text of a type
        /// name can change between compiler versions, so compare it with
        /// `std::any::type_name::<YourStrategy>()` and not with a string literal.
        pub fn strategy(&self) -> &'static str {
            self.strategy
        }

        /// The secret as its masking strategy shows it, which is its `Debug` output.
        pub fn masked(&self) -> &str {
            self.masked
        }

        /// The real value of the secret, as JSON.
        ///
        /// Exposes the secret just as [`PeekInterface::peek`] does. The value is serialized
        /// when this is called and not before, with any secrets inside it written as their
        /// real values.
        ///
        /// # Errors
        ///
        /// Returns an error if the value cannot be serialized as JSON.
        pub fn peek_value(&self) -> Result<Value, serde_json::Error> {
            (self.value)()
        }
    }

    impl fmt::Debug for SecretField<'_> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            f.debug_struct("SecretField")
                .field("strategy", &self.strategy)
                .field("masked", &self.masked)
                .finish_non_exhaustive()
        }
    }

    /// Decides what is written in place of a secret.
    type WriteSecret<'a> = dyn FnMut(SecretField<'_>) -> Result<Value, serde_json::Error> + 'a;

    pub(super) struct PIISerializer<'a> {
        pub inner: JsonValueSerializer,
        pub write: &'a RefCell<WriteSecret<'a>>,
    }

    impl Clone for PIISerializer<'_> {
        fn clone(&self) -> Self {
            Self {
                inner: JsonValueSerializer,
                write: self.write,
            }
        }
    }

    impl Serializer for PIISerializer<'_> {
        type Ok = Value;
        type Error = serde_json::Error;

        type SerializeSeq = SerializeVec<Self>;
        type SerializeTuple = SerializeVec<Self>;
        type SerializeTupleStruct = SerializeVec<Self>;
        type SerializeTupleVariant = SerializeTupleVariant<Self>;
        type SerializeMap = SerializeMap<Self>;
        type SerializeStruct = SerializeMap<Self>;
        type SerializeStructVariant = SerializeStructVariant<Self>;

        #[inline]
        fn serialize_bool(self, value: bool) -> Result<Self::Ok, Self::Error> {
            self.inner.serialize_bool(value)
        }

        #[inline]
        fn serialize_i8(self, value: i8) -> Result<Self::Ok, Self::Error> {
            self.serialize_i64(value.into())
        }

        #[inline]
        fn serialize_i16(self, value: i16) -> Result<Self::Ok, Self::Error> {
            self.serialize_i64(value.into())
        }

        #[inline]
        fn serialize_i32(self, value: i32) -> Result<Self::Ok, Self::Error> {
            self.serialize_i64(value.into())
        }

        fn serialize_i64(self, value: i64) -> Result<Self::Ok, Self::Error> {
            self.inner.serialize_i64(value)
        }

        fn serialize_i128(self, value: i128) -> Result<Self::Ok, Self::Error> {
            self.inner.serialize_i128(value)
        }

        #[inline]
        fn serialize_u8(self, value: u8) -> Result<Self::Ok, Self::Error> {
            self.serialize_u64(value.into())
        }

        #[inline]
        fn serialize_u16(self, value: u16) -> Result<Self::Ok, Self::Error> {
            self.serialize_u64(value.into())
        }

        #[inline]
        fn serialize_u32(self, value: u32) -> Result<Self::Ok, Self::Error> {
            self.serialize_u64(value.into())
        }

        #[inline]
        fn serialize_u64(self, value: u64) -> Result<Self::Ok, Self::Error> {
            Ok(Value::Number(value.into()))
        }

        fn serialize_u128(self, value: u128) -> Result<Self::Ok, Self::Error> {
            self.inner.serialize_u128(value)
        }

        #[inline]
        fn serialize_f32(self, float: f32) -> Result<Self::Ok, Self::Error> {
            Ok(Value::from(float))
        }

        #[inline]
        fn serialize_f64(self, float: f64) -> Result<Self::Ok, Self::Error> {
            Ok(Value::from(float))
        }

        #[inline]
        fn serialize_char(self, value: char) -> Result<Self::Ok, Self::Error> {
            let mut s = String::new();
            s.push(value);
            Ok(Value::String(s))
        }

        #[inline]
        fn serialize_str(self, value: &str) -> Result<Self::Ok, Self::Error> {
            Ok(Value::String(value.to_owned()))
        }

        fn serialize_bytes(self, value: &[u8]) -> Result<Self::Ok, Self::Error> {
            let vec = value.iter().map(|&b| Value::Number(b.into())).collect();
            Ok(Value::Array(vec))
        }

        #[inline]
        fn serialize_unit(self) -> Result<Self::Ok, Self::Error> {
            Ok(Value::Null)
        }

        #[inline]
        fn serialize_unit_struct(self, _name: &'static str) -> Result<Self::Ok, Self::Error> {
            self.serialize_unit()
        }

        #[inline]
        fn serialize_unit_variant(
            self,
            _name: &'static str,
            _variant_index: u32,
            variant: &'static str,
        ) -> Result<Self::Ok, Self::Error> {
            self.serialize_str(variant)
        }

        #[inline]
        fn serialize_newtype_struct<T>(
            self,
            _name: &'static str,
            value: &T,
        ) -> Result<Self::Ok, Self::Error>
        where
            T: ?Sized + Serialize,
        {
            value.serialize(self)
        }

        fn serialize_newtype_variant<T>(
            self,
            name: &'static str,
            _variant_index: u32,
            variant: &'static str,
            value: &T,
        ) -> Result<Self::Ok, Self::Error>
        where
            T: ?Sized + Serialize,
        {
            if name == SECRET {
                // `value` is a `SecretParts` and `variant` the name of its strategy.
                let Value::String(masked) = value.serialize(self.clone())? else {
                    return Err(serde::ser::Error::custom("secret mask is not a string"));
                };
                let field = SecretField {
                    strategy: variant,
                    masked: &masked,
                    value: &|| value.serialize(JsonValueSerializer),
                };
                let mut write = self
                    .write
                    .try_borrow_mut()
                    .map_err(serde::ser::Error::custom)?;
                return write(field);
            }

            let mut values = Map::new();
            values.insert(String::from(variant), value.serialize(self)?);
            Ok(Value::Object(values))
        }

        #[inline]
        fn serialize_none(self) -> Result<Self::Ok, Self::Error> {
            self.serialize_unit()
        }

        #[inline]
        fn serialize_some<T>(self, value: &T) -> Result<Self::Ok, Self::Error>
        where
            T: ?Sized + Serialize,
        {
            value.serialize(self)
        }

        fn serialize_seq(self, len: Option<usize>) -> Result<Self::SerializeSeq, Self::Error> {
            Ok(SerializeVec {
                vec: Vec::with_capacity(len.unwrap_or(0)),
                ser: self,
            })
        }

        fn serialize_tuple(self, len: usize) -> Result<Self::SerializeTuple, Self::Error> {
            self.serialize_seq(Some(len))
        }

        fn serialize_tuple_struct(
            self,
            _name: &'static str,
            len: usize,
        ) -> Result<Self::SerializeTupleStruct, Self::Error> {
            self.serialize_seq(Some(len))
        }

        fn serialize_tuple_variant(
            self,
            _name: &'static str,
            _variant_index: u32,
            variant: &'static str,
            len: usize,
        ) -> Result<Self::SerializeTupleVariant, Self::Error> {
            Ok(SerializeTupleVariant {
                name: String::from(variant),
                vec: Vec::with_capacity(len),
                ser: self,
            })
        }

        fn serialize_map(self, len: Option<usize>) -> Result<Self::SerializeMap, Self::Error> {
            Ok(SerializeMap {
                inner: self.clone().inner.serialize_map(len)?,
                ser: self,
            })
        }

        fn serialize_struct(
            self,
            _name: &'static str,
            len: usize,
        ) -> Result<Self::SerializeStruct, Self::Error> {
            self.serialize_map(Some(len))
        }

        fn serialize_struct_variant(
            self,
            _name: &'static str,
            _variant_index: u32,
            variant: &'static str,
            _len: usize,
        ) -> Result<Self::SerializeStructVariant, Self::Error> {
            Ok(SerializeStructVariant {
                name: String::from(variant),
                map: Map::new(),
                ser: self,
            })
        }

        fn collect_str<T>(self, value: &T) -> Result<Self::Ok, Self::Error>
        where
            T: ?Sized + Display,
        {
            self.inner.collect_str(value)
        }
    }

    pub(super) struct SerializeVec<T: Serializer> {
        vec: Vec<Value>,
        ser: T,
    }

    impl<T: Serializer<Ok = Value> + Clone> serde::ser::SerializeSeq for SerializeVec<T> {
        type Ok = Value;
        type Error = T::Error;

        fn serialize_element<V>(&mut self, value: &V) -> Result<(), Self::Error>
        where
            V: ?Sized + Serialize,
        {
            self.vec.push(value.serialize(self.ser.clone())?);
            Ok(())
        }

        fn end(self) -> Result<Self::Ok, Self::Error> {
            Ok(Value::Array(self.vec))
        }
    }

    impl<T: Serializer<Ok = Value> + Clone> serde::ser::SerializeTuple for SerializeVec<T> {
        type Ok = Value;
        type Error = T::Error;

        fn serialize_element<V>(&mut self, value: &V) -> Result<(), Self::Error>
        where
            V: ?Sized + Serialize,
        {
            serde::ser::SerializeSeq::serialize_element(self, value)
        }

        fn end(self) -> Result<Self::Ok, Self::Error> {
            serde::ser::SerializeSeq::end(self)
        }
    }

    impl<T: Serializer<Ok = Value> + Clone> serde::ser::SerializeTupleStruct for SerializeVec<T> {
        type Ok = Value;
        type Error = T::Error;

        fn serialize_field<V>(&mut self, value: &V) -> Result<(), Self::Error>
        where
            V: ?Sized + Serialize,
        {
            serde::ser::SerializeSeq::serialize_element(self, value)
        }

        fn end(self) -> Result<Self::Ok, Self::Error> {
            serde::ser::SerializeSeq::end(self)
        }
    }

    pub(super) struct SerializeStructVariant<T: Serializer> {
        name: String,
        map: Map<String, Value>,
        ser: T,
    }

    impl<T: Serializer<Ok = Value> + Clone> serde::ser::SerializeStructVariant
        for SerializeStructVariant<T>
    {
        type Ok = Value;
        type Error = T::Error;

        fn serialize_field<V>(&mut self, key: &'static str, value: &V) -> Result<(), Self::Error>
        where
            V: ?Sized + Serialize,
        {
            self.map
                .insert(String::from(key), value.serialize(self.ser.clone())?);
            Ok(())
        }

        fn end(self) -> Result<Self::Ok, Self::Error> {
            let mut object = Map::new();

            object.insert(self.name, Value::Object(self.map));

            Ok(Value::Object(object))
        }
    }

    pub(super) struct SerializeTupleVariant<T: Serializer> {
        name: String,
        vec: Vec<Value>,
        ser: T,
    }

    impl<T: Serializer<Ok = Value> + Clone> serde::ser::SerializeTupleVariant
        for SerializeTupleVariant<T>
    {
        type Ok = Value;
        type Error = T::Error;

        fn serialize_field<V>(&mut self, value: &V) -> Result<(), Self::Error>
        where
            V: ?Sized + Serialize,
        {
            self.vec.push(value.serialize(self.ser.clone())?);
            Ok(())
        }

        fn end(self) -> Result<Value, Self::Error> {
            let mut object = Map::new();

            object.insert(self.name, Value::Array(self.vec));

            Ok(Value::Object(object))
        }
    }

    pub(super) struct SerializeMap<T: Serializer> {
        inner: <serde_json::value::Serializer as Serializer>::SerializeMap,
        ser: T,
    }

    impl<T: Serializer<Ok = Value, Error = serde_json::Error> + Clone> serde::ser::SerializeMap
        for SerializeMap<T>
    {
        type Ok = Value;
        type Error = T::Error;

        fn serialize_key<V>(&mut self, key: &V) -> Result<(), Self::Error>
        where
            V: ?Sized + Serialize,
        {
            self.inner.serialize_key(key)?;
            Ok(())
        }

        fn serialize_value<V>(&mut self, value: &V) -> Result<(), Self::Error>
        where
            V: ?Sized + Serialize,
        {
            let value = value.serialize(self.ser.clone())?;
            self.inner.serialize_value(&value)?;
            Ok(())
        }

        fn end(self) -> Result<Value, Self::Error> {
            self.inner.end()
        }
    }

    impl<T: Serializer<Ok = Value, Error = serde_json::Error> + Clone> serde::ser::SerializeStruct
        for SerializeMap<T>
    {
        type Ok = Value;
        type Error = T::Error;

        fn serialize_field<V>(&mut self, key: &'static str, value: &V) -> Result<(), Self::Error>
        where
            V: ?Sized + Serialize,
        {
            serde::ser::SerializeMap::serialize_entry(self, key, value)
        }

        fn end(self) -> Result<Value, Self::Error> {
            serde::ser::SerializeMap::end(self)
        }
    }
}
