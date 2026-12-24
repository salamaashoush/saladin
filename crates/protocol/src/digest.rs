//! Hashes anything serde can walk, so a field added to a component is hashed
//! without anybody remembering to add it.

use serde::ser::*;

const MIX_A: u64 = 0xff51_afd7_ed55_8ccd;
const MIX_B: u64 = 0xc4ce_b9fe_1a85_ec53;

#[derive(Clone, Copy, Debug)]
pub struct Digest(pub u64);

impl Digest {
    pub fn of<T: Serialize + ?Sized>(seed: u64, value: &T) -> u64 {
        let mut d = Digest(seed);
        value.serialize(&mut d).expect("sim state has no unsupported shape");
        d.0
    }

    #[inline]
    pub fn word(&mut self, v: u64) {
        let mut x = (v ^ self.0).wrapping_add(MIX_B);
        x = x.wrapping_mul(MIX_A);
        x ^= x >> 33;
        x = x.wrapping_mul(MIX_B);
        self.0 = x ^ (x >> 29);
    }
}

/// Floats never belong in sim state, so meeting one is an error.
#[derive(Debug)]
pub struct NotSimState(String);

impl std::fmt::Display for NotSimState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "not sim state: {}", self.0)
    }
}

impl std::error::Error for NotSimState {}

impl Error for NotSimState {
    fn custom<T: std::fmt::Display>(msg: T) -> NotSimState {
        NotSimState(msg.to_string())
    }
}

type Done = Result<(), NotSimState>;

macro_rules! words {
    ($($method:ident: $ty:ty),+) => {
        $(#[inline]
        fn $method(self, v: $ty) -> Done {
            self.word(v as u64);
            Ok(())
        })+
    };
}

impl<'a> Serializer for &'a mut Digest {
    type Ok = ();
    type Error = NotSimState;
    type SerializeSeq = &'a mut Digest;
    type SerializeTuple = &'a mut Digest;
    type SerializeTupleStruct = &'a mut Digest;
    type SerializeTupleVariant = &'a mut Digest;
    type SerializeMap = &'a mut Digest;
    type SerializeStruct = &'a mut Digest;
    type SerializeStructVariant = &'a mut Digest;

    words!(serialize_bool: bool, serialize_i8: i8, serialize_i16: i16, serialize_i32: i32,
        serialize_i64: i64, serialize_u8: u8, serialize_u16: u16, serialize_u32: u32,
        serialize_u64: u64, serialize_char: char);

    fn is_human_readable(&self) -> bool {
        false
    }
    fn serialize_f32(self, _: f32) -> Done {
        Err(Error::custom("a float"))
    }
    fn serialize_f64(self, _: f64) -> Done {
        Err(Error::custom("a float"))
    }
    fn serialize_str(self, v: &str) -> Done {
        self.serialize_bytes(v.as_bytes())
    }
    fn serialize_bytes(self, v: &[u8]) -> Done {
        self.word(v.len() as u64);
        v.iter().for_each(|b| self.word(u64::from(*b)));
        Ok(())
    }
    fn serialize_none(self) -> Done {
        self.word(0);
        Ok(())
    }
    fn serialize_some<T: Serialize + ?Sized>(self, v: &T) -> Done {
        self.word(1);
        v.serialize(self)
    }
    fn serialize_unit(self) -> Done {
        Ok(())
    }
    fn serialize_unit_struct(self, _: &'static str) -> Done {
        Ok(())
    }
    fn serialize_unit_variant(self, _: &'static str, i: u32, _: &'static str) -> Done {
        self.word(u64::from(i));
        Ok(())
    }
    fn serialize_newtype_struct<T: Serialize + ?Sized>(self, _: &'static str, v: &T) -> Done {
        v.serialize(self)
    }
    fn serialize_newtype_variant<T: Serialize + ?Sized>(
        self,
        _: &'static str,
        i: u32,
        _: &'static str,
        v: &T,
    ) -> Done {
        self.word(u64::from(i));
        v.serialize(self)
    }
    fn serialize_seq(self, len: Option<usize>) -> Result<Self, NotSimState> {
        self.word(len.ok_or_else(|| NotSimState("a sequence of unknown length".into()))? as u64);
        Ok(self)
    }
    fn serialize_tuple(self, _: usize) -> Result<Self, NotSimState> {
        Ok(self)
    }
    fn serialize_tuple_struct(self, _: &'static str, _: usize) -> Result<Self, NotSimState> {
        Ok(self)
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        i: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self, NotSimState> {
        self.word(u64::from(i));
        Ok(self)
    }
    fn serialize_map(self, len: Option<usize>) -> Result<Self, NotSimState> {
        self.serialize_seq(len)
    }
    fn serialize_struct(self, _: &'static str, _: usize) -> Result<Self, NotSimState> {
        Ok(self)
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        i: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self, NotSimState> {
        self.word(u64::from(i));
        Ok(self)
    }
}

macro_rules! parts {
    ($($tr:ident $method:ident($($key:ty)?)),+) => {
        $(impl $tr for &mut Digest {
            type Ok = ();
            type Error = NotSimState;
            fn $method<T: Serialize + ?Sized>(&mut self, $(_: $key,)? v: &T) -> Done {
                v.serialize(&mut **self)
            }
            fn end(self) -> Done {
                Ok(())
            }
        })+
    };
}

parts!(SerializeSeq serialize_element(), SerializeTuple serialize_element(),
    SerializeTupleStruct serialize_field(), SerializeTupleVariant serialize_field(),
    SerializeStruct serialize_field(&'static str), SerializeStructVariant serialize_field(&'static str));

impl SerializeMap for &mut Digest {
    type Ok = ();
    type Error = NotSimState;
    fn serialize_key<T: Serialize + ?Sized>(&mut self, k: &T) -> Done {
        k.serialize(&mut **self)
    }
    fn serialize_value<T: Serialize + ?Sized>(&mut self, v: &T) -> Done {
        v.serialize(&mut **self)
    }
    fn end(self) -> Done {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn neighbouring_values_do_not_cancel_or_trade_places() {
        let of = |v: &[Option<i32>]| Digest::of(1, v);
        assert_ne!(of(&[Some(1), Some(2)]), of(&[Some(2), Some(1)]));
        assert_ne!(of(&[None]), of(&[Some(0)]));
        assert_ne!(of(&[]), of(&[None]));
        assert_ne!(Digest::of(1, &0u8), Digest::of(2, &0u8));
        assert_ne!(Digest::of(0, &0u8), 0);
    }
}
