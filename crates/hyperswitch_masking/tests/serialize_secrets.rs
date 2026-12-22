//! Tests for `masked_serialize()` and `serialize_secrets_with()`.

#![cfg(feature = "serde")]

use std::{any::type_name, cell::Cell, collections::BTreeMap, fmt, rc::Rc};

use hyperswitch_masking::{
    ErasedMaskSerialize, JsonMaskStrategy, Secret, SerializableSecret, Strategy, StrongSecret,
    WithType, WithoutType, ZeroizableSecret, masked_serialize, serialize_secrets_with,
};
use serde::{Serialize, Serializer};
use serde_json::{Value, json};

/// Masks everything as `**`.
enum Stars {}

impl<T> Strategy<T> for Stars {
    fn fmt(_: &T, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("**")
    }
}

/// Writes the same mask as [`Stars`].
enum AlsoStars {}

impl<T> Strategy<T> for AlsoStars {
    fn fmt(_: &T, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("**")
    }
}

/// Shows the last four characters.
enum LastFour {}

impl Strategy<String> for LastFour {
    fn fmt(value: &String, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let skip = value.chars().count().saturating_sub(4);
        write!(f, "..{}", value.chars().skip(skip).collect::<String>())
    }
}

#[derive(Serialize)]
struct Card {
    number: Secret<String, LastFour>,
    cvc: StrongSecret<String, Stars>,
    network: String,
}

#[derive(Serialize)]
struct Address {
    line1: Secret<String>,
    zip: Option<Secret<String, Stars>>,
    city: String,
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Method {
    Card(Card),
    Wallet {
        token: Secret<String, AlsoStars>,
        provider: String,
    },
    Cash,
}

#[derive(Serialize)]
#[serde(untagged)]
enum Contact {
    Email(Secret<String, Stars>),
    Phone {
        country: u16,
        number: Secret<String>,
    },
}

#[derive(Serialize)]
enum External {
    Token(Secret<String>),
    Pair(Secret<String, Stars>, u8),
    Named { key: StrongSecret<String> },
    Unit,
}

#[derive(Serialize)]
#[serde(tag = "t", content = "c")]
enum Adjacent {
    Key(Secret<String, AlsoStars>),
}

#[derive(Serialize)]
struct Wrapper(Secret<String, Stars>);

#[derive(Serialize)]
struct Erased {
    password: Secret<String>,
    user: String,
}

#[derive(Serialize)]
struct Payment {
    id: String,
    amount: i64,
    pin: Secret<i64>,
    small: Secret<u8, Stars>,
    metadata: Secret<Value>,
    json_masked: Secret<Value, JsonMaskStrategy>,
    return_url: Secret<url::Url, WithoutType>,
    none: Option<Secret<String>>,
    some: Option<StrongSecret<String>>,
    list: Vec<Secret<String, Stars>>,
    strong_list: Vec<StrongSecret<String, AlsoStars>>,
    map: BTreeMap<String, Secret<String>>,
    nested: Address,
    #[serde(flatten)]
    flat: Card,
    methods: Vec<Method>,
    contacts: Vec<Contact>,
    external: Vec<External>,
    adjacent: Adjacent,
    tuple: (Secret<String>, u8),
    newtype: Wrapper,
    erased: Box<dyn ErasedMaskSerialize>,
}

fn secret<T, I: Strategy<T>>(value: impl Into<T>) -> Secret<T, I> {
    Secret::new(value.into())
}

fn strong<I>(value: &str) -> StrongSecret<String, I> {
    StrongSecret::new(value.to_owned())
}

fn card(number: &str) -> Card {
    Card {
        number: secret(number),
        cvc: strong("123"),
        network: "visa".to_owned(),
    }
}

#[expect(clippy::unwrap_used, reason = "the URL is fixed and valid")]
fn payment() -> Payment {
    Payment {
        id: "pay_1".to_owned(),
        amount: 1000,
        pin: secret(4321_i64),
        small: secret(7_u8),
        metadata: secret(json!({ "order": 42, "note": "gift" })),
        json_masked: secret(json!({ "email": "john@example.com", "age": 35, "ok": true })),
        return_url: secret(url::Url::parse("https://example.com/return?token=abc").unwrap()),
        none: None,
        some: Some(strong("strong")),
        list: vec![secret("first"), secret("second")],
        strong_list: vec![strong("third")],
        map: BTreeMap::from([
            ("a".to_owned(), secret("alpha")),
            ("b".to_owned(), secret("beta")),
        ]),
        nested: Address {
            line1: secret("1 Main Street"),
            zip: Some(secret("560001")),
            city: "Bengaluru".to_owned(),
        },
        flat: card("4242424242424242"),
        methods: vec![
            Method::Card(card("4000000000000002")),
            Method::Wallet {
                token: secret("wallet_token"),
                provider: "pay".to_owned(),
            },
            Method::Cash,
        ],
        contacts: vec![
            Contact::Email(secret("john@example.com")),
            Contact::Phone {
                country: 91,
                number: secret("9999999999"),
            },
        ],
        external: vec![
            External::Token(secret("external_token")),
            External::Pair(secret("pair"), 1),
            External::Named {
                key: strong("named"),
            },
            External::Unit,
        ],
        adjacent: Adjacent::Key(secret("adjacent_key")),
        tuple: (secret("tuple"), 2),
        newtype: Wrapper(secret("newtype")),
        erased: Box::new(Erased {
            password: secret("erased_password"),
            user: "erased_user".to_owned(),
        }),
    }
}

/// `masked_serialize(&payment())` before `serialize_secrets_with` existed.
const MASKED: &str = r#"{"adjacent":{"c":"**","t":"Key"},"amount":1000,"contacts":["**",{"country":91,"number":"*** alloc::string::String ***"}],"cvc":"**","erased":{"password":"erased_password","user":"erased_user"},"external":[{"Token":"*** alloc::string::String ***"},{"Pair":["**",1]},{"Named":{"key":"*** alloc::string::String ***"}},"Unit"],"id":"pay_1","json_masked":"{\"age\":**, \"email\":\"j**14**m\", \"ok\":**true}","list":["**","**"],"map":{"a":"*** alloc::string::String ***","b":"*** alloc::string::String ***"},"metadata":"*** serde_json::value::Value ***","methods":[{"cvc":"**","network":"visa","number":"..0002","type":"card"},{"provider":"pay","token":"**","type":"wallet"},{"type":"cash"}],"nested":{"city":"Bengaluru","line1":"*** alloc::string::String ***","zip":"**"},"network":"visa","newtype":"**","none":null,"number":"..4242","pin":"*** i64 ***","return_url":"*** ***","small":"**","some":"*** alloc::string::String ***","strong_list":["**"],"tuple":["*** alloc::string::String ***",2]}"#;

/// `serde_json::to_string(&payment())` before `serialize_secrets_with` existed.
const PLAIN: &str = r#"{"id":"pay_1","amount":1000,"pin":4321,"small":7,"metadata":{"note":"gift","order":42},"json_masked":{"age":35,"email":"john@example.com","ok":true},"return_url":"https://example.com/return?token=abc","none":null,"some":"strong","list":["first","second"],"strong_list":["third"],"map":{"a":"alpha","b":"beta"},"nested":{"line1":"1 Main Street","zip":"560001","city":"Bengaluru"},"number":"4242424242424242","cvc":"123","network":"visa","methods":[{"type":"card","number":"4000000000000002","cvc":"123","network":"visa"},{"type":"wallet","token":"wallet_token","provider":"pay"},{"type":"cash"}],"contacts":["john@example.com",{"country":91,"number":"9999999999"}],"external":[{"Token":"external_token"},{"Pair":["pair",1]},{"Named":{"key":"named"}},"Unit"],"adjacent":{"t":"Key","c":"adjacent_key"},"tuple":["tuple",2],"newtype":"newtype","erased":{"password":"erased_password","user":"erased_user"}}"#;

#[test]
fn masked_serialize_output_is_unchanged() {
    assert_eq!(masked_serialize(&payment()).unwrap().to_string(), MASKED);
    assert_eq!(serde_json::to_string(&payment()).unwrap(), PLAIN);
}

#[test]
fn writing_the_mask_is_masked_serialize() {
    let written = serialize_secrets_with(&payment(), |secret| {
        Ok(Value::String(secret.masked().to_owned()))
    });
    assert_eq!(written.unwrap().to_string(), MASKED);
}

#[test]
fn writing_the_real_value_is_plain_serialization() {
    let written = serialize_secrets_with(&payment(), |secret| secret.peek_value());
    assert_eq!(written.unwrap(), serde_json::to_value(payment()).unwrap());
}

#[test]
fn every_secret_is_passed_with_its_strategy_and_value() {
    let mut seen = Vec::new();
    serialize_secrets_with(&payment(), |secret| {
        seen.push((secret.strategy(), secret.peek_value()?));
        Ok(Value::Null)
    })
    .unwrap();

    let with_type = type_name::<WithType>();
    let stars = type_name::<Stars>();
    let also_stars = type_name::<AlsoStars>();
    let last_four = type_name::<LastFour>();
    let expected = vec![
        (with_type, json!(4321)),
        (stars, json!(7)),
        (with_type, json!({ "order": 42, "note": "gift" })),
        (
            type_name::<JsonMaskStrategy>(),
            json!({ "email": "john@example.com", "age": 35, "ok": true }),
        ),
        (
            type_name::<WithoutType>(),
            json!("https://example.com/return?token=abc"),
        ),
        (with_type, json!("strong")),
        (stars, json!("first")),
        (stars, json!("second")),
        (also_stars, json!("third")),
        (with_type, json!("alpha")),
        (with_type, json!("beta")),
        (with_type, json!("1 Main Street")),
        (stars, json!("560001")),
        (last_four, json!("4242424242424242")),
        (stars, json!("123")),
        (last_four, json!("4000000000000002")),
        (stars, json!("123")),
        (also_stars, json!("wallet_token")),
        (stars, json!("john@example.com")),
        (with_type, json!("9999999999")),
        (with_type, json!("external_token")),
        (stars, json!("pair")),
        (with_type, json!("named")),
        (also_stars, json!("adjacent_key")),
        (with_type, json!("tuple")),
        (stars, json!("newtype")),
    ];
    assert_eq!(seen, expected);
}

#[test]
fn strategies_with_the_same_mask_are_told_apart() {
    #[derive(Serialize)]
    struct Pair {
        first: Secret<String, Stars>,
        second: Secret<String, AlsoStars>,
        third: StrongSecret<String, AlsoStars>,
    }

    let pair = Pair {
        first: secret("one"),
        second: secret("two"),
        third: strong("three"),
    };
    assert_eq!(
        masked_serialize(&pair).unwrap(),
        json!({ "first": "**", "second": "**", "third": "**" })
    );

    let written = serialize_secrets_with(&pair, |secret| {
        assert_eq!(secret.masked(), "**");
        if secret.strategy() == type_name::<Stars>() {
            Ok(json!("stars"))
        } else if secret.strategy() == type_name::<AlsoStars>() {
            Ok(json!({ "also_stars": secret.peek_value()? }))
        } else {
            Ok(Value::Null)
        }
    });
    assert_eq!(
        written.unwrap(),
        json!({
            "first": "stars",
            "second": { "also_stars": "two" },
            "third": { "also_stars": "three" },
        })
    );
}

/// Counts how often its real value is serialized.
struct Counted(Rc<Cell<usize>>);

impl Serialize for Counted {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.set(self.0.get() + 1);
        serializer.serialize_str("real")
    }
}

impl SerializableSecret for Counted {}

impl ZeroizableSecret for Counted {
    fn zeroize(&mut self) {}
}

#[derive(Serialize)]
struct CountedPair {
    weak: Secret<Counted>,
    strong: Option<StrongSecret<Counted, Stars>>,
}

#[test]
fn the_real_value_is_serialized_only_when_asked_for() {
    let count = Rc::new(Cell::new(0));
    let pair = CountedPair {
        weak: Secret::new(Counted(Rc::clone(&count))),
        strong: Some(StrongSecret::new(Counted(Rc::clone(&count)))),
    };

    let masked = masked_serialize(&pair).unwrap();
    assert_eq!(
        masked,
        json!({ "weak": "*** serialize_secrets::Counted ***", "strong": "**" })
    );
    assert_eq!(count.get(), 0, "masked_serialize serialized a real value");

    let masked = serialize_secrets_with(&pair, |secret| Ok(json!(secret.masked()))).unwrap();
    assert_eq!(
        masked,
        json!({ "weak": "*** serialize_secrets::Counted ***", "strong": "**" })
    );
    assert_eq!(count.get(), 0, "an unused real value was serialized");

    let only_strong = serialize_secrets_with(&pair, |secret| {
        if secret.strategy() == type_name::<Stars>() {
            secret.peek_value()
        } else {
            Ok(Value::Null)
        }
    });
    assert_eq!(
        only_strong.unwrap(),
        json!({ "weak": null, "strong": "real" })
    );
    assert_eq!(count.get(), 1);

    assert_eq!(
        serde_json::to_string(&pair).unwrap(),
        r#"{"weak":"real","strong":"real"}"#
    );
    assert_eq!(count.get(), 3);
}

#[test]
fn a_secret_inside_a_secret_is_passed_once() {
    #[derive(Serialize)]
    struct Inner {
        key: Secret<String, Stars>,
    }

    impl SerializableSecret for Inner {}

    let outer: Secret<Inner> = Secret::new(Inner { key: secret("k") });
    let mut calls = 0;
    let written = serialize_secrets_with(&outer, |secret| {
        calls += 1;
        secret.peek_value()
    });
    assert_eq!(written.unwrap(), json!({ "key": "k" }));
    assert_eq!(calls, 1);
}

#[test]
fn an_error_from_write_is_returned() {
    let error = serialize_secrets_with(&payment(), |_| {
        Err(serde::ser::Error::custom("no secrets allowed"))
    })
    .unwrap_err();
    assert_eq!(error.to_string(), "no secrets allowed");
}

#[test]
fn write_may_serialize_secrets_itself() {
    let outer: Secret<String, Stars> = secret("outer");
    let written = serialize_secrets_with(&outer, |secret| {
        let inner: Secret<String> = secret.masked().to_owned().into();
        Ok(json!([
            masked_serialize(&inner)?,
            serialize_secrets_with(&inner, |inner| inner.peek_value())?,
        ]))
    });
    assert_eq!(
        written.unwrap(),
        json!(["*** alloc::string::String ***", "**"])
    );
}

#[test]
fn secret_field_debug_shows_the_mask_only() {
    let token: Secret<String, Stars> = secret("real_token");
    let mut debug = String::new();
    serialize_secrets_with(&token, |secret| {
        debug = format!("{secret:?}");
        Ok(Value::Null)
    })
    .unwrap();
    assert_eq!(
        debug,
        format!(
            r#"SecretField {{ strategy: "{}", masked: "**", .. }}"#,
            type_name::<Stars>()
        )
    );
}
